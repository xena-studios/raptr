// Devices: the desktop sign-in (device authorization flow), the device list, revoking a
// device, and each device's E2E key.

import { importP256Public, p256Thumbprint } from "@raptr/protocol/link";
import { type Context, Hono } from "hono";
import { createDevice, requireAuth } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import { proveIfTwoFactor, securityNotice } from "../factors.ts";
import { fitName, nameFitsEmail } from "../profile.ts";
import { revokeDeviceOn } from "../teams.ts";
import {
  ApiError,
  appOrigins,
  audit,
  clientIp,
  formatCode,
  hashSecret,
  ipBucket,
  LIMITS,
  newCode,
  newSecret,
  normalizeCode,
  now,
  rateLimit,
  readBody,
  reqStr,
  str,
} from "../util.ts";

const DEVICE_CODE_TTL = 600;
const POLL_INTERVAL = 5;

/** Checks a device's P-256 public key (65-byte uncompressed point, base64url). */
export async function checkDeviceKey(
  publicKey: string,
): Promise<{ publicKey: string; keyId: string }> {
  try {
    const keyId = await p256Thumbprint(publicKey);
    await importP256Public(publicKey); // checks the point is on the curve
    return { publicKey, keyId };
  } catch {
    throw new ApiError(
      400,
      "bad_request",
      '"public_key" must be a P-256 public key (65 bytes, base64url).',
    );
  }
}

/**
 * Revokes a device: its sessions and token stop working, and every machine the user can
 * reach is told, so the relay closes the device's sessions and the engine drops them.
 */
export async function revokeDevice(
  c: Context<AppEnv>,
  userId: string,
  deviceId: string,
): Promise<void> {
  const db = c.env.DB;
  await db.batch([
    db
      .prepare("UPDATE devices SET revoked_at = ?, token_hash = NULL WHERE id = ? AND user_id = ?")
      .bind(now(), deviceId, userId),
    db.prepare("DELETE FROM sessions WHERE device_id = ?").bind(deviceId),
  ]);
  const machines = await db
    .prepare(
      `SELECT m.id FROM machines m JOIN org_members om ON om.org_id = m.org_id
       WHERE om.user_id = ? AND m.unlinked_at IS NULL`,
    )
    .bind(userId)
    .all<{ id: string }>();
  await revokeDeviceOn(
    c,
    machines.results.map((m) => m.id),
    deviceId,
  );
}

export const deviceRoutes = new Hono<AppEnv>();

// --- Desktop sign-in (RFC 8628) ------------------------------------------------------------

deviceRoutes.post("/device/code", async (c) => {
  await rateLimit(c.env, LIMITS.deviceCode, ipBucket(clientIp(c)));
  const body = await readBody(c);
  // The desktop's own name for itself ("Raptr on <host>"): cleaned, never refused.
  const name = fitName(str(body, "name", { max: 400, optional: true }), "Raptr desktop", 100, {
    links: true,
  });
  const pub = str(body, "public_key", { max: 200, optional: true });
  if (pub) await checkDeviceKey(pub);
  const deviceCode = newSecret("rdc_");
  const t = now();
  let userCode = "";
  for (let attempt = 0; ; attempt++) {
    userCode = newCode();
    const r = await c.env.DB.prepare(
      `INSERT INTO device_codes (id, user_code, name, public_key, created_at, expires_at, ip, location)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (user_code) DO NOTHING`,
    )
      .bind(
        await hashSecret(deviceCode),
        userCode,
        name,
        pub ?? null,
        t,
        t + DEVICE_CODE_TTL,
        clientIp(c),
        roughLocation(c),
      )
      .run();
    if (r.meta.changes === 1) break;
    if (attempt > 5) throw new ApiError(500, "internal", "Couldn't make a code. Try again.");
  }
  const base = `${appOrigins(c.env)[0]}/device`;
  return c.json({
    device_code: deviceCode,
    user_code: formatCode(userCode),
    verification_uri: base,
    verification_uri_complete: `${base}?code=${formatCode(userCode)}`,
    expires_in: DEVICE_CODE_TTL,
    interval: POLL_INTERVAL,
  });
});

