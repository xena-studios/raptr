// Sending email: sign-in links, confirming a new address and telling the old one it
// changed, security notices, invites and the goodbye after an account is deleted. Accounts
// are email-based, so Cloud needs a sender: Resend's HTTP API in production, behind one small
// function so another can replace it. In tests and local development (EMAIL_DEV_LOG=1, or a
// loopback CLOUD_URL as under `wrangler dev`) emails are written to the log instead of sent.
//
// Every email is transactional: a plain-text part and HTML, replies to EMAIL_REPLY_TO, a
// Resend tag for its type, and an Idempotency-Key from the challenge it's for, so a retried
// request can't send it twice. No unsubscribe link, no images and no tracking.
//
// The HTML is one layout (`renderEmail`): tables and inline styles, so Gmail, Outlook and
// Apple Mail agree; at most 560px wide; a preheader; light by default, with a dark scheme
// where the client supports one. Each email below fills it in; test/emails.test.ts renders
// every one to test/emails/ for review.
import type { Env } from "./env.ts";
import { ApiError, hashSecret } from "./util.ts";

export type EmailType =
  | "sign_in"
  | "email_change"
  | "email_changed_notice"
  | "security_notice"
  | "invite"
  | "account_deleted";

export interface Email {
  to: string;
  subject: string;
  text: string;
  html: string;
  type: EmailType;
  /** The challenge this email is for (its id); the Idempotency-Key is made from it. */
  key: string;
}

/** The line that starts a logged email (tests and scripts read the link from it). */
export const DEV_EMAIL_TAG = "[raptr email]";

const RESEND_URL = "https://api.resend.com/emails";

function resend(env: Env): boolean {
  return Boolean(env.RESEND_API_KEY && env.EMAIL_FROM);
}

/** Logged, not sent: asked for, or a local Cloud without a sender. */
function devLog(env: Env): boolean {
  if (env.EMAIL_DEV_LOG === "1") return true;
  return !resend(env) && /^http:\/\/(localhost|127\.0\.0\.1)(:|\/|$)/.test(env.CLOUD_URL);
}

/** Whether this Cloud can send email (or log it, in development). */
export function emailConfigured(env: Env): boolean {
  return resend(env) || devLog(env);
}

const unavailable = () =>
  new ApiError(
    503,
    "email_unavailable",
    "We can't send email right now. Try again soon, or use another sign-in method.",
  );

/** The Idempotency-Key for an email: its type and a hash of its challenge. */
export async function idempotencyKey(email: Pick<Email, "type" | "key">): Promise<string> {
  return `${email.type}/${await hashSecret(`email:${email.type}:${email.key}`)}`;
}

export async function sendEmail(env: Env, email: Email): Promise<void> {
  const { to, subject, text, html, type } = email;
  if (devLog(env)) {
    console.warn(DEV_EMAIL_TAG, JSON.stringify({ to, subject, text, type }));
    return;
  }
  if (!resend(env))
    throw new ApiError(
      503,
      "email_not_configured",
      "This Raptr Cloud can't send email yet (RESEND_API_KEY and EMAIL_FROM aren't set), so it can't sign anyone in by email.",
    );
  let res: Response;
  try {
    res = await fetch(RESEND_URL, {
      method: "POST",
      headers: {
        Authorization: `Bearer ${env.RESEND_API_KEY}`,
        "Content-Type": "application/json",
        "Idempotency-Key": await idempotencyKey(email),
      },
      // Only these fields: no tracking. (Open and click tracking are Resend domain settings
      // and stay off: click tracking would rewrite the sign-in links.)
      body: JSON.stringify({
        from: env.EMAIL_FROM,
        to: [to],
        subject,
        text,
        html,
        ...(env.EMAIL_REPLY_TO ? { reply_to: env.EMAIL_REPLY_TO } : {}),
        tags: [{ name: "type", value: type }],
      }),
    });
  } catch (e) {
    console.error(`resend: unreachable (${type}): ${e instanceof Error ? e.name : "error"}`);
    throw unavailable();
  }
  if (res.ok) return;
  // Resend's error name only (daily_quota_exceeded, rate_limit_exceeded, …): its message can
  // quote the recipient, and addresses stay out of the logs.
  let name = "unknown";
  try {
    const body = (await res.json()) as { name?: unknown };
    if (typeof body.name === "string") name = body.name.slice(0, 60);
  } catch {}
  console.error(`resend: ${res.status} ${name} (${type})`);
  throw unavailable();
}

