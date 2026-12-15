// Ed25519 helpers on WebCrypto: the Cloud signing key, machine keys and signatures.
import { b64url, fromB64url, sha256, utf8 } from "./b64.ts";

/** The PKCS#8 DER prefix for an Ed25519 private key; the 32-byte seed follows it. */
const PKCS8_PREFIX = new Uint8Array([
  0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
]);

export interface SigningKey {
  privateKey: CryptoKey;
  publicKey: CryptoKey;
  /** The raw 32-byte public key, base64url. */
  x: string;
  /** RFC 7638 JWK thumbprint of the public key, base64url. */
  kid: string;
  /** The 32-byte private seed (`d`), whatever encoding the key came in: for deriving
   *  other keys (HKDF), never sent anywhere. */
  seed: Uint8Array<ArrayBuffer>;
}

/** RFC 7638 thumbprint of an Ed25519 public JWK. */
export async function okpThumbprint(x: string): Promise<string> {
  return b64url(await sha256(`{"crv":"Ed25519","kty":"OKP","x":"${x}"}`));
}

/** A PKCS#8 DER from a 32-byte seed (tests, vectors and `scripts/keygen.ts`). */
export function pkcs8FromSeed(seed: Uint8Array): Uint8Array<ArrayBuffer> {
  if (seed.length !== 32) throw new Error("an Ed25519 seed is 32 bytes");
  const out = new Uint8Array(48);
  out.set(PKCS8_PREFIX);
  out.set(seed, 16);
  return out;
}

export function pemFromPkcs8(der: Uint8Array): string {
  const b64 = btoa(String.fromCharCode(...der));
  return `-----BEGIN PRIVATE KEY-----\n${b64}\n-----END PRIVATE KEY-----\n`;
}

/**
 * Loads `LINK_SIGNING_KEY`: an Ed25519 private JWK (`{"kty":"OKP","crv":"Ed25519","d","x"}`)
 * or PKCS#8 (PEM, or the DER in base64).
 */
export async function loadSigningKey(secret: string): Promise<SigningKey> {
  const text = secret.trim();
  let jwk: JsonWebKey;
  if (text.startsWith("{")) {
    jwk = JSON.parse(text) as JsonWebKey;
    if (jwk.kty !== "OKP" || jwk.crv !== "Ed25519" || !jwk.d || !jwk.x) {
      throw new Error("LINK_SIGNING_KEY: expected an Ed25519 private JWK");
    }
  } else {
    const b64 = text.replace(/-----(BEGIN|END) PRIVATE KEY-----/g, "").replace(/\s+/g, "");
    const der = Uint8Array.from(atob(b64), (ch) => ch.charCodeAt(0));
    const key = (await crypto.subtle.importKey("pkcs8", der, { name: "Ed25519" }, true, [
      "sign",
    ])) as CryptoKey;
    jwk = (await crypto.subtle.exportKey("jwk", key)) as JsonWebKey;
  }
  const privateKey = (await crypto.subtle.importKey(
    "jwk",
    { kty: "OKP", crv: "Ed25519", d: jwk.d, x: jwk.x },
    { name: "Ed25519" },
    false,
    ["sign"],
  )) as CryptoKey;
  const x = jwk.x as string;
  const publicKey = await importPublicKey(x);
  // A JWK whose x doesn't match d would sign tokens no engine could verify.
  const probe = utf8("raptr-key-check");
  if (!(await verify(publicKey, probe, await sign(privateKey, probe)))) {
    throw new Error("LINK_SIGNING_KEY: the public key doesn't match the private key");
  }
  return {
    privateKey,
    publicKey,
    x,
    kid: await okpThumbprint(x),
    seed: fromB64url(jwk.d as string),
  };
}

/** Imports a raw 32-byte Ed25519 public key given in base64url. */
export async function importPublicKey(x: string): Promise<CryptoKey> {
  const raw = fromB64url(x);
  if (raw.length !== 32) throw new Error("an Ed25519 public key is 32 bytes");
  return (await crypto.subtle.importKey("raw", raw, { name: "Ed25519" }, true, [
    "verify",
  ])) as CryptoKey;
}

export async function importSeed(seed: Uint8Array): Promise<CryptoKey> {
  return (await crypto.subtle.importKey("pkcs8", pkcs8FromSeed(seed), { name: "Ed25519" }, true, [
    "sign",
  ])) as CryptoKey;
}

/** The raw public key (base64url) of an extractable Ed25519 private key. */
export async function publicKeyOf(privateKey: CryptoKey): Promise<string> {
  const jwk = (await crypto.subtle.exportKey("jwk", privateKey)) as JsonWebKey;
  return jwk.x as string;
}

export async function sign(
  key: CryptoKey,
  data: Uint8Array<ArrayBuffer>,
): Promise<Uint8Array<ArrayBuffer>> {
  return new Uint8Array(await crypto.subtle.sign({ name: "Ed25519" }, key, data));
}

export async function verify(
  key: CryptoKey,
  data: Uint8Array<ArrayBuffer>,
  sig: Uint8Array<ArrayBuffer>,
): Promise<boolean> {
  if (sig.length !== 64) return false;
  return crypto.subtle.verify({ name: "Ed25519" }, key, sig, data);
}

/** Verifies a base64url signature over a UTF-8 message with a base64url raw public key. */
export async function verifyText(
  publicKeyX: string,
  message: string,
  sigB64: string,
): Promise<boolean> {
  try {
    return await verify(await importPublicKey(publicKeyX), utf8(message), fromB64url(sigB64));
  } catch {
    return false;
  }
}

export async function signText(key: CryptoKey, message: string): Promise<string> {
  return b64url(await sign(key, utf8(message)));
}

// --- Messages the machine key signs ------------------------------------------------------

/** What the engine signs to authenticate its WebSocket (docs/link-protocol.md, "Engine auth"). */
export function engineAuthMessage(machineId: string, ts: number, nonce: string): string {
  return `raptr-engine-auth\n${machineId}\n${ts}\n${nonce}`;
}

/** What the engine signs on `POST /v1/pair/poll`. */
export function pairPollMessage(pairId: string, ts: number): string {
  return `raptr-pair-poll\n${pairId}\n${ts}`;
}

/** What the engine signs on `POST /v1/pair/confirm`: its owner's answer to the claim. */
export function pairConfirmMessage(pairId: string, ts: number, accept: boolean): string {
  return `raptr-pair-confirm\n${pairId}\n${ts}\n${accept ? "accept" : "decline"}`;
}