/** Cloudflare's guess at where a request came from: "Lyon, FR", or null. */
function roughLocation(c: Context<AppEnv>): string | null {
  const cf = (c.req.raw as { cf?: { city?: unknown; country?: unknown } }).cf;
  const parts = [cf?.city, cf?.country].filter(
    (p): p is string => typeof p === "string" && p.length > 0,
  );
  return parts.length ? parts.join(", ").slice(0, 100) : null;
}

interface PendingCode {
  id: string;
  name: string;
  created_at: number;
  expires_at: number;
  ip: string | null;
  location: string | null;
}

/** A desktop's code that's still waiting for an answer, or 404 invalid_code. */
async function pendingCode(c: Context<AppEnv>, raw: string): Promise<PendingCode> {
  const code = normalizeCode(raw);
  const row = code
    ? await c.env.DB.prepare(
        `SELECT id, name, created_at, expires_at, ip, location FROM device_codes
         WHERE user_code = ? AND approved_by IS NULL AND denied = 0`,
      )
        .bind(code)
        .first<PendingCode>()
    : null;
  if (!row || row.expires_at <= now()) {
    throw new ApiError(
      404,
      "invalid_code",
      "That code isn't valid. Check it, or start again on the desktop.",
    );
  }
  return row;
}

/** What's asking to sign in, before it's approved: its name, when and where it started. */
deviceRoutes.post("/device/lookup", requireAuth, async (c) => {
  const p = c.get("principal");
  await rateLimit(c.env, LIMITS.deviceApprove, ipBucket(clientIp(c)));
  await rateLimit(c.env, LIMITS.deviceApproveUser, p.userId);
  const body = await readBody(c);
  const row = await pendingCode(c, reqStr(body, "user_code", 20));
  return c.json({ name: row.name, created_at: row.created_at, ip: row.ip, location: row.location });
});

deviceRoutes.post("/device/approve", requireAuth, async (c) => {
  const p = c.get("principal");
  await rateLimit(c.env, LIMITS.deviceApprove, ipBucket(clientIp(c)));
  await rateLimit(c.env, LIMITS.deviceApproveUser, p.userId);
  const body = await readBody(c);
  const deny = body.deny === true;
  const row = await pendingCode(c, reqStr(body, "user_code", 20));
  // A desktop gets a long-lived token to the whole account: with 2FA on, approving takes a
  // fresh check (`code`, or `passkey: { flow_id, response }`). Declining never does.
  if (!deny) await proveIfTwoFactor(c, p.userId, body);
  // Conditional, so two answers at once can't both win.
  const answered = await c.env.DB.prepare(
    deny
      ? "UPDATE device_codes SET denied = 1 WHERE id = ? AND approved_by IS NULL AND denied = 0"
      : "UPDATE device_codes SET approved_by = ? WHERE id = ? AND approved_by IS NULL AND denied = 0",
  )
    .bind(...(deny ? [row.id] : [p.userId, row.id]))
    .run();
  if (answered.meta.changes !== 1)
    throw new ApiError(404, "invalid_code", "That code was already answered.");
  return c.json({ ok: true, name: row.name, approved: !deny });
});