export function escapeHtml(s: string): string {
  return s.replace(
    /[&<>"']/g,
    (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[ch] as string,
  );
}

// --- The layout --------------------------------------------------------------------------------

/** Daylight and the Console (@raptr/tokens): the red deepens on light to stay readable. */
const LIGHT = {
  bg: "#F9F6F5",
  card: "#FFFFFF",
  rule: "#DED5D4",
  text: "#190F0E",
  muted: "#5F5554",
  accent: "#D01025",
  onAccent: "#FFFFFF",
};
const DARK = {
  bg: "#0F0808",
  card: "#181110",
  rule: "#342C2B",
  text: "#F5F0F0",
  muted: "#A39A99",
  accent: "#F05653",
  onAccent: "#1B0A09",
};
const FONT =
  "'Hanken Grotesk',-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
const MONO = "'JetBrains Mono',ui-monospace,'SF Mono',Menlo,Consolas,monospace";

export interface EmailContent {
  to: string;
  subject: string;
  type: EmailType;
  key: string;
  /** The inbox preview line. */
  preheader: string;
  heading: string;
  /** Paragraphs before the button. */
  body: string[];
  /** One button, with the link spelled out under it, and when it stops working. */
  action?: { label: string; url: string; expires: string };
  /** After the button: "didn't ask for this", what to do if it wasn't them. */
  note: string;
  /** Why this address got this email (the footer). */
  reason: string;
}

/** One line of plain text, for a subject or a name quoted in an email: no control,
 *  format (bidirectional, invisible) or line-separator characters, spaces collapsed. A
 *  backstop: names are checked when they're set. */
export function plainLine(s: string): string {
  return s
    .replace(/[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
}

/** Renders an email as plain text and HTML, saying the same things. */
export function renderEmail(input: EmailContent): Email {
  const m = { ...input, subject: plainLine(input.subject) };
  const footer = "Raptr Cloud · https://raptr.dev · support@raptr.dev";
  const text = [
    m.heading,
    ...m.body,
    ...(m.action ? [`${m.action.label}:\n${m.action.url}`, m.action.expires] : []),
    m.note,
    `--\n${footer}\n${m.reason}`,
  ].join("\n\n");

  const e = escapeHtml;
  const p = (s: string, cls: string, style: string) =>
    `<p class="${cls}" style="margin:0 0 16px;${style}">${e(s)}</p>`;
  const bodyStyle = `font-size:16px;line-height:24px;color:${LIGHT.text}`;
  const mutedStyle = `font-size:14px;line-height:21px;color:${LIGHT.muted}`;
  const action = m.action
    ? `<table role="presentation" cellspacing="0" cellpadding="0" border="0" style="margin:8px 0 24px">
<tr><td class="btn" bgcolor="${LIGHT.accent}" style="border-radius:6px;background:${LIGHT.accent}">
<a class="btn-a" href="${e(m.action.url)}" target="_blank" style="display:inline-block;padding:12px 22px;font-family:${FONT};font-size:16px;line-height:20px;font-weight:600;color:${LIGHT.onAccent};text-decoration:none;border-radius:6px">${e(m.action.label)}</a>
</td></tr></table>
${p("Or copy this link into your browser:", "muted", mutedStyle)}
<p style="margin:-8px 0 16px;font-family:${MONO};font-size:13px;line-height:19px;word-break:break-all"><a class="link" href="${e(m.action.url)}" target="_blank" style="color:${LIGHT.accent};text-decoration:underline">${e(m.action.url)}</a></p>
${p(m.action.expires, "muted", mutedStyle)}`
    : "";
  // Preheader filler keeps clients from pulling body text into the preview.
  const filler = "&#8199;&#65279;&#847; ".repeat(40);
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="x-apple-disable-message-reformatting">
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<title>${e(m.subject)}</title>
<style>
body{margin:0;padding:0;-webkit-text-size-adjust:100%;-ms-text-size-adjust:100%}
table{border-collapse:collapse}
@media (prefers-color-scheme:dark){
.bg{background:${DARK.bg}!important}
.card{background:${DARK.card}!important;border-color:${DARK.rule}!important}
.text{color:${DARK.text}!important}
.muted{color:${DARK.muted}!important}
.link{color:${DARK.accent}!important}
.btn{background:${DARK.accent}!important}
.btn-a{color:${DARK.onAccent}!important}
}
@media (max-width:600px){.pad{padding:24px 20px!important}}
</style>
</head>
<body class="bg" style="margin:0;padding:0;background:${LIGHT.bg}">
<div style="display:none;max-height:0;max-width:0;overflow:hidden;opacity:0;mso-hide:all">${e(m.preheader)}${filler}</div>
<table role="presentation" class="bg" width="100%" cellspacing="0" cellpadding="0" border="0" bgcolor="${LIGHT.bg}" style="background:${LIGHT.bg}">
<tr><td align="center" style="padding:32px 12px">
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="max-width:560px;font-family:${FONT}">
<tr><td style="padding:0 4px 16px;font-family:${FONT};font-size:18px;line-height:24px;font-weight:700;letter-spacing:-0.01em"><a class="text" href="https://raptr.dev" target="_blank" style="color:${LIGHT.text};text-decoration:none">Raptr<span class="link" style="color:${LIGHT.accent}">.</span></a> <span class="muted" style="font-weight:500;color:${LIGHT.muted}">Cloud</span></td></tr>
<tr><td class="card pad" bgcolor="${LIGHT.card}" style="background:${LIGHT.card};border:1px solid ${LIGHT.rule};border-radius:10px;padding:32px">
<h1 class="text" style="margin:0 0 16px;font-family:${FONT};font-size:22px;line-height:30px;font-weight:700;color:${LIGHT.text}">${e(m.heading)}</h1>
${m.body.map((s) => p(s, "text", bodyStyle)).join("\n")}
${action}
<p class="muted" style="margin:0;${mutedStyle}">${e(m.note)}</p>
</td></tr>
<tr><td class="muted" style="padding:20px 4px 0;font-family:${FONT};font-size:12px;line-height:18px;color:${LIGHT.muted}">
<a class="muted" href="https://raptr.dev" target="_blank" style="color:${LIGHT.muted};text-decoration:underline">Raptr Cloud</a> · <a class="muted" href="mailto:support@raptr.dev" style="color:${LIGHT.muted};text-decoration:underline">support@raptr.dev</a><br>
${e(m.reason)}
</td></tr>
</table>
</td></tr>
</table>
</body>
</html>
`;
  return { to: m.to, subject: m.subject, text, html, type: m.type, key: m.key };
}

// --- The emails ------------------------------------------------------------------------------

const LINK_EXPIRES = "This link works once and expires in 15 minutes.";
const BECAUSE_ACCOUNT = "You got this email because it's the address of a Raptr Cloud account.";

export function signInEmail(a: { to: string; key: string; url: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "sign_in",
    subject: "Sign in to Raptr Cloud",
    preheader: "Your sign-in link. It works once, for 15 minutes.",
    heading: "Sign in to Raptr Cloud",
    body: [`Use this link to sign in as ${a.to}. If you don't have an account yet, it makes one.`],
    action: { label: "Sign in to Raptr Cloud", url: a.url, expires: LINK_EXPIRES },
    note: "If you didn't ask for this, ignore this email. Nobody can sign in without the link.",
    reason: "You got this email because someone asked to sign in to Raptr Cloud with this address.",
  });
}

export function emailChangeEmail(a: { to: string; key: string; url: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "email_change",
    subject: "Confirm your new email for Raptr Cloud",
    preheader: "Confirm this address for your Raptr Cloud account.",
    heading: "Confirm your new email",
    body: [
      `Confirm ${a.to} as the new email for your Raptr Cloud account. Open the link in a browser where you're signed in.`,
    ],
    action: { label: "Confirm new email", url: a.url, expires: LINK_EXPIRES },
    note: "Your email changes only when you confirm. If you didn't ask for this, ignore this email.",
    reason:
      "You got this email because someone asked to make this the email of a Raptr Cloud account.",
  });
}

export function emailChangedNotice(a: { to: string; key: string; newEmail: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "email_changed_notice",
    subject: "Your Raptr Cloud email was changed",
    preheader: `Sign-in links go to ${a.newEmail} from now on.`,
    heading: "Your email was changed",
    body: [
      `The email for your Raptr Cloud account was changed to ${a.newEmail}. Sign-in links go there from now on.`,
    ],
    note: "If that wasn't you, sign in with a passkey or a connected account, change it back and check your devices, or reply to this email.",
    reason: "You got this email because it was the address of a Raptr Cloud account.",
  });
}

