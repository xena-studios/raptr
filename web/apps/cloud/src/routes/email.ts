// Email links: how accounts are made and signed in to (an account is its email), and
// changing the account's email. Links carry their token in the fragment
// (`/signin/email#token=…`, `#confirm=…`), so it stays out of server logs and Referer
// headers; Cloud keeps only its hash, single use, for 15 minutes.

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
import { emailConfigured, sendEmail, shortEmail } from "../email.ts";
import type { AppEnv, Env } from "../env.ts";
import { proveItsYou, secondFactors } from "../factors.ts";
import {
  ApiError,
  audit,
  clientIp,
  hashSecret,
  ipBucket,
  LIMITS,
  newId,
  newSecret,
  rateLimit,
  readBody,
  reqStr,
  str,
} from "../util.ts";
import { checkDeviceKey } from "./devices.ts";

const LINK_TTL = 900;

interface EmailFlow {
  email: string;
  name: string | null;
  origin: string;
  device: ReturnType<typeof deviceFields>;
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

/** Counts one email to `email`, wherever it's asked from (a hash: no address in the table). */
async function limitTarget(env: Env, email: string): Promise<void> {
  await rateLimit(env, LIMITS.emailTarget, await hashSecret(`email:${email}`));
}

export const emailRoutes = new Hono<AppEnv>();

/** Always `{ ok: true }`: whether an account has that email is never said. */
emailRoutes.post("/email/start", async (c) => {
  needEmail(c.env);
  await rateLimit(c.env, LIMITS.emailStart, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const email = emailOf(body);
  await limitTarget(c.env, email);
  const device = deviceFields(body);
  if (device.publicKey) await checkDeviceKey(device.publicKey);
  const origin = appOrigin(c, body);
  const token = newSecret();
  const data: EmailFlow = {
    email,
    name: str(body, "name", { max: 100, optional: true })?.trim() || null,
    origin,
    device,
  };
  await saveFlow(c, { id: await hashSecret(token), purpose: "email", data, ttl: LINK_TTL });
  await sendEmail(
    c.env,
    shortEmail({
      to: email,
      subject: "Sign in to Raptr Cloud",
      intro: "Here's your link to sign in to Raptr Cloud. It works once, for 15 minutes.",
      link: { action: "Sign in to Raptr Cloud", url: `${origin}/signin/email#token=${token}` },
      outro:
        "If you don't have an account yet, this link makes one. If you didn't ask for it, ignore this email.",
    }),
  );
  return c.json({ ok: true });
});

emailRoutes.post("/email/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const flow = await takeFlow(c, await hashSecret(reqStr(body, "token", 100)), "email");
  if (!flow) throw badLink();
  const f = JSON.parse(flow.data ?? "{}") as EmailFlow;
  // The browser that opened the link is the one signing in.
  const sent = deviceFields(body);
  const device = body.device === undefined ? { ...f.device, id: sent.id } : sent;
  const existing = await userByEmail(c, f.email);
  if (existing) return c.json(await finishSignIn(c, { userId: existing, method: "email", device }));
  const userId = newId("usr");
  const orgId = newId("org");
  const name = (f.name ?? f.email.split("@")[0] ?? "").slice(0, 100) || "Raptr user";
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
  await saveFlow(c, {
    id: await hashSecret(token),
    purpose: "email-change",
    userId: p.userId,
    data: { email },
    ttl: LINK_TTL,
  });
  await sendEmail(
    c.env,
    shortEmail({
      to: email,
      subject: "Confirm your new email for Raptr Cloud",
      intro:
        "Confirm this address for your Raptr Cloud account. Open the link in a browser where you're signed in. It works once, for 15 minutes.",
      link: { action: "Confirm my email", url: `${origin}/signin/email#confirm=${token}` },
      outro: "Your email changes only once you do. If you didn't ask for this, ignore this email.",
    }),
  );
  return c.json({ ok: true });
});

/** The new address's link, opened where the same account is signed in: the email changes,
 *  and the old address hears about it. */
emailRoutes.post("/email/confirm", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const flow = await takeFlow(
    c,
    await hashSecret(reqStr(body, "token", 100)),
    "email-change",
    p.userId,
  );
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
    // Best effort: the change is done either way.
    await sendEmail(
      c.env,
      shortEmail({
        to: old.email,
        subject: "Your Raptr Cloud email was changed",
        intro: `The email of your Raptr Cloud account is now ${email}. Sign-in links go there from now on.`,
        outro:
          "If that wasn't you, sign in with a passkey or a connected account and change it back, then check your devices.",
      }),
    ).catch((e) => console.error(e));
  }
  return c.json({ email });
});
