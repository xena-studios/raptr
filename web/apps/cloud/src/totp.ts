// Authenticator-app codes (TOTP, RFC 6238: HMAC-SHA-1, 6 digits, 30-second steps), base32,
// recovery codes, and sealing the secrets at rest. All WebCrypto.
//
// Secrets are AES-GCM sealed under a key derived (HKDF-SHA-256, info "raptr totp v1") from
// LINK_SIGNING_KEY's seed, with the user id as associated data: a copy of the database alone gives
// no secrets, and a row can't be moved to another account. Changing LINK_SIGNING_KEY makes
// every saved secret unreadable, so 2FA would have to be set up again (re-linking every
// machine is the bigger cost of that change anyway).

import { b64url, concat, fromB64url, randomBytes, utf8 } from "@raptr/protocol/link";
import type { Env } from "./env.ts";
import { ApiError, CODE_ALPHABET, signingKey } from "./util.ts";

export const TOTP_STEP = 30;
export const TOTP_DIGITS = 6;

const B32 = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/** RFC 4648 base32, unpadded (what authenticator apps take). */
export function base32(bytes: Uint8Array): string {
  let out = "";
  let acc = 0;
  let bits = 0;
  for (const b of bytes) {
    acc = (acc << 8) | b;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      out += B32[(acc >> bits) & 31];
    }
  }
  if (bits > 0) out += B32[(acc << (5 - bits)) & 31];
  return out;
}

export function fromBase32(s: string): Uint8Array<ArrayBuffer> {
  const clean = s.toUpperCase().replace(/[\s=]/g, "");
  const out: number[] = [];
  let acc = 0;
  let bits = 0;
  for (const ch of clean) {
    const v = B32.indexOf(ch);
    if (v < 0) throw new Error("not base32");
    acc = (acc << 5) | v;
    bits += 5;
    if (bits >= 8) {
      bits -= 8;
      out.push((acc >> bits) & 255);
    }
  }
  return Uint8Array.from(out);
}

/** The HOTP value (RFC 4226) for `counter`, as `digits` digits. */
export async function hotp(secret: Uint8Array, counter: number, digits = TOTP_DIGITS) {
  const msg = new Uint8Array(8);
  const view = new DataView(msg.buffer);
  view.setUint32(0, Math.floor(counter / 2 ** 32));
  view.setUint32(4, counter >>> 0);
  const key = await crypto.subtle.importKey(
    "raw",
    new Uint8Array(secret),
    { name: "HMAC", hash: "SHA-1" },
    false,
    ["sign"],
  );
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, msg));
  const offset = (mac[mac.length - 1] as number) & 0x0f;
  const bin =
    (((mac[offset] as number) & 0x7f) << 24) |
    ((mac[offset + 1] as number) << 16) |
    ((mac[offset + 2] as number) << 8) |
    (mac[offset + 3] as number);
  return String(bin % 10 ** digits).padStart(digits, "0");
}

export const stepAt = (unixSeconds: number) => Math.floor(unixSeconds / TOTP_STEP);

