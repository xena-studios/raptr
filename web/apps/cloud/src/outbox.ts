// Every email goes out through here: a daily budget for the whole Cloud, kept below the
// sender's own quota (Resend's free plan sends 100 a day), so spam can't use it all up. Part
// of it is kept for security notices (a change to how someone signs in, their email
// changing, their account going): those still go out when sign-in links and invites are
// held back. An exhausted budget is logged as `email budget exhausted` and a refused send
// from Resend as `resend: <status>` (src/email.ts), so an alert can key on either.

import type { Context } from "hono";
import { type Email, type EmailType, sendEmail } from "./email.ts";
import type { AppEnv, Env } from "./env.ts";
import { ApiError, now } from "./util.ts";

/** The budget when EMAIL_DAILY_LIMIT isn't set: below Resend's free 100 a day. */
export const DEFAULT_DAILY_EMAILS = 90;

/** What a security notice may use that nothing else can: a fifth of the budget. */
export const SECURITY_SHARE = 0.2;

/** Emails about the account's own safety: they get the reserved share. */
const SECURITY: ReadonlySet<EmailType> = new Set([
  "security_notice",
  "email_changed_notice",
  "account_deleted",
]);

const BUCKET = "email-global";
const DAY = 86400;

/** The whole Cloud's emails a day (EMAIL_DAILY_LIMIT, a whole number, else 90). */
export function dailyEmailLimit(env: Env): number {
  const n = Number(env.EMAIL_DAILY_LIMIT);
  return Number.isInteger(n) && n > 0 ? n : DEFAULT_DAILY_EMAILS;
}

/** How many of the day's emails `type` may take: all of them for security notices, the
 *  rest the budget less the reserved share. */
export function emailCap(env: Env, type: EmailType): number {
  const limit = dailyEmailLimit(env);
  if (SECURITY.has(type)) return limit;
  return Math.max(1, limit - Math.max(1, Math.ceil(limit * SECURITY_SHARE)));
}

/** Takes one email from today's budget; false (and a loud log) when there's none left for
 *  `type`. One statement, so sends racing each other can't overshoot. */
export async function spendEmail(env: Env, type: EmailType): Promise<boolean> {
  const day = Math.floor(now() / DAY) * DAY;
  const cap = emailCap(env, type);
  const row = await env.DB.prepare(
    `INSERT INTO rate_limits (key, window, count) VALUES (?1, ?2, 1)
     ON CONFLICT (key, window) DO UPDATE SET count = count + 1 WHERE count < ?3
     RETURNING count`,
  )
    .bind(`${BUCKET}:all`, day, cap)
    .first<{ count: number }>();
  if (row) return true;
  console.error(`email budget exhausted (${type}): ${cap} of ${dailyEmailLimit(env)} used today`);
  return false;
}

const unavailable = () =>
  new ApiError(
    503,
    "email_unavailable",
    "We can't send email right now. Try again soon, or use another sign-in method.",
  );

/** Sends an email within today's budget; 503 `email_unavailable` when it's used up (or the
 *  sender fails). */
export async function send(env: Env, email: Email): Promise<void> {
  if (!(await spendEmail(env, email.type))) throw unavailable();
  await sendEmail(env, email);
}

/** Runs `work` after the response, without holding it up (the Worker stays alive for it).
 *  Failures are logged, never thrown. */
export function later(c: Context<AppEnv>, what: string, work: Promise<unknown>): void {
  const logged = work.catch((e) =>
    console.error(`${what}: ${e instanceof ApiError ? e.code : "failed"}`),
  );
  try {
    c.executionCtx.waitUntil(logged);
  } catch {
    // No execution context (some tests): it still runs, just unawaited.
  }
}
