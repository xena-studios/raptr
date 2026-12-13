// Link tokens: compact JWS (EdDSA over Ed25519) signed with the Cloud key. The engine is
// the authority that checks them; the relay checks them too before forwarding.
// docs/link-protocol.md, "Link tokens", is the contract; keep the two in step.
import { b64url, fromB64url, fromUtf8, sign, utf8, verify } from "@raptr/protocol/link";

export const LINK_TYP = "raptr-link";
export const TICKET_TYP = "raptr-ticket";
/** A link token lives at most this long (exp - iat), in seconds. */
export const MAX_LIFETIME = 600;
/** Allowed clock difference between Cloud and the verifier, in seconds. */
export const LEEWAY = 60;

export interface DeviceKey {
  /** RFC 7638 thumbprint of the device's P-256 public JWK, base64url. */
  kid: string;
  /** The device's P-256 public key: the 65-byte uncompressed SEC1 point, base64url. */
  pub: string;
}

/**
 * What a token lets its holder do. The array form is step 2's: `["*"]` is everything
 * (protected too), any other array those machine-wide permissions. Cloud now always sends
 * the object form; servers and groups are extras per server id and per sidebar group, and
 * the engine evaluates group membership.
 */
export type LinkPerms =
  | string[]
  | {
      machine?: string[];
      servers?: Record<string, string[]>;
      groups?: Record<string, string[]>;
      protected?: boolean;
    };

export interface LinkClaims {
  iss: string;
  aud: string;
  sub: string;
  org: string;
  dev: string;
  dk: DeviceKey;
  perms: LinkPerms;
  iat: number;
  exp: number;
  jti: string;
  /** The user's display name, for the engine's activity log. */
  name: string;
  /** The device's name, for the engine's activity log. */
  dn: string;
  /** The caller's role (owner, admin, operator, viewer, guest), for display only. */
  role?: string;
}

export interface TicketClaims {
  iss: string;
  aud: string;
  sub: string;
  dev: string;
  iat: number;
  exp: number;
  jti: string;
}

export type TokenError =
  | "malformed"
  | "bad_alg"
  | "bad_typ"
  | "bad_signature"
  | "bad_claims"
  | "bad_iss"
  | "bad_aud"
  | "lifetime_too_long"
  | "not_yet_valid"
  | "expired";

export type VerifyResult<C> = { ok: true; claims: C } | { ok: false; error: TokenError };

export async function signJws(
  key: CryptoKey,
  typ: string,
  claims: LinkClaims | TicketClaims | Record<string, unknown>,
): Promise<string> {
  const header = b64url(utf8(JSON.stringify({ alg: "EdDSA", typ })));
  const payload = b64url(utf8(JSON.stringify(claims)));
  const sig = await sign(key, utf8(`${header}.${payload}`));
  return `${header}.${payload}.${b64url(sig)}`;
}

interface Decoded {
  header: Record<string, unknown>;
  payload: Record<string, unknown>;
  signingInput: string;
  sig: Uint8Array<ArrayBuffer>;
}

function decode(token: string): Decoded | null {
  if (token.length > 8192) return null;
  const parts = token.split(".");
  if (parts.length !== 3) return null;
  const [h, p, s] = parts as [string, string, string];
  try {
    const headerText = fromUtf8(fromB64url(h));
    const payloadText = fromUtf8(fromB64url(p));
    const header = JSON.parse(headerText);
    const payload = JSON.parse(payloadText);
    if (!isObject(header) || !isObject(payload)) return null;
    // A key twice would read one way here and maybe another elsewhere: refused.
    if (hasDuplicateKeys(headerText) || hasDuplicateKeys(payloadText)) return null;
    return { header, payload, signingInput: `${h}.${p}`, sig: fromB64url(s) };
  } catch {
    return null;
  }
}

/** Whether any object in a JSON text (already known to parse) names a key twice. */
export function hasDuplicateKeys(text: string): boolean {
  const stack: (Set<string> | null)[] = [];
  let expectKey = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (ch === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      if (expectKey) {
        const key = JSON.parse(text.slice(i, j + 1)) as string;
        const keys = stack.at(-1);
        if (keys?.has(key)) return true;
        keys?.add(key);
        expectKey = false;
      }
      i = j;
    } else if (ch === "{") {
      stack.push(new Set());
      expectKey = true;
    } else if (ch === "[") {
      stack.push(null);
      expectKey = false;
    } else if (ch === "}" || ch === "]") {
      stack.pop();
      expectKey = false;
    } else if (ch === ",") {
      expectKey = stack.at(-1) instanceof Set;
    }
  }
  return false;
}

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}

