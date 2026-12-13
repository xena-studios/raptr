// Who is calling: a browser session cookie, a desktop device token (Bearer), a service
// account's API token (Bearer rat_…), or (only for the client WebSocket) a short-lived ticket.
import type { Context, MiddlewareHandler } from "hono";
import { deleteCookie, getCookie, setCookie } from "hono/cookie";
import type { AppEnv, Principal } from "./env.ts";
import { ApiError, hashSecret, newId, newSecret, now } from "./util.ts";

// `__Host-`: the browser only takes it Secure, from this host, with Path=/ and no Domain.
export const SESSION_COOKIE = "__Host-raptr_session";
/** Browser sessions last 30 days. */
const SESSION_TTL = 30 * 24 * 3600;
/** last_used_at is written at most this often per device, in seconds. */
const TOUCH_EVERY = 300;

async function touchDevice(c: Context<AppEnv>, deviceId: string): Promise<void> {
  const t = now();
  await c.env.DB.prepare(
    "UPDATE devices SET last_used_at = ? WHERE id = ? AND (last_used_at IS NULL OR last_used_at < ?)",
  )
    .bind(t, deviceId, t - TOUCH_EVERY)
    .run();
}

/** An API token, `rat_<id>.<secret>` (a third part, the E2E key, is ignored), if it's live. */
async function apiTokenPrincipal(c: Context<AppEnv>, token: string): Promise<Principal | null> {
  const [id, secret] = token.slice(4).split(".");
  if (!id || !secret) return null;
  const t = now();
  const row = await c.env.DB.prepare(
    `SELECT t.secret_hash, t.last_used_at, t.service_account_id FROM api_tokens t
     WHERE t.id = ? AND t.revoked_at IS NULL AND (t.expires_at IS NULL OR t.expires_at > ?)`,
  )
    .bind(id, t)
    .first<{ secret_hash: string; last_used_at: number | null; service_account_id: string }>();
  // Comparing hashes, so the time taken says nothing about the secret.
  if (!row || row.secret_hash !== (await hashSecret(secret))) return null;
  if (row.last_used_at === null || row.last_used_at < t - TOUCH_EVERY) {
    await c.env.DB.prepare("UPDATE api_tokens SET last_used_at = ? WHERE id = ?").bind(t, id).run();
  }
  return { userId: row.service_account_id, deviceId: id, via: "api_token", service: true };
}

/**
 * The user (or service account) and device (or API token) named by a ticket, if the
 * device is still signed in and the user may still use it.
 */
export async function ticketPrincipal(
  c: Context<AppEnv>,
  userId: string,
  deviceId: string,
): Promise<Principal | null> {
  const dev = await c.env.DB.prepare(
    "SELECT id FROM devices WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
  )
    .bind(deviceId, userId)
    .first();
  if (dev) return { userId, deviceId, via: "ticket" };
  const tok = await c.env.DB.prepare(
    `SELECT id FROM api_tokens WHERE id = ? AND service_account_id = ? AND revoked_at IS NULL
     AND (expires_at IS NULL OR expires_at > ?)`,
  )
    .bind(deviceId, userId, now())
    .first();
  return tok ? { userId, deviceId, via: "ticket", service: true } : null;
}

export async function resolvePrincipal(c: Context<AppEnv>): Promise<Principal | null> {
  const auth = c.req.header("authorization");
  if (auth) {
    const m = /^Bearer (\S+)$/.exec(auth);
    if (!m) return null;
    if (m[1]?.startsWith("rat_")) return apiTokenPrincipal(c, m[1]);
    const row = await c.env.DB.prepare(
      "SELECT id, user_id FROM devices WHERE token_hash = ? AND revoked_at IS NULL",
    )
      .bind(await hashSecret(m[1] as string))
      .first<{ id: string; user_id: string }>();
    if (!row) return null;
    await touchDevice(c, row.id);
    return { userId: row.user_id, deviceId: row.id, via: "bearer" };
  }
  const cookie = getCookie(c, SESSION_COOKIE);
  if (cookie) {
    const id = await hashSecret(cookie);
    const row = await c.env.DB.prepare(
      `SELECT s.user_id, s.device_id FROM sessions s JOIN devices d ON d.id = s.device_id
       WHERE s.id = ? AND s.expires_at > ? AND d.revoked_at IS NULL`,
    )
      .bind(id, now())
      .first<{ user_id: string; device_id: string }>();
    if (!row) return null;
    await touchDevice(c, row.device_id);
    return { userId: row.user_id, deviceId: row.device_id, via: "cookie", sessionId: id };
  }
  return null;
}

/** Signed in as a person (a browser or desktop device). API tokens get 403 here. */
export const requireAuth: MiddlewareHandler<AppEnv> = async (c, next) => {
  const p = await resolvePrincipal(c);
  if (!p) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  if (p.service) throw new ApiError(403, "forbidden", "An API token can't do that.");
  c.set("principal", p);
  await next();
};

/** Signed in as a person, or with an API token: only the machine list, link tokens,
 *  tickets and sessions take this. */
export const requireAuthOrToken: MiddlewareHandler<AppEnv> = async (c, next) => {
  const p = await resolvePrincipal(c);
  if (!p) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  c.set("principal", p);
  await next();
};

/** Creates a device (one browser or desktop app) for a user. */
export async function createDevice(
  c: Context<AppEnv>,
  userId: string,
  opts: {
    name: string;
    kind: "web" | "desktop";
    publicKey?: string;
    keyId?: string;
    tokenHash?: string;
  },
): Promise<string> {
  const id = newId("dev");
  await c.env.DB.prepare(
    `INSERT INTO devices (id, user_id, name, kind, public_key, key_id, token_hash, created_at, last_used_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  )
    .bind(
      id,
      userId,
      opts.name,
      opts.kind,
      opts.publicKey ?? null,
      opts.keyId ?? null,
      opts.tokenHash ?? null,
      now(),
      now(),
    )
    .run();
  return id;
}

/** Starts a browser session for a device and sets the cookie. */
export async function startSession(
  c: Context<AppEnv>,
  userId: string,
  deviceId: string,
): Promise<void> {
  const secret = newSecret();
  const t = now();
  await c.env.DB.prepare(
    "INSERT INTO sessions (id, user_id, device_id, created_at, expires_at) VALUES (?, ?, ?, ?, ?)",
  )
    .bind(await hashSecret(secret), userId, deviceId, t, t + SESSION_TTL)
    .run();
  setCookie(c, SESSION_COOKIE, secret, {
    httpOnly: true,
    secure: true,
    sameSite: "Lax",
    path: "/",
    maxAge: SESSION_TTL,
  });
}

export function clearSessionCookie(c: Context<AppEnv>): void {
  deleteCookie(c, SESSION_COOKIE, { path: "/", secure: true });
}
