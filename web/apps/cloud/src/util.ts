// Small shared pieces: errors, request bodies, ids, rate limits, the audit trail and the
// signing key.

import { b64url, loadSigningKey, randomBytes, type SigningKey, sha256 } from "@raptr/protocol/link";
import type { Context } from "hono";
import type { ContentfulStatusCode } from "hono/utils/http-status";
import type { AppEnv, Env } from "./env.ts";

export class ApiError extends Error {
  constructor(
    public status: ContentfulStatusCode,
    public code: string,
    message: string,
    public headers: Record<string, string> = {},
  ) {
    super(message);
  }
}

export const now = (): number => Math.floor(Date.now() / 1000);

/** Request bodies are small JSON objects; anything over 64 KiB is refused. */
const MAX_BODY = 64 * 1024;

export async function readBody(c: Context<AppEnv>): Promise<Record<string, unknown>> {
  const length = Number(c.req.header("content-length") ?? "0");
  if (length > MAX_BODY) throw new ApiError(413, "payload_too_large", "That request is too big.");
  const text = await c.req.text();
  if (text.length > MAX_BODY)
    throw new ApiError(413, "payload_too_large", "That request is too big.");
  if (text.trim() === "") return {};
  let body: unknown;
  try {
    body = JSON.parse(text);
  } catch {
    throw new ApiError(400, "bad_request", "The request body isn't valid JSON.");
  }
  if (typeof body !== "object" || body === null || Array.isArray(body)) {
    throw new ApiError(400, "bad_request", "The request body must be a JSON object.");
  }
  return body as Record<string, unknown>;
}

export function str(
  body: Record<string, unknown>,
  key: string,
  opts: { max?: number; optional?: boolean } = {},
): string | undefined {
  const v = body[key];
  if (v === undefined || v === null || v === "") {
    if (opts.optional) return undefined;
    throw new ApiError(400, "bad_request", `"${key}" is required.`);
  }
  if (typeof v !== "string") throw new ApiError(400, "bad_request", `"${key}" must be a string.`);
  if (v.length > (opts.max ?? 200)) throw new ApiError(400, "bad_request", `"${key}" is too long.`);
  return v;
}

export function reqStr(body: Record<string, unknown>, key: string, max?: number): string {
  return str(body, key, { max }) as string;
}

/** Opaque ids: a short prefix and 120 random bits in lowercase base32 (24 characters). */
export function newId(prefix: string): string {
  const alphabet = "abcdefghijklmnopqrstuvwxyz234567";
  const bytes = randomBytes(15);
  let out = "";
  let acc = 0;
  let bits = 0;
  for (const b of bytes) {
    acc = (acc << 8) | b;
    bits += 8;
    while (bits >= 5) {
      bits -= 5;
      out += alphabet[(acc >> bits) & 31];
    }
  }
  return `${prefix}_${out}`;
}

/** A random secret (cookie, device token, device code): 256 bits, base64url. */
export function newSecret(prefix = ""): string {
  return prefix + b64url(randomBytes(32));
}

export async function hashSecret(secret: string): Promise<string> {
  return b64url(await sha256(secret));
}

/** Pairing and device codes: 8 characters from an alphabet without look-alikes (0/O, 1/I/L). */
export const CODE_ALPHABET = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";

export function newCode(): string {
  // Rejection sampling keeps every character equally likely.
  let out = "";
  while (out.length < 8) {
    for (const b of randomBytes(16)) {
      if (b < 248 && out.length < 8) out += CODE_ALPHABET[b % 31];
    }
  }
  return out;
}

/** "abcd efgh", "ABCD-EFGH" and "abcdefgh" are all the code ABCDEFGH. */
export function normalizeCode(input: string): string | null {
  const code = input.toUpperCase().replace(/[\s-]/g, "");
  if (code.length !== 8) return null;
  for (const ch of code) if (!CODE_ALPHABET.includes(ch)) return null;
  return code;
}

export const formatCode = (code: string): string => `${code.slice(0, 4)}-${code.slice(4)}`;

export function clientIp(c: Context<AppEnv>): string {
  return c.req.header("cf-connecting-ip") ?? "unknown";
}

/**
 * The address a rate limit counts: IPv4 as it is, IPv6 by its /64 (one home or one
 * server gets a whole /64, so counting single addresses would be no limit at all).
 */
export function ipBucket(ip: string): string {
  if (!ip.includes(":")) return ip;
  const [head = "", tail = ""] = ip.toLowerCase().split("::");
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  // An embedded IPv4 tail (::ffff:1.2.3.4) is two groups.
  const groups = [
    ...left,
    ...Array(Math.max(0, 8 - left.length - right.length)).fill("0"),
    ...right,
  ];
  return `${groups
    .slice(0, 4)
    .map((g) => g.replace(/^0+(?=.)/, ""))
    .join(":")}::/64`;
}