const isStr = (v: unknown): v is string => typeof v === "string" && v.length > 0;
const isInt = (v: unknown): v is number => typeof v === "number" && Number.isSafeInteger(v);
const isStrList = (v: unknown): v is string[] => Array.isArray(v) && v.every(isStr);
const isPermMap = (v: unknown): boolean =>
  isObject(v) && Object.values(v).every((list) => isStrList(list));

/** `perms` is a list of names, or the object form with each part the right type. */
function isPerms(v: unknown): v is LinkPerms {
  if (isStrList(v)) return true;
  if (!isObject(v)) return false;
  return (
    (v.machine === undefined || isStrList(v.machine)) &&
    (v.servers === undefined || isPermMap(v.servers)) &&
    (v.groups === undefined || isPermMap(v.groups)) &&
    (v.protected === undefined || typeof v.protected === "boolean")
  );
}

/** Verifies the header and signature; checks order: malformed, bad_alg, bad_typ, bad_signature. */
async function verifySigned(
  token: string,
  typ: string,
  publicKey: CryptoKey,
): Promise<{ ok: true; payload: Record<string, unknown> } | { ok: false; error: TokenError }> {
  const d = decode(token);
  if (!d || "crit" in d.header) return { ok: false, error: "malformed" };
  if (d.header.alg !== "EdDSA") return { ok: false, error: "bad_alg" };
  if (d.header.typ !== typ) return { ok: false, error: "bad_typ" };
  if (!(await verify(publicKey, utf8(d.signingInput), d.sig))) {
    return { ok: false, error: "bad_signature" };
  }
  return { ok: true, payload: d.payload };
}

function checkTimes(
  c: { iss: string; aud: string; iat: number; exp: number },
  opts: { iss: string; aud: string; now: number },
): TokenError | null {
  if (c.iss !== opts.iss) return "bad_iss";
  if (c.aud !== opts.aud) return "bad_aud";
  if (c.exp - c.iat > MAX_LIFETIME || c.exp <= c.iat) return "lifetime_too_long";
  if (c.iat > opts.now + LEEWAY) return "not_yet_valid";
  if (opts.now >= c.exp + LEEWAY) return "expired";
  return null;
}

export interface VerifyOptions {
  publicKey: CryptoKey;
  /** The pinned Cloud URL (the token's `iss`). */
  iss: string;
  /** The machine id (the token's `aud`). */
  aud: string;
  /** Unix seconds. */
  now: number;
}

export async function verifyLinkToken(
  token: string,
  opts: VerifyOptions,
): Promise<VerifyResult<LinkClaims>> {
  const s = await verifySigned(token, LINK_TYP, opts.publicKey);
  if (!s.ok) return s;
  const c = s.payload;
  const dk = c.dk as Record<string, unknown> | undefined;
  const valid =
    isStr(c.iss) &&
    isStr(c.aud) &&
    isStr(c.sub) &&
    isStr(c.org) &&
    isStr(c.dev) &&
    isObject(dk) &&
    isStr(dk.kid) &&
    isStr(dk.pub) &&
    isPerms(c.perms) &&
    (c.role === undefined || typeof c.role === "string") &&
    isInt(c.iat) &&
    isInt(c.exp) &&
    isStr(c.jti) &&
    typeof c.name === "string" &&
    typeof c.dn === "string";
  if (!valid) return { ok: false, error: "bad_claims" };
  const claims = c as unknown as LinkClaims;
  const err = checkTimes(claims, opts);
  if (err) return { ok: false, error: err };
  return { ok: true, claims };
}

export async function verifyTicket(
  ticket: string,
  opts: VerifyOptions,
): Promise<VerifyResult<TicketClaims>> {
  const s = await verifySigned(ticket, TICKET_TYP, opts.publicKey);
  if (!s.ok) return s;
  const c = s.payload;
  const valid =
    isStr(c.iss) &&
    isStr(c.aud) &&
    isStr(c.sub) &&
    isStr(c.dev) &&
    isInt(c.iat) &&
    isInt(c.exp) &&
    isStr(c.jti);
  if (!valid) return { ok: false, error: "bad_claims" };
  const claims = c as unknown as TicketClaims;
  // Tickets are single use and short; no leeway past exp, since Cloud checks its own clock.
  if (claims.iss !== opts.iss) return { ok: false, error: "bad_iss" };
  if (claims.aud !== opts.aud) return { ok: false, error: "bad_aud" };
  if (claims.exp - claims.iat > 120) return { ok: false, error: "lifetime_too_long" };
  if (opts.now >= claims.exp) return { ok: false, error: "expired" };
  return { ok: true, claims };
}
