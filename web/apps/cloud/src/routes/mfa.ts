// The authenticator app (TOTP), recovery codes, and the second step of an email-link or
// provider sign-in (`mfa/*`), which takes a passkey, an authenticator code or a recovery
// code, whichever the account has. A passkey sign-in never needs it, and a desktop's
// sign-in is approved from a browser that's signed in already.

import { Hono } from "hono";
import {
  deviceFields,
  finishSignIn,
  MFA_TRIES,
  type PendingIdentity,
  takeFlow,
} from "../accounts.ts";
import { requireAuth } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import {
  checkCode,
  dropRecoveryIfNoFactors,
  proveIfTwoFactor,
  proveItsYou,
  recoveryStatements,
  secondFactors,
  securityNotice,
  wrongCode,
} from "../factors.ts";
import { assertionOptions, verifyAssertion } from "../passkeys.ts";
import { base32, matchTotp, newTotpSecret, openSecret, otpauthUri, sealSecret } from "../totp.ts";
import {
  ApiError,
  audit,
  clientIp,
  ipBucket,
  LIMITS,
  now,
  rateLimit,
  readBody,
  reqStr,
} from "../util.ts";

const totpOn = () => new ApiError(409, "totp_enabled", "The authenticator app is set up already.");

export const mfaRoutes = new Hono<AppEnv>();

/** A new secret, pending until `enable` sees a code from it. With 2FA on (a passkey), a
 *  fresh check first: `code` (a recovery code) or `passkey: { flow_id, response }`. */
mfaRoutes.post("/totp/setup", requireAuth, async (c) => {
  const p = c.get("principal");
  const db = c.env.DB;
  if ((await secondFactors(c, p.userId)).totp) throw totpOn();
  await proveIfTwoFactor(c, p.userId, await readBody(c));
  const user = await db
    .prepare("SELECT email FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ email: string }>();
  const secret = newTotpSecret();
  await db
    .prepare(
      `INSERT INTO totp (user_id, secret, enabled_at, last_step, created_at) VALUES (?, ?, NULL, 0, ?)
       ON CONFLICT (user_id) DO UPDATE SET secret = excluded.secret, last_step = 0, created_at = excluded.created_at`,
    )
    .bind(p.userId, await sealSecret(c.env, p.userId, secret), now())
    .run();
  const text = base32(secret);
  return c.json({ secret: text, uri: otpauthUri(text, user?.email ?? p.userId) });
});

/** Turns the authenticator on. The account's first second factor also makes its recovery
 *  codes, returned this once (`recovery_codes`, else null). */
mfaRoutes.post("/totp/enable", requireAuth, async (c) => {
  const p = c.get("principal");
  await rateLimit(c.env, LIMITS.mfaUser, p.userId);
  const code = reqStr(await readBody(c), "code", 40).replace(/\s/g, "");
  const db = c.env.DB;
  const row = await db
    .prepare("SELECT secret, enabled_at FROM totp WHERE user_id = ?")
    .bind(p.userId)
    .first<{ secret: string; enabled_at: number | null }>();
  if (!row) throw new ApiError(400, "bad_request", "Set up the authenticator app first.");
  if (row.enabled_at) throw totpOn();
  const step = await matchTotp(await openSecret(c.env, p.userId, row.secret), code, now());
  if (step === null) throw wrongCode();
  const before = await secondFactors(c, p.userId);
  const recovery = before.passkey ? null : await recoveryStatements(c, p.userId);
  const [enabled] = await db.batch([
    db
      .prepare(
        "UPDATE totp SET enabled_at = ?, last_step = ? WHERE user_id = ? AND enabled_at IS NULL",
      )
      .bind(now(), step, p.userId),
    ...(recovery?.statements ?? []),
  ]);
  if (enabled?.meta.changes !== 1) throw totpOn();
  await audit(c, { action: "totp_enabled", userId: p.userId, deviceId: p.deviceId });
  await securityNotice(
    c,
    p.userId,
    recovery
      ? "An authenticator app was set up and two-factor authentication turned on"
      : "An authenticator app was set up",
  );
  return c.json({ recovery_codes: recovery?.codes ?? null });
});

/** Turns the authenticator off (a fresh check first). If it was the last second factor,
 *  2FA is off and the recovery codes go. */
mfaRoutes.delete("/totp", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const f = await secondFactors(c, p.userId);
  if (!f.totp) throw new ApiError(404, "not_found", "The authenticator app isn't set up.");
  await proveItsYou(c, p.userId, body);
  const db = c.env.DB;
  await db.batch([
    db.prepare("DELETE FROM totp WHERE user_id = ?").bind(p.userId),
    dropRecoveryIfNoFactors(c, p.userId),
  ]);
  await audit(c, { action: "totp_disabled", userId: p.userId, deviceId: p.deviceId });
  const after = await secondFactors(c, p.userId);
  await securityNotice(
    c,
    p.userId,
    after.passkey
      ? "The authenticator app was turned off"
      : "The authenticator app was turned off, and two-factor authentication with it",
  );
  return c.json({ ok: true, two_factor: after.passkey });
});

