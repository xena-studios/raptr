// Email links: how accounts are made and signed in to (an account is its email), and
// changing the account's email. Links carry their token in the fragment
// (`/signin/email#token=…`, `#confirm=…`), so it stays out of server logs and Referer
// headers; Cloud keeps only its hash, single use, for 15 minutes. Opening a link never uses
// it: the page asks `/email/link` what it's for, and only its button posts the token (mail
// scanners open links, and some run scripts).

import { Hono } from "hono";
import {
  appOrigin,
  deviceFields,
  finishSignIn,
  newAccount,
  normalizeEmail,
  saveFlow,
  takeFlow,
  userByEmail,
} from "../accounts.ts";
import { requireAuth } from "../auth.ts";
import { emailChangedNotice, emailChangeEmail, emailConfigured, signInEmail } from "../email.ts";
import type { AppEnv, Env } from "../env.ts";
import { proveItsYou, secondFactors } from "../factors.ts";
import { later, send } from "../outbox.ts";
import { cleanName, displayName, newAccountName } from "../profile.ts";
import {
  ApiError,
  audit,
  clientIp,
  hashSecret,
  ipBucket,
  LIMITS,
  mailboxKey,
  netBucket,
  newId,
  newSecret,
  now,
  rateLimit,
  readBody,
  reqStr,
  str,
} from "../util.ts";

const LINK_TTL = 900;

interface EmailFlow {
  email: string;
  name: string | null;
  origin: string;
}

function needEmail(env: Env): void {
  if (!emailConfigured(env))
    throw new ApiError(
      503,
      "email_not_configured",
      "This Raptr Cloud can't send email yet, so it can't sign anyone in by email.",
    );
}

function emailOf(body: Record<string, unknown>): string {
  const email = normalizeEmail(reqStr(body, "email", 320));
  if (!email) throw new ApiError(400, "bad_request", "That doesn't look like an email address.");
  return email;
}

const badLink = () =>
  new ApiError(
    400,
    "invalid_token",
    "That link has expired or was already used. Ask for a new one.",
  );

/** Counts one email to `email`'s mailbox (`a+tag@x.y` counts as `a@x.y`), wherever it's
 *  asked from (a hash: no address in the table). */
async function limitTarget(env: Env, email: string): Promise<void> {
  await rateLimit(env, LIMITS.emailTarget, await hashSecret(`email:${mailboxKey(email)}`));
}

export const emailRoutes = new Hono<AppEnv>();

/** Always `{ ok: true }`: whether an account has that email is never said. */
emailRoutes.post("/email/start", async (c) => {
  needEmail(c.env);
  const ip = clientIp(c);
  await rateLimit(c.env, LIMITS.emailStart, ipBucket(ip));
  await rateLimit(c.env, LIMITS.emailStartNet, netBucket(ip));
  const body = await readBody(c);
  const email = emailOf(body);
  await limitTarget(c.env, email);
  const origin = appOrigin(c, body);
  const token = newSecret();
  const id = await hashSecret(token);
  // No device here: the browser that opens the link says what it is, in `verify`.
  const data: EmailFlow = {
    email,
    name: cleanName(str(body, "name", { max: 200, optional: true })),
    origin,
  };
  await saveFlow(c, { id, purpose: "email", data, ttl: LINK_TTL });
  await send(
    c.env,
    signInEmail({ to: email, key: id, url: `${origin}/signin/email#token=${token}` }),
  );
  return c.json({ ok: true });
});

/** What a link is for, without using it: `{ kind: "sign_in" | "email_change", email,
 *  new_account }`. `new_account` (sign-in links) says the link makes an account, so the page
 *  can ask for a name first: only whoever holds the link learns it. */
