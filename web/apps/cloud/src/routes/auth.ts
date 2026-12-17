// Passkeys (WebAuthn): signing in with one, adding and removing them, and signing out; and
// which ways in this Cloud offers. Accounts are made by email (routes/email.ts) or a
// provider (routes/oauth.ts); passkeys are added once signed in. A passkey sign-in needs
// no second step and no email: with user verification it's two factors already. A
// passkey is also a second factor for email-link and provider sign-ins.

import { b64url, utf8 } from "@raptr/protocol/link";
import type { RegistrationResponseJSON } from "@simplewebauthn/server";
import { generateRegistrationOptions, verifyRegistrationResponse } from "@simplewebauthn/server";
import { type Context, Hono } from "hono";
import { deviceFields, finishSignIn, signInMethods } from "../accounts.ts";
import { clearSessionCookie, requireAuth } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import {
  dropRecoveryIfNoFactors,
  proveIfTwoFactor,
  proveItsYou,
  recoveryStatements,
  secondFactors,
  securityNotice,
} from "../factors.ts";
import { assertionOptions, passkeyFailed, verifyAssertion } from "../passkeys.ts";
import { checkName } from "../profile.ts";
import {
  ApiError,
  appOrigins,
  audit,
  clientIp,
  ipBucket,
  LIMITS,
  newId,
  now,
  rateLimit,
  readBody,
  reqStr,
  str,
} from "../util.ts";
import { revokeDevice } from "./devices.ts";

/** A passkey ceremony must finish within 5 minutes. */
export const CHALLENGE_TTL = 300;

type Purpose = "login" | "add" | "reauth";

export async function saveChallenge(
  c: Context<AppEnv>,
  purpose: Purpose,
  challenge: string,
  userId: string | null,
): Promise<string> {
  const id = newId("wa");
  await c.env.DB.prepare(
    "INSERT INTO challenges (id, challenge, purpose, user_id, data, expires_at) VALUES (?, ?, ?, ?, NULL, ?)",
  )
    .bind(id, challenge, purpose, userId, now() + CHALLENGE_TTL)
    .run();
  return id;
}

/** Takes a pending challenge out (single use). */
async function takeChallenge(c: Context<AppEnv>, flowId: string, purpose: Purpose) {
  const row = await c.env.DB.prepare(
    "DELETE FROM challenges WHERE id = ? AND purpose = ? RETURNING challenge, user_id, expires_at",
  )
    .bind(flowId, purpose)
    .first<{ challenge: string; user_id: string | null; expires_at: number }>();
  if (!row || row.expires_at <= now()) {
    throw new ApiError(400, "webauthn_failed", "That sign-in took too long. Try again.");
  }
  return row;
}

export const authRoutes = new Hono<AppEnv>();

/** Which ways in this Cloud offers, for the sign-in screen. */
authRoutes.get("/methods", (c) => c.json(signInMethods(c.env)));

authRoutes.post("/login/options", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const options = await assertionOptions(c);
  const flowId = await saveChallenge(c, "login", options.challenge, null);
  return c.json({ flow_id: flowId, options });
});

authRoutes.post("/login/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const pending = await takeChallenge(c, reqStr(body, "flow_id"), "login");
  const { userId } = await verifyAssertion(c, body.response, pending.challenge);
  // A browser that signed in before can keep its device (and its E2E key).
  return c.json(
    await finishSignIn(c, { userId, method: "passkey", device: deviceFields(body), skipMfa: true }),
  );
});

/** A passkey assertion that confirms it's you before a sensitive change (`proveItsYou`). */
authRoutes.post("/reauth/options", requireAuth, async (c) => {
  const p = c.get("principal");
  const options = await assertionOptions(c, p.userId);
  if (!options.allowCredentials?.length)
    throw new ApiError(404, "not_found", "This account has no passkey.");
  const flowId = await saveChallenge(c, "reauth", options.challenge, p.userId);
  return c.json({ flow_id: flowId, options });
});

/** Signing out ends the session and revokes this device, closing its Cloud sessions. */
authRoutes.post("/logout", requireAuth, async (c) => {
  const p = c.get("principal");
  await revokeDevice(c, p.userId, p.deviceId);
  clearSessionCookie(c);
  await audit(c, { action: "sign_out", userId: p.userId, deviceId: p.deviceId });
  return c.json({ ok: true });
});

/** The options for adding a passkey. With 2FA on, a fresh check with a factor the account
 *  has already (`code`, or `passkey: { flow_id, response }`). */
