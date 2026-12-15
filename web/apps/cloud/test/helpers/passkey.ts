// A software passkey (ES256, "none" attestation) that answers WebAuthn options the way a
// browser and authenticator would, so the real @simplewebauthn/server checks run in tests.

import { b64url, concat, fromB64url, randomBytes, sha256, utf8 } from "@raptr/protocol/link";
import type {
  AuthenticationResponseJSON,
  PublicKeyCredentialCreationOptionsJSON,
  PublicKeyCredentialRequestOptionsJSON,
  RegistrationResponseJSON,
} from "@simplewebauthn/server";
import { isoCBOR } from "@simplewebauthn/server/helpers";

export const ORIGIN = "https://cloud.raptr.dev";
const RP_ID = "raptr.dev";

/** WebCrypto signs ECDSA as r || s; WebAuthn wants ASN.1 DER. */
function derSignature(raw: Uint8Array): Uint8Array<ArrayBuffer> {
  const int = (b: Uint8Array) => {
    let i = 0;
    while (i < b.length - 1 && b[i] === 0) i++;
    let v = b.subarray(i);
    if ((v[0] as number) & 0x80) v = concat(new Uint8Array([0]), v);
    return concat(new Uint8Array([0x02, v.length]), v);
  };
  const body = concat(int(raw.subarray(0, 32)), int(raw.subarray(32)));
  return concat(new Uint8Array([0x30, body.length]), body);
}

export class Passkey {
  readonly id: string;
  private counter = 0;
  private keys: CryptoKeyPair;
  private rawId: Uint8Array<ArrayBuffer>;
  origin: string;
  /** Whether the authenticator says it verified the user (fingerprint, PIN). */
  verified = true;
  // Plain fields, not parameter properties, so Node can run this file too (e2e:engine).
  private constructor(keys: CryptoKeyPair, rawId: Uint8Array<ArrayBuffer>, origin: string) {
    this.keys = keys;
    this.rawId = rawId;
    this.origin = origin;
    this.id = b64url(rawId);
  }

  static async create(origin = ORIGIN): Promise<Passkey> {
    const keys = (await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, [
      "sign",
      "verify",
    ])) as CryptoKeyPair;
    return new Passkey(keys, randomBytes(16), origin);
  }

  private clientData(type: string, challenge: string): Uint8Array<ArrayBuffer> {
    return utf8(JSON.stringify({ type, challenge, origin: this.origin, crossOrigin: false }));
  }

  async register(
    options: PublicKeyCredentialCreationOptionsJSON,
  ): Promise<RegistrationResponseJSON> {
    const jwk = (await crypto.subtle.exportKey("jwk", this.keys.publicKey)) as JsonWebKey;
    const cose = isoCBOR.encode(
      new Map<number, number | Uint8Array>([
        [1, 2],
        [3, -7],
        [-1, 1],
        [-2, fromB64url(jwk.x as string)],
        [-3, fromB64url(jwk.y as string)],
      ]),
    );
    const idLen = new Uint8Array([this.rawId.length >> 8, this.rawId.length & 0xff]);
    const authData = concat(
      await sha256(options.rp.id ?? RP_ID),
      new Uint8Array([this.verified ? 0x45 : 0x41]), // user present, (verified,) attested data
      new Uint8Array(4), // sign count 0
      new Uint8Array(16), // AAGUID
      idLen,
      this.rawId,
      cose,
    );
    const attestationObject = isoCBOR.encode(
      new Map<string, unknown>([
        ["fmt", "none"],
        ["attStmt", new Map()],
        ["authData", authData],
      ]) as never,
    );
    return {
      id: this.id,
      rawId: this.id,
      type: "public-key",
      response: {
        clientDataJSON: b64url(this.clientData("webauthn.create", options.challenge)),
        attestationObject: b64url(attestationObject),
        transports: ["internal"],
      },
      clientExtensionResults: {},
      authenticatorAttachment: "platform",
    };
  }

  async authenticate(
    options: PublicKeyCredentialRequestOptionsJSON,
    userId: string,
  ): Promise<AuthenticationResponseJSON> {
    this.counter++;
    const count = new Uint8Array(4);
    new DataView(count.buffer).setUint32(0, this.counter);
    const authData = concat(
      await sha256(options.rpId ?? RP_ID),
      new Uint8Array([this.verified ? 0x05 : 0x01]),
      count,
    );
    const clientData = this.clientData("webauthn.get", options.challenge);
    const signed = concat(authData, await sha256(clientData));
    const raw = new Uint8Array(
      await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, this.keys.privateKey, signed),
    );
    return {
      id: this.id,
      rawId: this.id,
      type: "public-key",
      response: {
        clientDataJSON: b64url(clientData),
        authenticatorData: b64url(authData),
        signature: b64url(derSignature(raw)),
        userHandle: b64url(utf8(userId)),
      },
      clientExtensionResults: {},
      authenticatorAttachment: "platform",
    };
  }
}