/**
 * The network a rate limit counts as one sender: IPv4 by its /24, IPv6 by its /48 (one
 * customer of a host or ISP usually holds a whole /48, so /64s alone are cheap to rotate).
 */
export function netBucket(ip: string): string {
  if (!ip.includes(":")) {
    const parts = ip.split(".");
    return parts.length === 4 ? `${parts.slice(0, 3).join(".")}.0/24` : ip;
  }
  const groups = ipBucket(ip).replace("::/64", "").split(":");
  return `${groups.slice(0, 3).join(":")}::/48`;
}

// --- Rate limits ---------------------------------------------------------------------------

export interface Limit {
  bucket: string;
  max: number;
  /** Window length in seconds. */
  window: number;
}

export const LIMITS = {
  auth: { bucket: "auth", max: 30, window: 600 },
  pairStart: { bucket: "pair-start", max: 10, window: 3600 },
  pairClaim: { bucket: "pair-claim", max: 10, window: 600 },
  pairPoll: { bucket: "pair-poll", max: 600, window: 600 },
  deviceCode: { bucket: "device-code", max: 10, window: 3600 },
  deviceApprove: { bucket: "device-approve", max: 20, window: 600 },
  /** Per account: claiming codes and approving sign-ins, wherever the tries come from. */
  pairClaimUser: { bucket: "pair-claim-user", max: 20, window: 600 },
  deviceApproveUser: { bucket: "device-approve-user", max: 20, window: 600 },
  /** Wrong pairing codes per account and per network (/48 or /24): one sender's guessing
   *  stops here. The alphabet has 31^8 codes, a few hundred live at once. */
  pairClaimFailedUser: { bucket: "pair-claim-failed-user", max: 10, window: 600 },
  pairClaimFailedNet: { bucket: "pair-claim-failed-net", max: 30, window: 600 },
  /** Wrong pairing codes from everyone together: a breaker for guessing spread over
   *  thousands of accounts and networks, far above what one sender can reach. */
  pairClaimFailed: { bucket: "pair-claim-failed", max: 20000, window: 600 },
  deviceToken: { bucket: "device-token", max: 600, window: 600 },
  /** Email sign-in links per address (and email changes per account); and emails to one
   *  address, wherever they're asked from (keyed by a hash of it). */
  emailStart: { bucket: "email-start", max: 10, window: 3600 },
  /** Email sign-in links per network (IPv6 /48, IPv4 /24): rotating addresses within one
   *  doesn't give more. */
  emailStartNet: { bucket: "email-start-net", max: 30, window: 3600 },
  emailTarget: { bucket: "email-target", max: 5, window: 3600 },
  /** Authenticator and recovery codes per account: signing in, and changing 2FA. */
  mfaUser: { bucket: "mfa-user", max: 10, window: 600 },
  /** Profile changes per account: the name, and pictures (uploaded or copied from a
   *  provider). */
  profile: { bucket: "profile", max: 30, window: 3600 },
  /** Invites sent by email: per account (fewer for an account under a day old), per
   *  address, per org a day, and per recipient a day (apart from `emailTarget`). */
  inviteEmail: { bucket: "invite-email", max: 20, window: 3600 },
  inviteEmailNew: { bucket: "invite-email-new", max: 5, window: 86400 },
  inviteEmailIp: { bucket: "invite-email-ip", max: 20, window: 3600 },
  inviteEmailOrg: { bucket: "invite-email-org", max: 50, window: 86400 },
  inviteTarget: { bucket: "invite-target", max: 3, window: 86400 },
} satisfies Record<string, Limit>;

/** The longest window of any limit: the cleanup's fallback for buckets it doesn't know. */
export const LONGEST_WINDOW = 86400;

/** The limits' buckets grouped by window length, for the cleanup: a row goes once its
 *  window has ended. */
export function bucketsByWindow(limits: Limit[] = Object.values(LIMITS)): Map<number, string[]> {
  const out = new Map<number, string[]>();
  for (const l of limits) out.set(l.window, [...(out.get(l.window) ?? []), l.bucket]);
  return out;
}

/** Throws 429 if `limit` for `who` is already full, without counting a hit. */
export async function checkLimit(env: Env, limit: Limit, who: string): Promise<void> {
  const t = now();
  const window = Math.floor(t / limit.window) * limit.window;
  const row = await env.DB.prepare("SELECT count FROM rate_limits WHERE key = ? AND window = ?")
    .bind(`${limit.bucket}:${who}`, window)
    .first<{ count: number }>();
  if ((row?.count ?? 0) >= limit.max) {
    throw new ApiError(429, "rate_limited", "Too many tries. Wait a little and try again.", {
      "Retry-After": String(window + limit.window - t),
    });
  }
}

