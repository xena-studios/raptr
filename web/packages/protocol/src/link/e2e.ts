// End-to-end encryption for Link sessions: the relay forwards only sealed messages.
// docs/link-protocol.md, "End-to-end encryption", is the contract; the shared vectors in
// test/vectors/e2e.json come from this file. Pure WebCrypto, so it runs in workerd, Node
// and browsers alike.
import { b64url, concat, fromB64url, fromUtf8, sha256, utf8 } from "./b64.ts";
import { signText, verifyText } from "./ed25519.ts";

export const E2E_INFO = "raptr-link-e2e-v1";
export const DIR_CLIENT_TO_ENGINE = 0x01;
export const DIR_ENGINE_TO_CLIENT = 0x02;
const P256 = { name: "ECDH", namedCurve: "P-256" } as const;

export type Role = "client" | "engine";

// --- P-256 keys -----------------------------------------------------------------------------

/** A P-256 ECDH key pair. With `extractable` false the private key can't be read out (a
 *  browser's device key); the public key always can. */
export async function generateP256(extractable = true): Promise<CryptoKeyPair> {
  return (await crypto.subtle.generateKey(P256, extractable, ["deriveBits"])) as CryptoKeyPair;
}

/** The 65-byte uncompressed SEC1 point of a P-256 public key, base64url. */
export async function rawPublic(key: CryptoKey): Promise<string> {
  return b64url((await crypto.subtle.exportKey("raw", key)) as ArrayBuffer);
}

export async function importP256Public(raw: string): Promise<CryptoKey> {
  const bytes = fromB64url(raw);
  if (bytes.length !== 65 || bytes[0] !== 0x04)
    throw new Error("expected an uncompressed P-256 point");
  return (await crypto.subtle.importKey("raw", bytes, P256, true, [])) as CryptoKey;
}

/** A P-256 private key from its JWK parts (d, x, y; base64url). */
export async function importP256Private(jwk: {
  d: string;
  x: string;
  y: string;
}): Promise<CryptoKey> {
  return (await crypto.subtle.importKey(
    "jwk",
    { kty: "EC", crv: "P-256", d: jwk.d, x: jwk.x, y: jwk.y },
    P256,
    true,
    ["deriveBits"],
  )) as CryptoKey;
}

/**
 * A new key for an API token, made on the client so Raptr Cloud never sees its private
 * half: `publicKey` (the raw point, base64url) goes to `POST /v1/service-accounts/:id/tokens`,
 * and `key` (the 32-byte private scalar d, base64url) is appended to the token Cloud
 * returns, giving `rat_<id>.<secret>.<key>`.
 */
export async function newApiTokenKey(): Promise<{ publicKey: string; key: string }> {
  const pair = await generateP256(true);
  const jwk = (await crypto.subtle.exportKey("jwk", pair.privateKey)) as JsonWebKey;
  if (!jwk.d) throw new Error("the key has no private part");
  return { publicKey: await rawPublic(pair.publicKey), key: jwk.d };
}

/** RFC 7638 thumbprint of a P-256 public key given as its raw point (base64url). */
export async function p256Thumbprint(raw: string): Promise<string> {
  const bytes = fromB64url(raw);
  if (bytes.length !== 65 || bytes[0] !== 0x04)
    throw new Error("expected an uncompressed P-256 point");
  const x = b64url(bytes.subarray(1, 33));
  const y = b64url(bytes.subarray(33, 65));
  return b64url(await sha256(`{"crv":"P-256","kty":"EC","x":"${x}","y":"${y}"}`));
}

async function ecdh(privateKey: CryptoKey, publicKey: CryptoKey): Promise<Uint8Array<ArrayBuffer>> {
  // Workers types spell the `public` member `$public`; the runtime and the spec say `public`.
  const algorithm = {
    name: "ECDH",
    public: publicKey,
  } as unknown as Parameters<typeof crypto.subtle.deriveBits>[0];
  return new Uint8Array(await crypto.subtle.deriveBits(algorithm, privateKey, 256));
}

// --- Handshake ------------------------------------------------------------------------------

export interface ClientHello {
  e2e: 1;
  epk: string;
}

export interface EngineHello {
  e2e: 1;
  epk: string;
  sig: string;
}

/** What the engine signs with its machine key in its hello. */
export function engineHelloMessage(
  machineId: string,
  session: string,
  clientEpk: string,
  engineEpk: string,
): string {
  return `${E2E_INFO}\n${machineId}\n${session}\n${clientEpk}\n${engineEpk}`;
}

/**
 * The session key: HKDF-SHA256 over Z1 || Z2, where Z1 = ECDH(engine ephemeral, client
 * ephemeral) and Z2 = ECDH(engine ephemeral, device static), salt = the session id and
 * info = "raptr-link-e2e-v1" + machine id. Returns the 32 key bytes.
 */
export async function deriveKeyBytes(
  z1: Uint8Array,
  z2: Uint8Array,
  session: string,
  machineId: string,
) {
  const ikm = await crypto.subtle.importKey("raw", concat(z1, z2), "HKDF", false, ["deriveBits"]);
  const bits = await crypto.subtle.deriveBits(
    { name: "HKDF", hash: "SHA-256", salt: utf8(session), info: utf8(E2E_INFO + machineId) },
    ikm,
    256,
  );
  return new Uint8Array(bits);
}

/** The engine side: shared secrets from its ephemeral private key. */
export async function engineSecrets(
  engineEphemeral: CryptoKey,
  clientEpk: string,
  devicePub: string,
): Promise<{ z1: Uint8Array<ArrayBuffer>; z2: Uint8Array<ArrayBuffer> }> {
  const z1 = await ecdh(engineEphemeral, await importP256Public(clientEpk));
  const z2 = await ecdh(engineEphemeral, await importP256Public(devicePub));
  return { z1, z2 };
}