/** New recovery codes (a fresh check first); the old ones stop working. */
mfaRoutes.post("/recovery-codes", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const f = await secondFactors(c, p.userId);
  if (!f.passkey && !f.totp)
    throw new ApiError(
      409,
      "two_factor_off",
      "Add a passkey or an authenticator app first: recovery codes stand in for them.",
    );
  await proveItsYou(c, p.userId, body);
  const { codes, statements } = await recoveryStatements(c, p.userId);
  await c.env.DB.batch(statements);
  await audit(c, { action: "recovery_codes_renewed", userId: p.userId, deviceId: p.deviceId });
  await securityNotice(c, p.userId, "New recovery codes were made (the old ones stopped working)");
  return c.json({ recovery_codes: codes });
});

// The second step -----------------------------------------------------------------------------

const expired = () =>
  new ApiError(
    400,
    "mfa_expired",
    "That sign-in expired or had too many wrong tries. Start signing in again.",
  );

/** What the second step can take for this account, and (with a passkey) the options for
 *  the browser's prompt. */
mfaRoutes.post("/mfa/options", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const flowId = reqStr(await readBody(c), "flow_id", 64);
  const db = c.env.DB;
  const flow = await db
    .prepare("SELECT user_id FROM challenges WHERE id = ? AND purpose = 'mfa' AND expires_at > ?")
    .bind(flowId, now())
    .first<{ user_id: string }>();
  if (!flow) throw expired();
  const f = await secondFactors(c, flow.user_id);
  let options = null;
  if (f.passkey) {
    options = await assertionOptions(c, flow.user_id);
    await db
      .prepare("UPDATE challenges SET data = json_set(data, '$.webauthn', ?) WHERE id = ?")
      .bind(options.challenge, flowId)
      .run();
  }
  return c.json({ passkey: f.passkey, totp: f.totp, recovery: f.recoveryLeft > 0, options });
});

/** The second step: `code` (authenticator or recovery) or `response` (a passkey, over the
 *  options above). 5 tries per flow. */
mfaRoutes.post("/mfa/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const flowId = reqStr(body, "flow_id", 64);
  const db = c.env.DB;
  // Counted before checking, so tries racing each other still count.
  const flow = await db
    .prepare(
      `UPDATE challenges SET challenge = CAST(challenge AS INTEGER) + 1
       WHERE id = ? AND purpose = 'mfa' AND expires_at > ? RETURNING challenge, user_id, data`,
    )
    .bind(flowId, now())
    .first<{ challenge: string | number; user_id: string; data: string | null }>();
  if (!flow) throw expired();
  await rateLimit(c.env, LIMITS.mfaUser, flow.user_id);
  const tries = Number(flow.challenge);
  const data = JSON.parse(flow.data ?? "{}") as {
    method: string;
    device: ReturnType<typeof deviceFields>;
    webauthn?: string;
    identity?: PendingIdentity;
  };
  let ok = false;
  let recoveryUsed = false;
  let failure = wrongCode();
  if (tries <= MFA_TRIES) {
    if (body.response !== undefined) {
      if (!data.webauthn)
        throw new ApiError(400, "bad_request", "Ask for the passkey options first.");
      try {
        await verifyAssertion(c, body.response, data.webauthn, flow.user_id);
        ok = true;
      } catch (e) {
        if (e instanceof ApiError) failure = e;
      }
    } else {
      const used = await checkCode(c, flow.user_id, reqStr(body, "code", 40));
      ok = used !== null;
      recoveryUsed = used === "recovery";
    }
  }
  if (!ok) {
    if (tries >= MFA_TRIES) {
      await db.prepare("DELETE FROM challenges WHERE id = ?").bind(flowId).run();
      throw expired();
    }
    throw failure;
  }
  const taken = await takeFlow(c, flowId, "mfa");
  if (!taken) throw expired();
  const sent = deviceFields(body);
  const device =
    body.device === undefined ? { ...data.device, id: sent.id ?? data.device.id } : sent;
  return c.json(
    await finishSignIn(c, {
      userId: flow.user_id,
      method: data.method,
      device,
      skipMfa: true,
      identity: data.identity,
      recoveryUsed,
    }),
  );
});