/** `what` is a sentence without its full stop: "A passkey ("Laptop") was added". */
export function securityNoticeEmail(a: { to: string; key: string; what: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "security_notice",
    subject: "Security change on your Raptr Cloud account",
    preheader: `${a.what}.`,
    heading: "A change to how you sign in",
    body: [`${a.what} on your Raptr Cloud account.`],
    note: "If this was you, there's nothing to do. If it wasn't, sign in, check Settings → Account → Sign-in and security and your devices, or reply to this email.",
    reason: `${BECAUSE_ACCOUNT} We email it about every change to how you sign in.`,
  });
}

export function inviteEmail(a: {
  to: string;
  key: string;
  url: string;
  inviter: string;
  org: string;
  role: string;
  expires: string;
}): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "invite",
    // No names here: whoever invites chooses them, and a subject is what inboxes trust.
    subject: "You're invited to a team on Raptr Cloud",
    preheader: "Open the invite to see the team and join it.",
    heading: "You're invited to a team on Raptr Cloud",
    body: [
      `Someone invited you to join a team on Raptr Cloud as ${a.role}. The invite says it's from "${plainLine(a.inviter)}", for the organisation "${plainLine(a.org)}". Those names are set by whoever sent it: Raptr doesn't check them.`,
      "Open the invite to see it, then sign in or make an account with this email to join.",
    ],
    action: { label: "Open the invite", url: a.url, expires: a.expires },
    note: "If you weren't expecting this or don't know who sent it, ignore this email. Nothing happens unless you accept.",
    reason: "You got this email because someone invited this address to a team on Raptr Cloud.",
  });
}

export function accountDeletedEmail(a: { to: string; key: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "account_deleted",
    subject: "Your Raptr Cloud account was deleted",
    preheader: "Your account, its devices and its personal machines are gone.",
    heading: "Your account was deleted",
    body: [
      "Your Raptr Cloud account was deleted, with its sign-in methods, devices, profile picture and the machines in your personal organisation. You've left your other organisations.",
      "The Raptr app keeps working on your computers without an account. You can make a new account with this email any time.",
    ],
    note: "If you didn't do this, reply to this email right away.",
    reason: "You got this email because it was the address of a Raptr Cloud account.",
  });
}