/** Compares two strings in time that depends only on their length. */
export function sameText(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

/**
 * The step a code belongs to, if it's right for the step at `unixSeconds` or one either
 * side (clocks drift), and newer than `lastStep` (each code works once); otherwise null.
 */
export async function matchTotp(
  secret: Uint8Array,
  code: string,
  unixSeconds: number,
  lastStep = 0,
): Promise<number | null> {
  const now = stepAt(unixSeconds);
  let found: number | null = null;
  // Every candidate is computed and compared, so the time taken says nothing.
  for (const step of [now - 1, now, now + 1]) {
    const ok = sameText(await hotp(secret, step), code);
    if (ok && step > lastStep && found === null) found = step;
  }
  return found;
}

export function newTotpSecret(): Uint8Array<ArrayBuffer> {
  return randomBytes(20);
}

/** `otpauth://` for the QR code authenticator apps scan. */
export function otpauthUri(secret: string, label: string): string {
  return `otpauth://totp/Raptr:${encodeURIComponent(label)}?secret=${secret}&issuer=Raptr`;
}

// Recovery codes ----------------------------------------------------------------------------

const RECOVERY = CODE_ALPHABET.toLowerCase();

/** Ten codes like `abcd-efgh-jkmn` (about 59 bits each). */
export function newRecoveryCodes(n = 10): string[] {
  const codes: string[] = [];
  while (codes.length < n) {
    let raw = "";
    while (raw.length < 12) {
      for (const b of randomBytes(16)) {
        if (b < 248 && raw.length < 12) raw += RECOVERY[b % 31];
      }
    }
    codes.push(`${raw.slice(0, 4)}-${raw.slice(4, 8)}-${raw.slice(8)}`);
  }
  return codes;
}

/** A typed recovery code in its stored form (any case, spaces and dashes), or null. */
export function normalizeRecoveryCode(input: string): string | null {
  const raw = input.toLowerCase().replace(/[\s-]/g, "");
  if (raw.length !== 12) return null;
  for (const ch of raw) if (!RECOVERY.includes(ch)) return null;
  return `${raw.slice(0, 4)}-${raw.slice(4, 8)}-${raw.slice(8)}`;
}

// Keys derived from the signing key ------------------------------------------------------

interface Derived {
  /** AES-GCM, sealing authenticator secrets ("raptr totp v1"). */
  seal: CryptoKey;
  /** HMAC-SHA-256, hashing recovery codes ("raptr recovery v1"). */
  recovery: CryptoKey;
}

let cachedKeys: { from: string; keys: Promise<Derived> } | undefined;

/** HKDF-SHA-256 over the signing key's 32-byte seed, so a PEM and a JWK of the same key
 *  derive the same keys. */
function derivedKeys(env: Env): Promise<Derived> {
  if (cachedKeys?.from !== env.LINK_SIGNING_KEY) {
    const keys = signingKey(env).then(async ({ seed }) => {
      const base = await crypto.subtle.importKey("raw", seed, "HKDF", false, ["deriveKey"]);
      const hkdf = (info: string) => ({
        name: "HKDF",
        hash: "SHA-256",
        salt: new Uint8Array(0),
        info: utf8(info),
      });
      const [seal, recovery] = await Promise.all([
        crypto.subtle.deriveKey(
          hkdf("raptr totp v1"),
          base,
          { name: "AES-GCM", length: 256 },
          false,
          ["encrypt", "decrypt"],
        ),
        crypto.subtle.deriveKey(
          hkdf("raptr recovery v1"),
          base,
          { name: "HMAC", hash: "SHA-256", length: 256 },
          false,
          ["sign"],
        ),
      ]);
      return { seal, recovery };
    });
    cachedKeys = { from: env.LINK_SIGNING_KEY, keys };
  }
  return cachedKeys.keys;
}

/** A recovery code's stored hash: HMAC-SHA-256 under a key derived from the signing key,
 *  over the user id and the code. The same code hashes differently for each account, and
 *  a copy of the database alone can't be checked against guesses. */
export async function hashRecoveryCode(env: Env, userId: string, code: string): Promise<string> {
  const { recovery } = await derivedKeys(env);
  return b64url(
    new Uint8Array(await crypto.subtle.sign("HMAC", recovery, utf8(`${userId}\n${code}`))),
  );
}

// Sealing secrets ---------------------------------------------------------------------------

export async function sealSecret(env: Env, userId: string, secret: Uint8Array): Promise<string> {
  const iv = randomBytes(12);
  const ct = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv, additionalData: utf8(userId) },
    (await derivedKeys(env)).seal,
    new Uint8Array(secret),
  );
  return b64url(concat(iv, new Uint8Array(ct)));
}

/** Opens a sealed secret; 409 `totp_unreadable` if it can't be (another account's row, or
 *  the signing key changed), never a 500. */
export async function openSecret(
  env: Env,
  userId: string,
  sealed: string,
): Promise<Uint8Array<ArrayBuffer>> {
  const { seal } = await derivedKeys(env);
  try {
    const bytes = fromB64url(sealed);
    const pt = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: bytes.subarray(0, 12), additionalData: utf8(userId) },
      seal,
      bytes.subarray(12),
    );
    return new Uint8Array(pt);
  } catch {
    throw new ApiError(
      409,
      "totp_unreadable",
      "Your authenticator app's setup can't be read any more. Use your passkey or a recovery code, then set the app up again.",
    );
  }
}