/** The client side: shared secrets from its ephemeral and device private keys. */
export async function clientSecrets(
  clientEphemeral: CryptoKey,
  devicePrivate: CryptoKey,
  engineEpk: string,
): Promise<{ z1: Uint8Array<ArrayBuffer>; z2: Uint8Array<ArrayBuffer> }> {
  const engine = await importP256Public(engineEpk);
  return { z1: await ecdh(clientEphemeral, engine), z2: await ecdh(devicePrivate, engine) };
}

/** Engine: answer a client hello. Returns the engine hello and the ready session. */
export async function engineAccept(opts: {
  hello: ClientHello;
  devicePub: string;
  machineId: string;
  session: string;
  machineKey: CryptoKey;
  ephemeral?: CryptoKeyPair;
}): Promise<{ reply: EngineHello; channel: E2EChannel }> {
  const eph = opts.ephemeral ?? (await generateP256());
  const epk = await rawPublic(eph.publicKey);
  const { z1, z2 } = await engineSecrets(eph.privateKey, opts.hello.epk, opts.devicePub);
  const key = await deriveKeyBytes(z1, z2, opts.session, opts.machineId);
  const sig = await signText(
    opts.machineKey,
    engineHelloMessage(opts.machineId, opts.session, opts.hello.epk, epk),
  );
  return { reply: { e2e: 1, epk, sig }, channel: await E2EChannel.create(key, "engine") };
}

/** Client: finish the handshake from the engine's hello, checking the machine's signature. */
export async function clientFinish(opts: {
  reply: EngineHello;
  ephemeral: CryptoKeyPair;
  devicePrivate: CryptoKey;
  machineId: string;
  machinePublicKey: string;
  session: string;
}): Promise<E2EChannel> {
  const clientEpk = await rawPublic(opts.ephemeral.publicKey);
  const signed = engineHelloMessage(opts.machineId, opts.session, clientEpk, opts.reply.epk);
  if (!(await verifyText(opts.machinePublicKey, signed, opts.reply.sig))) {
    throw new E2EError("bad_engine_signature");
  }
  const { z1, z2 } = await clientSecrets(
    opts.ephemeral.privateKey,
    opts.devicePrivate,
    opts.reply.epk,
  );
  return E2EChannel.create(await deriveKeyBytes(z1, z2, opts.session, opts.machineId), "client");
}

// --- Messages -------------------------------------------------------------------------------

export type E2EErrorCode =
  | "bad_engine_signature"
  | "malformed"
  | "bad_direction"
  | "bad_counter"
  | "bad_tag";

export class E2EError extends Error {
  code: E2EErrorCode;
  constructor(code: E2EErrorCode) {
    super(code);
    this.code = code;
  }
}

/** The 12-byte nonce: a direction byte, then an 11-byte big-endian counter. */
export function nonce(direction: number, counter: bigint): Uint8Array<ArrayBuffer> {
  const n = new Uint8Array(12);
  n[0] = direction;
  new DataView(n.buffer).setBigUint64(4, counter);
  return n;
}

/**
 * One direction pair of a session. `seal` numbers outgoing messages 0, 1, 2, …; `open`
 * accepts only the next expected counter from the peer, so replays and reordering fail.
 */
export class E2EChannel {
  private sendCounter = 0n;
  private recvCounter = 0n;
  private key: CryptoKey;
  private sendDir: number;
  private recvDir: number;

  private constructor(key: CryptoKey, sendDir: number, recvDir: number) {
    this.key = key;
    this.sendDir = sendDir;
    this.recvDir = recvDir;
  }

  static async create(keyBytes: Uint8Array<ArrayBuffer>, role: Role): Promise<E2EChannel> {
    const key = (await crypto.subtle.importKey("raw", keyBytes, "AES-GCM", false, [
      "encrypt",
      "decrypt",
    ])) as CryptoKey;
    return role === "client"
      ? new E2EChannel(key, DIR_CLIENT_TO_ENGINE, DIR_ENGINE_TO_CLIENT)
      : new E2EChannel(key, DIR_ENGINE_TO_CLIENT, DIR_CLIENT_TO_ENGINE);
  }

  /** Seals one plaintext message (a JSON-RPC line or a control message) into a `data` body. */
  async seal(plaintext: string): Promise<string> {
    const iv = nonce(this.sendDir, this.sendCounter);
    this.sendCounter++;
    const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, this.key, utf8(plaintext));
    return b64url(concat(iv, new Uint8Array(ct)));
  }

  /** Opens one `data` body from the peer; throws E2EError on anything wrong. */
  async open(body: string): Promise<string> {
    let bytes: Uint8Array<ArrayBuffer>;
    try {
      bytes = fromB64url(body);
    } catch {
      throw new E2EError("malformed");
    }
    if (bytes.length < 12 + 16) throw new E2EError("malformed");
    const iv = bytes.subarray(0, 12);
    if (iv[0] !== this.recvDir) throw new E2EError("bad_direction");
    const view = new DataView(bytes.buffer, bytes.byteOffset, 12);
    if (iv[1] !== 0 || iv[2] !== 0 || iv[3] !== 0 || view.getBigUint64(4) !== this.recvCounter) {
      throw new E2EError("bad_counter");
    }
    let pt: ArrayBuffer;
    try {
      pt = await crypto.subtle.decrypt({ name: "AES-GCM", iv }, this.key, bytes.subarray(12));
    } catch {
      throw new E2EError("bad_tag");
    }
    this.recvCounter++;
    return fromUtf8(new Uint8Array(pt));
  }
}