/** Counts one hit against `limit` for `who`; throws 429 once the window is full. */
export async function rateLimit(env: Env, limit: Limit, who: string): Promise<void> {
  const t = now();
  // The window's start time, so the hourly cleanup can drop old windows of any length.
  const window = Math.floor(t / limit.window) * limit.window;
  const row = await env.DB.prepare(
    `INSERT INTO rate_limits (key, window, count) VALUES (?, ?, 1)
     ON CONFLICT (key, window) DO UPDATE SET count = count + 1 RETURNING count`,
  )
    .bind(`${limit.bucket}:${who}`, window)
    .first<{ count: number }>();
  if ((row?.count ?? 0) > limit.max) {
    const retry = window + limit.window - t;
    throw new ApiError(429, "rate_limited", "Too many tries. Wait a little and try again.", {
      "Retry-After": String(retry),
    });
  }
}

// --- Audit ----------------------------------------------------------------------------------

/** The address the audit log keeps: IPv4 by its /24, IPv6 by its /64, never a whole one. */
export function ipPrefix(ip: string): string | null {
  if (ip.includes(":")) return ipBucket(ip);
  const parts = ip.split(".");
  if (parts.length !== 4 || !parts.every((p) => /^\d{1,3}$/.test(p))) return null;
  return `${parts.slice(0, 3).join(".")}.0/24`;
}

export interface AuditEntry {
  action: string;
  userId?: string | null;
  orgId?: string | null;
  deviceId?: string | null;
  machineId?: string | null;
  target?: string | null;
  detail?: string | null;
}

/** One audit row, as a statement (to batch with the change it records). */
export function auditStatement(c: Context<AppEnv>, entry: AuditEntry): D1PreparedStatement {
  return c.env.DB.prepare(
    "INSERT INTO audit (at, org_id, user_id, device_id, machine_id, action, target, detail, ip) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
  ).bind(
    now(),
    entry.orgId ?? null,
    entry.userId ?? null,
    entry.deviceId ?? null,
    entry.machineId ?? null,
    entry.action,
    entry.target ?? null,
    entry.detail?.slice(0, 500) ?? null,
    ipPrefix(clientIp(c)),
  );
}

export async function audit(c: Context<AppEnv>, entry: AuditEntry): Promise<void> {
  await auditStatement(c, entry).run();
}

// --- The signing key, loaded once per isolate ------------------------------------------------

let cached: { secret: string; key: Promise<SigningKey> } | undefined;

export function signingKey(env: Env): Promise<SigningKey> {
  if (!env.LINK_SIGNING_KEY) throw new ApiError(500, "internal", "LINK_SIGNING_KEY isn't set.");
  if (cached?.secret !== env.LINK_SIGNING_KEY) {
    cached = { secret: env.LINK_SIGNING_KEY, key: loadSigningKey(env.LINK_SIGNING_KEY) };
  }
  return cached.key;
}

export function appOrigins(env: Env): string[] {
  return env.APP_ORIGIN.split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

// --- Email addresses -------------------------------------------------------------------------

/** A plain local part: atext characters in dot-separated runs (no quotes, `<>`, commas,
 *  spaces, control or non-ASCII characters). */
const LOCAL = /^[A-Za-z0-9!#$%&'*+/=?^_`{|}~-]+(\.[A-Za-z0-9!#$%&'*+/=?^_`{|}~-]+)*$/;
/** A DNS label: letters, digits and inner hyphens. */
const LABEL = /^[A-Za-z0-9]([A-Za-z0-9-]{0,61}[A-Za-z0-9])?$/;

/**
 * An email address as stored (trimmed, then lowercased), or null unless it's a plain ASCII
 * `local@domain`: no display names (`"x" <a@b.c>`), quoted local parts or comments. The
 * check comes before lowercasing, so nothing (like the Kelvin sign) folds into ASCII.
 */
export function normalizeEmail(input: string): string | null {
  const email = input.trim();
  if (email.length > 254) return null;
  const at = email.lastIndexOf("@");
  if (at < 1 || email.indexOf("@") !== at) return null;
  const local = email.slice(0, at);
  const labels = email.slice(at + 1).split(".");
  if (local.length > 64 || !LOCAL.test(local)) return null;
  if (labels.length < 2 || !labels.every((l) => LABEL.test(l))) return null;
  if (!/^[A-Za-z]{2,63}$/.test(labels[labels.length - 1] as string)) return null;
  return email.toLowerCase();
}

/** Gmail ignores dots in the local part, and googlemail.com is the same mailbox. */
const GMAIL = new Set(["gmail.com", "googlemail.com"]);

/** The mailbox an address delivers to, for counting emails to it: `a+tag@x.y` is `a@x.y`,
 *  and at Gmail `a.d.a@gmail.com` is `ada@gmail.com`, so neither plus-addressing nor dots
 *  get around the per-address limit. */
export function mailboxKey(email: string): string {
  const at = email.lastIndexOf("@");
  let local = email.slice(0, at).split("+")[0] || email.slice(0, at);
  let domain = email.slice(at + 1);
  if (GMAIL.has(domain)) {
    local = local.replaceAll(".", "") || local;
    domain = "gmail.com";
  }
  return `${local}@${domain}`;
}