authRoutes.post("/passkeys/options", requireAuth, async (c) => {
  const p = c.get("principal");
  await proveIfTwoFactor(c, p.userId, await readBody(c));
  const user = await c.env.DB.prepare("SELECT name, email FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ name: string; email: string }>();
  const existing = await c.env.DB.prepare("SELECT id FROM passkeys WHERE user_id = ?")
    .bind(p.userId)
    .all<{ id: string }>();
  const options = await generateRegistrationOptions({
    rpName: c.env.RP_NAME,
    rpID: c.env.RP_ID,
    userName: user?.email ?? p.userId,
    userDisplayName: user?.name ?? "",
    userID: utf8(p.userId),
    attestationType: "none",
    excludeCredentials: existing.results.map((r) => ({ id: r.id })),
    authenticatorSelection: { residentKey: "required", userVerification: "required" },
  });
  const flowId = await saveChallenge(c, "add", options.challenge, p.userId);
  return c.json({ flow_id: flowId, options });
});

/** Adds a passkey. The account's first second factor also makes its recovery codes,
 *  returned this once (`recovery_codes`, else null). */
authRoutes.post("/passkeys", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  // Checked first, so a bad name doesn't use up the ceremony. It reaches the security notice.
  const asked = str(body, "name", { max: 400, optional: true });
  const name = asked === undefined ? "Passkey" : checkName(asked, "A passkey's name", 100);
  const pending = await takeChallenge(c, reqStr(body, "flow_id"), "add");
  if (pending.user_id !== p.userId) throw passkeyFailed();
  let info: Awaited<ReturnType<typeof verifyRegistrationResponse>>["registrationInfo"];
  try {
    const v = await verifyRegistrationResponse({
      response: body.response as RegistrationResponseJSON,
      expectedChallenge: pending.challenge,
      expectedOrigin: appOrigins(c.env),
      expectedRPID: c.env.RP_ID,
      requireUserVerification: true,
    });
    info = v.verified ? v.registrationInfo : undefined;
  } catch {
    info = undefined;
  }
  if (!info) throw passkeyFailed();
  const before = await secondFactors(c, p.userId);
  const recovery = before.passkey || before.totp ? null : await recoveryStatements(c, p.userId);
  const db = c.env.DB;
  try {
    await db.batch([
      db
        .prepare(
          `INSERT INTO passkeys (id, user_id, public_key, counter, transports, device_type, backed_up, name, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
        )
        .bind(
          info.credential.id,
          p.userId,
          b64url(info.credential.publicKey),
          info.credential.counter,
          JSON.stringify(info.credential.transports ?? []),
          info.credentialDeviceType,
          info.credentialBackedUp ? 1 : 0,
          name,
          now(),
        ),
      ...(recovery?.statements ?? []),
      // An authenticator set up but never turned on doesn't outlive a new factor: turning it
      // on later must have been proven with one.
      db.prepare("DELETE FROM totp WHERE user_id = ? AND enabled_at IS NULL").bind(p.userId),
    ]);
  } catch {
    throw new ApiError(409, "conflict", "That passkey is already on an account.");
  }
  await securityNotice(
    c,
    p.userId,
    recovery
      ? `A passkey ("${name}") was added and two-factor authentication turned on`
      : `A passkey ("${name}") was added`,
  );
  await audit(c, {
    action: "passkey_added",
    userId: p.userId,
    deviceId: p.deviceId,
    target: info.credential.id,
  });
  return c.json({ id: info.credential.id, name, recovery_codes: recovery?.codes ?? null });
});

/** Removes a passkey, after a fresh check (a passkey means 2FA is on): `code`, or
 *  `passkey: { flow_id, response }`. The last second factor going turns 2FA off and drops
 *  the recovery codes. */
authRoutes.delete("/passkeys/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const id = c.req.param("id");
  const body = await readBody(c);
  const db = c.env.DB;
  const row = await db
    .prepare("SELECT name FROM passkeys WHERE id = ? AND user_id = ?")
    .bind(id, p.userId)
    .first<{ name: string }>();
  if (!row) throw new ApiError(404, "not_found", "No such passkey.");
  await proveItsYou(c, p.userId, body);
  // Deleted only while another factor stays, so removals racing each other can't both pass
  // as "not the last" and leave 2FA off with its recovery codes.
  const kept = await db
    .prepare(
      `DELETE FROM passkeys WHERE id = ?1 AND user_id = ?2
         AND ((SELECT COUNT(*) FROM passkeys WHERE user_id = ?2) > 1
           OR EXISTS (SELECT 1 FROM totp WHERE user_id = ?2 AND enabled_at IS NOT NULL))`,
    )
    .bind(id, p.userId)
    .run();
  let last = false;
  if (kept.meta.changes !== 1) {
    // The last factor (proven above): 2FA goes off, and the recovery codes with it.
    const [gone] = await db.batch([
      db.prepare("DELETE FROM passkeys WHERE id = ? AND user_id = ?").bind(id, p.userId),
      dropRecoveryIfNoFactors(c, p.userId),
    ]);
    if (gone?.meta.changes !== 1) throw new ApiError(404, "not_found", "No such passkey.");
    last = true;
  }
  await audit(c, { action: "passkey_removed", userId: p.userId, deviceId: p.deviceId, target: id });
  await securityNotice(
    c,
    p.userId,
    last
      ? `A passkey ("${row.name}") was removed and two-factor authentication turned off`
      : `A passkey ("${row.name}") was removed`,
  );
  const f = await secondFactors(c, p.userId);
  return c.json({ ok: true, two_factor: f.passkey || f.totp });
});