deviceRoutes.post("/device/token", async (c) => {
  await rateLimit(c.env, LIMITS.deviceToken, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const id = await hashSecret(reqStr(body, "device_code", 100));
  const t = now();
  const row = await c.env.DB.prepare(
    "SELECT name, public_key, expires_at, last_polled_at, approved_by, denied FROM device_codes WHERE id = ?",
  )
    .bind(id)
    .first<{
      name: string;
      public_key: string | null;
      expires_at: number;
      last_polled_at: number | null;
      approved_by: string | null;
      denied: number;
    }>();
  const poll = (error: string, message: string) => new ApiError(400, error, message);
  if (!row || row.expires_at <= t) {
    if (row) await c.env.DB.prepare("DELETE FROM device_codes WHERE id = ?").bind(id).run();
    throw poll("expired_token", "The code expired. Start signing in again.");
  }
  if (row.denied) {
    await c.env.DB.prepare("DELETE FROM device_codes WHERE id = ?").bind(id).run();
    throw poll("access_denied", "Sign-in was declined.");
  }
  if (!row.approved_by) {
    const tooSoon = row.last_polled_at !== null && t - row.last_polled_at < POLL_INTERVAL - 1;
    await c.env.DB.prepare("UPDATE device_codes SET last_polled_at = ? WHERE id = ?")
      .bind(t, id)
      .run();
    if (tooSoon) throw poll("slow_down", "Polling too fast; wait 5 more seconds between tries.");
    throw poll("authorization_pending", "Waiting for you to approve the sign-in in your browser.");
  }
  // Single use: only one poll can take an approved code.
  const taken = await c.env.DB.prepare("DELETE FROM device_codes WHERE id = ? RETURNING id")
    .bind(id)
    .first();
  if (!taken) throw poll("expired_token", "The code expired. Start signing in again.");
  const token = newSecret("rdt_");
  const key = row.public_key ? await checkDeviceKey(row.public_key) : undefined;
  const userId = row.approved_by;
  const deviceId = await createDevice(c, userId, {
    name: row.name,
    kind: "desktop",
    publicKey: key?.publicKey,
    keyId: key?.keyId,
    tokenHash: await hashSecret(token),
  });
  await audit(c, { action: "signed_in", userId, deviceId, target: "desktop" });
  await securityNotice(
    c,
    userId,
    nameFitsEmail(row.name) ? `A desktop app ("${row.name}") signed in` : "A desktop app signed in",
  );
  return c.json({ token, device_id: deviceId, user_id: userId });
});

// --- The device list ------------------------------------------------------------------------

deviceRoutes.get("/devices", requireAuth, async (c) => {
  const p = c.get("principal");
  const rows = await c.env.DB.prepare(
    `SELECT id, name, kind, key_id, created_at, last_used_at FROM devices
     WHERE user_id = ? AND revoked_at IS NULL ORDER BY created_at`,
  )
    .bind(p.userId)
    .all<{
      id: string;
      name: string;
      kind: string;
      key_id: string | null;
      created_at: number;
      last_used_at: number | null;
    }>();
  return c.json(
    rows.results.map((d) => ({
      id: d.id,
      name: d.name,
      kind: d.kind,
      key_id: d.key_id,
      created_at: d.created_at,
      last_used_at: d.last_used_at,
      current: d.id === p.deviceId,
    })),
  );
});

deviceRoutes.delete("/devices/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const id = c.req.param("id");
  const row = await c.env.DB.prepare(
    "SELECT id FROM devices WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
  )
    .bind(id, p.userId)
    .first();
  if (!row) throw new ApiError(404, "not_found", "No such device.");
  await revokeDevice(c, p.userId, id);
  await audit(c, { action: "device_revoked", userId: p.userId, deviceId: p.deviceId, target: id });
  return c.json({ ok: true });
});

/** A device registers or rotates its own E2E key (never another device's). */
deviceRoutes.post("/devices/:id/key", requireAuth, async (c) => {
  const p = c.get("principal");
  const id = c.req.param("id");
  if (id !== p.deviceId) throw new ApiError(403, "forbidden", "A device can only set its own key.");
  const body = await readBody(c);
  const key = await checkDeviceKey(reqStr(body, "public_key", 200));
  await c.env.DB.prepare(
    "UPDATE devices SET public_key = ?, key_id = ? WHERE id = ? AND revoked_at IS NULL",
  )
    .bind(key.publicKey, key.keyId, id)
    .run();
  return c.json({ key_id: key.keyId });
});