emailRoutes.post("/email/link", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const row = await c.env.DB.prepare(
    "SELECT purpose, data, expires_at FROM challenges WHERE id = ? AND purpose IN ('email', 'email-change')",
  )
    .bind(await hashSecret(reqStr(body, "token", 100)))
    .first<{ purpose: string; data: string | null; expires_at: number }>();
  if (!row || row.expires_at <= now()) throw badLink();
  const f = JSON.parse(row.data ?? "{}") as Partial<EmailFlow>;
  const email = f.email ?? "";
  if (row.purpose !== "email") return c.json({ kind: "email_change", email, new_account: false });
  return c.json({
    kind: "sign_in",
    email,
    new_account: (await userByEmail(c, email)) === null,
    name: newAccountName(f.name, email),
  });
});

emailRoutes.post("/email/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  // A new account's name, asked for on the page that opened the link (optional; else the
  // one sent with `start`, else the email's local part). Checked before the link is used
  // up, and ignored for an account that exists.
  const asked =
    body.name === undefined || body.name === null || body.name === ""
      ? null
      : displayName(body.name);
  // The browser that opened the link is the one signing in: its own device fields, or a
  // plain "Web browser" with no key, never what was sent with `start`.
  const device = deviceFields(body);
  const flow = await takeFlow(c, await hashSecret(reqStr(body, "token", 100)), "email");
  if (!flow) throw badLink();
  const f = JSON.parse(flow.data ?? "{}") as EmailFlow;
  const existing = await userByEmail(c, f.email);
  if (existing) return c.json(await finishSignIn(c, { userId: existing, method: "email", device }));
  const userId = newId("usr");
  const orgId = newId("org");
  const name = asked ?? newAccountName(f.name, f.email);
  try {
    await c.env.DB.batch(newAccount(c, { userId, orgId, name, email: f.email }));
  } catch (e) {
    // The address joined an account since the link was sent: that's whose it is now.
    const owner = await userByEmail(c, f.email);
    if (!owner) throw e;
    return c.json(await finishSignIn(c, { userId: owner, method: "email", device }));
  }
  return c.json(await finishSignIn(c, { userId, method: "email", device, orgId }));
});

/** Changes the account's email: a link to the new address confirms it. With 2FA on, a
 *  fresh check first (`code`, or `passkey: { flow_id, response }`). */
emailRoutes.post("/email/change", requireAuth, async (c) => {
  needEmail(c.env);
  const p = c.get("principal");
  await rateLimit(c.env, LIMITS.emailStart, p.userId);
  const body = await readBody(c);
  const email = emailOf(body);
  const f = await secondFactors(c, p.userId);
  if (f.passkey || f.totp) await proveItsYou(c, p.userId, body);
  await limitTarget(c.env, email);
  const origin = appOrigin(c, body);
  const token = newSecret();
  const id = await hashSecret(token);
  await saveFlow(c, {
    id,
    purpose: "email-change",
    userId: p.userId,
    data: { email },
    ttl: LINK_TTL,
  });
  await send(
    c.env,
    emailChangeEmail({ to: email, key: id, url: `${origin}/signin/email#confirm=${token}` }),
  );
  return c.json({ ok: true });
});

/** The new address's link, opened where the same account is signed in: the email changes,
 *  and the old address hears about it. */
emailRoutes.post("/email/confirm", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const id = await hashSecret(reqStr(body, "token", 100));
  const flow = await takeFlow(c, id, "email-change", p.userId);
  if (!flow) throw badLink();
  const { email } = JSON.parse(flow.data ?? "{}") as { email: string };
  const old = await c.env.DB.prepare("SELECT email FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ email: string }>();
  try {
    await c.env.DB.prepare("UPDATE users SET email = ? WHERE id = ?").bind(email, p.userId).run();
  } catch {
    throw new ApiError(409, "email_in_use", "That email is already another account's.");
  }
  await audit(c, { action: "email_changed", userId: p.userId, deviceId: p.deviceId });
  if (old && old.email !== email) {
    // Best effort, after the answer: the change is done either way.
    later(
      c,
      "email changed notice",
      send(c.env, emailChangedNotice({ to: old.email, key: id, newEmail: email })),
    );
  }
  return c.json({ email });
});
