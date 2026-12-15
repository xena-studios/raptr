// Second factors: passkeys and an authenticator app (TOTP), with recovery codes for when
// both are out of reach. An account with either has 2FA on: every email-link or provider
// sign-in finishes with one. Recovery codes are made with the first factor and go with
// the last.
//
// With 2FA on, every change to the ways in (adding or removing a passkey, setting up or
// turning off the authenticator, new recovery codes, connecting or disconnecting a
// provider, changing the email) needs a fresh check with a factor the account already has,
// so a stolen session can't swap in its own. Each change is emailed to the account.

import type { Context } from "hono";
import { sendEmail, shortEmail } from "./email.ts";
import type { AppEnv } from "./env.ts";
import { verifyAssertion } from "./passkeys.ts";
import {
  hashRecoveryCode,
  matchTotp,
  newRecoveryCodes,
  normalizeRecoveryCode,
  openSecret,
} from "./totp.ts";
import { ApiError, LIMITS, newId, now, rateLimit } from "./util.ts";

export interface Factors {
  passkey: boolean;
  totp: boolean;
  recoveryLeft: number;
}

export async function secondFactors(c: Context<AppEnv>, userId: string): Promise<Factors> {
  const db = c.env.DB;
  const [pk, totp, rc] = await db.batch<{ n: number }>([
    db.prepare("SELECT COUNT(*) AS n FROM passkeys WHERE user_id = ?").bind(userId),
    db
      .prepare("SELECT COUNT(*) AS n FROM totp WHERE user_id = ? AND enabled_at IS NOT NULL")
      .bind(userId),
    db
      .prepare("SELECT COUNT(*) AS n FROM recovery_codes WHERE user_id = ? AND used_at IS NULL")
      .bind(userId),
  ]);
  return {
    passkey: (pk?.results[0]?.n ?? 0) > 0,
    totp: (totp?.results[0]?.n ?? 0) > 0,
    recoveryLeft: rc?.results[0]?.n ?? 0,
  };
}

export const wrongCode = () =>
  new ApiError(
    400,
    "wrong_code",
    "That code isn't right. Check your authenticator app (and its clock) and try again.",
  );

/** Checks an authenticator code (each works once) or an unused recovery code (then used). */
export async function checkCode(
  c: Context<AppEnv>,
  userId: string,
  input: string,
): Promise<"totp" | "recovery" | null> {
  const db = c.env.DB;
  const digits = input.replace(/\s/g, "");
  if (/^\d{6}$/.test(digits)) {
    const row = await db
      .prepare("SELECT secret, last_step FROM totp WHERE user_id = ? AND enabled_at IS NOT NULL")
      .bind(userId)
      .first<{ secret: string; last_step: number }>();
    if (!row) return null;
    const secret = await openSecret(c.env, userId, row.secret);
    const step = await matchTotp(secret, digits, now(), row.last_step);
    if (step === null) return null;
    // Conditional, so the same code raced twice works once.
    const r = await db
      .prepare("UPDATE totp SET last_step = ? WHERE user_id = ? AND last_step < ?")
      .bind(step, userId, step)
      .run();
    return r.meta.changes === 1 ? "totp" : null;
  }
  const code = normalizeRecoveryCode(input);
  if (!code) return null;
  const r = await db
    .prepare(
      "UPDATE recovery_codes SET used_at = ? WHERE user_id = ? AND code_hash = ? AND used_at IS NULL",
    )
    .bind(now(), userId, await hashRecoveryCode(c.env, userId, code))
    .run();
  return r.meta.changes === 1 ? "recovery" : null;
}

/** A fresh set of recovery codes (the old ones stop working): the statements and codes. */
export async function recoveryStatements(c: Context<AppEnv>, userId: string) {
  const db = c.env.DB;
  const codes = newRecoveryCodes();
  const statements = [
    db.prepare("DELETE FROM recovery_codes WHERE user_id = ?").bind(userId),
    ...(await Promise.all(
      codes.map(async (code) =>
        db
          .prepare("INSERT INTO recovery_codes (user_id, code_hash) VALUES (?, ?)")
          .bind(userId, await hashRecoveryCode(c.env, userId, code)),
      ),
    )),
  ];
  return { codes, statements };
}

/**
 * A fresh check that it's the account's owner, from the request body: `code` (authenticator
 * or recovery) or `passkey: { flow_id, response }` (an assertion over `auth/reauth/options`).
 * Throws 403 `second_factor_required` when neither is given, or why it failed.
 */
export async function proveItsYou(
  c: Context<AppEnv>,
  userId: string,
  body: Record<string, unknown>,
): Promise<void> {
  await rateLimit(c.env, LIMITS.mfaUser, userId);
  if (typeof body.code === "string" && body.code.length <= 40) {
    if (!(await checkCode(c, userId, body.code))) throw wrongCode();
    return;
  }
  const pk = body.passkey as { flow_id?: unknown; response?: unknown } | undefined;
  if (pk && typeof pk === "object" && typeof pk.flow_id === "string") {
    const row = await c.env.DB.prepare(
      "DELETE FROM challenges WHERE id = ? AND purpose = 'reauth' AND user_id = ? RETURNING challenge, expires_at",
    )
      .bind(pk.flow_id, userId)
      .first<{ challenge: string; expires_at: number }>();
    if (!row || row.expires_at <= now())
      throw new ApiError(400, "webauthn_failed", "That took too long. Try again.");
    await verifyAssertion(c, pk.response, row.challenge, userId);
    return;
  }
  throw new ApiError(
    403,
    "second_factor_required",
    "Confirm it's you first: your passkey, a code from your authenticator app, or a recovery code.",
  );
}

/** With 2FA on, `proveItsYou` first; nothing to check without it. */
export async function proveIfTwoFactor(
  c: Context<AppEnv>,
  userId: string,
  body: Record<string, unknown>,
): Promise<void> {
  const f = await secondFactors(c, userId);
  if (f.passkey || f.totp) await proveItsYou(c, userId, body);
}

/** Drops the recovery codes once no second factor is left (2FA off). Conditional, so it
 *  is right however removals race. */
export function dropRecoveryIfNoFactors(c: Context<AppEnv>, userId: string): D1PreparedStatement {
  return c.env.DB.prepare(
    `DELETE FROM recovery_codes WHERE user_id = ?1
       AND NOT EXISTS (SELECT 1 FROM passkeys WHERE user_id = ?1)
       AND NOT EXISTS (SELECT 1 FROM totp WHERE user_id = ?1 AND enabled_at IS NOT NULL)`,
  ).bind(userId);
}

/** Tells the account's email about a change to its ways in (best effort: the change is done
 *  either way, and the address never reaches the log). */
export async function securityNotice(
  c: Context<AppEnv>,
  userId: string,
  what: string,
): Promise<void> {
  const user = await c.env.DB.prepare("SELECT email FROM users WHERE id = ?")
    .bind(userId)
    .first<{ email: string }>();
  if (!user) return;
  try {
    await sendEmail(
      c.env,
      shortEmail({
        to: user.email,
        subject: "Security change on your Raptr Cloud account",
        type: "security_notice",
        key: newId("ntc"),
        intro: `${what} on your Raptr Cloud account.`,
        outro:
          "If this was you, there's nothing to do. If it wasn't, sign in, check Settings → Raptr Cloud → Security and your devices, or reply to this email.",
      }),
    );
  } catch (e) {
    console.error(`security notice: ${e instanceof ApiError ? e.code : "failed"}`);
  }
}
