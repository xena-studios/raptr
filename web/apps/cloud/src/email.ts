// Sending email: sign-in links, confirming a new address and telling the old one it
// changed, security notices, invites and the goodbye after an account is deleted. Accounts
// are email-based, so Cloud needs a sender: Resend's HTTP API in production, behind one small
// function so another can replace it. In tests and local development (EMAIL_DEV_LOG=1, or a
// loopback CLOUD_URL as under `wrangler dev`) emails are written to the log instead of sent.
//
// Every email is transactional: a plain-text part and HTML, replies to EMAIL_REPLY_TO, a
// Resend tag for its type, and an Idempotency-Key from the challenge it's for, so a retried
// request can't send it twice. No unsubscribe link and no tracking.
//
// The HTML is one layout (`renderEmail`) in raptr.dev's and the app's look: tables and
// inline styles, so Gmail, Outlook and Apple Mail agree; at most 600px wide; a preheader;
// Daylight inline, the Console where the client honours prefers-color-scheme. It loads only
// the mark and two fonts from raptr.dev/email (web/apps/site/public/email). Each email below
// fills it in; test/emails.test.ts renders every one to test/emails/, and
// `pnpm emails:preview` writes more states to emails-preview/ for review.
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
      signal: AbortSignal.timeout(10_000),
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

/** Daylight and the Console (@raptr/tokens). Light is written inline, so an email reads
 *  right where a client drops the <style> block (Gmail, at times); the Console is the dark
 *  scheme where a client honours prefers-color-scheme (Apple Mail, iOS, Outlook for Mac). */
const LIGHT = {
  bg: "#F9F6F5",
  raised: "#F4EFEE",
  sunken: "#EFE9E8",
  rule: "#DED5D4",
  text: "#190F0E",
  muted: "#5F5554",
  accent: "#D01025",
  onAccent: "#FFFFFF",
};
const DARK = {
  bg: "#0F0808",
  raised: "#181110",
  sunken: "#0A0505",
  rule: "#342C2B",
  text: "#F5F0F0",
  muted: "#A39A99",
  accent: "#F05653",
  onAccent: "#FFFFFF",
  /** The button: the deeper brand red, so its white words pass AA in both themes. */
  button: "#D01025",
};
const FONT =
  "'Hanken Grotesk',-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif";
const MONO = "'JetBrains Mono',ui-monospace,'SF Mono',Menlo,Consolas,'Courier New',monospace";

/** What the emails load, all from raptr.dev (web/apps/site/public/email, drawn by the
 *  site's `pnpm og`): the "RAPTR | CLOUD" lockup as a 2x PNG in each theme (SVG doesn't
 *  show in Gmail or Outlook), the XENA mark, and the two fonts for clients that use web
 *  fonts. Never a per-email URL: nothing here can tell who opened what. */
const ASSETS = "https://raptr.dev/email";
export const EMAIL_ASSETS = {
  lockupLight: `${ASSETS}/raptr-cloud-light.png`,
  lockupDark: `${ASSETS}/raptr-cloud-dark.png`,
  xena: `${ASSETS}/xena-mark.png`,
  sans: `${ASSETS}/hanken-grotesk-latin.woff2`,
  mono: `${ASSETS}/jetbrains-mono-latin.woff2`,
};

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
  /** Why this address got this email (the footer): "You got this email because …". */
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

const SUPPORT = "support@raptr.dev";
const PRIVACY = "https://raptr.dev/legal/privacy/";

/** Renders an email as plain text and HTML, saying the same things. */
export function renderEmail(input: EmailContent): Email {
  const m = { ...input, subject: plainLine(input.subject) };
  const text = [
    m.heading,
    ...m.body,
    ...(m.action ? [`${m.action.label}:\n${m.action.url}`, m.action.expires] : []),
    m.note,
    [
      "--",
      m.reason,
      `Raptr Cloud is run by Xena Studios. Questions? Reply to this email or write to ${SUPPORT}.`,
      `https://raptr.dev · Privacy: ${PRIVACY}`,
    ].join("\n"),
  ].join("\n\n");

  const e = escapeHtml;
  const L = LIGHT;
  // Mono labels (the copyright row), as on raptr.dev: upper case, tracked out.
  const label = `font-family:${MONO};text-transform:uppercase;letter-spacing:0.08em`;
  const para = (s: string) =>
    `<p class="text" style="margin:0 0 16px;font-size:16px;line-height:26px;color:${L.text};overflow-wrap:anywhere;word-break:break-word">${e(s)}</p>`;
  const action = m.action
    ? `<table role="presentation" cellspacing="0" cellpadding="0" border="0" style="margin:8px 0 32px;border-collapse:separate">
<tr><td class="btn" bgcolor="${L.accent}" style="border-radius:8px;background:${L.accent};mso-padding-alt:14px 26px">
<a class="btn-a" href="${e(m.action.url)}" target="_blank" style="display:inline-block;padding:14px 26px;font-family:${FONT};font-size:16px;line-height:20px;font-weight:600;color:${L.onAccent};text-decoration:none;border-radius:8px">${e(m.action.label)}</a>
</td></tr></table>
<p class="muted" style="margin:0 0 8px;font-size:14px;line-height:20px;color:${L.muted}">Or open this link:</p>
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="border-collapse:separate">
<tr><td class="sunken mono" bgcolor="${L.sunken}" style="background:${L.sunken};border:1px solid ${L.rule};border-radius:8px;padding:12px 14px;font-family:${MONO};font-size:13px;line-height:20px;word-break:break-all;overflow-wrap:anywhere"><a class="link" href="${e(m.action.url)}" target="_blank" style="color:${L.accent};text-decoration:underline">${e(m.action.url)}</a></td></tr>
</table>
<p class="muted" style="margin:12px 0 0;font-size:14px;line-height:22px;color:${L.muted}">${e(m.action.expires)}</p>`
    : "";
  // The lockup: the Daylight one shows; the Console one only where the client says it's
  // dark (prefers-color-scheme, or Outlook.com's data-ogsc). Where a client forces its own
  // dark mode without saying so, the Daylight one's halo keeps it readable. Alt text in the
  // email's own type, for when images are off.
  const lockup = (src: string) =>
    `<img src="${src}" width="245" height="36" alt="Raptr Cloud" style="display:block;width:245px;max-width:100%;height:auto;border:0;outline:none;font-family:${FONT};font-size:18px;line-height:36px;font-weight:700;color:${L.text}">`;
  const year = new Date().getUTCFullYear();
  // Preheader filler keeps clients from pulling body text into the preview.
  const filler = "&#8199;&#65279;&#847; ".repeat(40);
  const html = `<!doctype html>
<html lang="en" xmlns="http://www.w3.org/1999/xhtml" xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="x-apple-disable-message-reformatting">
<meta name="format-detection" content="telephone=no,date=no,address=no,email=no,url=no">
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<title>${e(m.subject)}</title>
<!--[if mso]><noscript><xml><o:OfficeDocumentSettings><o:PixelsPerInch>96</o:PixelsPerInch></o:OfficeDocumentSettings></xml></noscript>
<style>body,table,td,p,a,h1,span{font-family:Arial,Helvetica,sans-serif!important}.mono,.mono a{font-family:Consolas,'Courier New',monospace!important}</style><![endif]-->
<style>
@media screen{
@font-face{font-family:'Hanken Grotesk';font-style:normal;font-weight:100 900;font-display:swap;src:url(${EMAIL_ASSETS.sans}) format('woff2')}
@font-face{font-family:'JetBrains Mono';font-style:normal;font-weight:100 900;font-display:swap;src:url(${EMAIL_ASSETS.mono}) format('woff2')}
}
body{margin:0;padding:0;-webkit-text-size-adjust:100%;-ms-text-size-adjust:100%}
table{border-collapse:collapse}
a[x-apple-data-detectors]{color:inherit!important;text-decoration:none!important}
@media (prefers-color-scheme:dark){
.bg{background:${DARK.bg}!important}
.card{background:${DARK.sunken}!important;border-color:${DARK.rule}!important;border-top-color:${DARK.accent}!important}
.sunken{background:${DARK.sunken}!important;border-color:${DARK.rule}!important}
.rule{border-color:${DARK.rule}!important}
.text{color:${DARK.text}!important}
.muted{color:${DARK.muted}!important}
.link{color:${DARK.accent}!important}
.btn{background:${DARK.button}!important}
.btn-a{color:${DARK.onAccent}!important}
.mark-light{display:none!important}
.mark-dark{display:block!important;max-height:none!important;overflow:visible!important}
}
[data-ogsc] .mark-light{display:none!important}
[data-ogsc] .mark-dark{display:block!important;max-height:none!important;overflow:visible!important}
@media (max-width:600px){
.outer{padding:24px 8px!important}
.pad{padding:28px 20px 24px!important}
}
</style>
</head>
<body class="bg" style="margin:0;padding:0;background:${L.bg};word-spacing:normal">
<div style="display:none;max-height:0;max-width:0;overflow:hidden;opacity:0;mso-hide:all">${e(m.preheader)}${filler}</div>
<table role="presentation" class="bg" width="100%" cellspacing="0" cellpadding="0" border="0" bgcolor="${L.bg}" style="background:${L.bg}">
<tr><td class="outer" align="center" style="padding:40px 12px">
<!--[if mso]><table role="presentation" width="600" cellspacing="0" cellpadding="0" border="0"><tr><td><![endif]-->
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="max-width:600px;border-collapse:separate;font-family:${FONT}">
<tr><td style="padding:0 2px 22px"><a href="https://raptr.dev" target="_blank" style="text-decoration:none"><div class="mark-light">${lockup(EMAIL_ASSETS.lockupLight)}</div><div class="mark-dark" style="display:none;max-height:0;overflow:hidden;mso-hide:all">${lockup(EMAIL_ASSETS.lockupDark)}</div></a></td></tr>
<tr><td class="card pad" bgcolor="${L.raised}" style="background:${L.raised};border:1px solid ${L.rule};border-top:3px solid ${L.accent};border-radius:14px;padding:40px 40px 34px">
<h1 class="text" style="margin:0 0 18px;font-family:${FONT};font-size:28px;line-height:34px;font-weight:700;letter-spacing:-0.03em;color:${L.text}">${e(m.heading)}</h1>
${m.body.map(para).join("\n")}
${action}
<table role="presentation" width="100%" cellspacing="0" cellpadding="0" border="0" style="margin-top:${m.action ? 28 : 12}px">
<tr><td class="muted rule" style="border-top:1px solid ${L.rule};padding:20px 0 0;font-family:${FONT};font-size:14px;line-height:22px;color:${L.muted}">${e(m.note)}</td></tr>
</table>
</td></tr>
<tr><td class="muted" style="padding:24px 4px 0;font-family:${FONT};font-size:13px;line-height:20px;color:${L.muted}">
<p style="margin:0 0 8px">${e(m.reason)}</p>
<p style="margin:0 0 16px">Raptr Cloud is run by Xena Studios. Questions? Reply to this email or write to <a class="muted" href="mailto:${SUPPORT}" style="color:${L.muted};text-decoration:underline">${SUPPORT}</a>.</p>
<p style="margin:0;font-size:13px;line-height:18px"><a class="muted" href="https://raptr.dev" target="_blank" style="color:${L.muted};text-decoration:underline">raptr.dev</a> &middot; <a class="muted" href="${PRIVACY}" target="_blank" style="color:${L.muted};text-decoration:underline">Privacy</a></p>
</td></tr>
<tr><td style="padding:24px 4px 0">
<table role="presentation" cellspacing="0" cellpadding="0" border="0"><tr>
<td style="padding:0 16px 0 0;vertical-align:middle"><img src="${EMAIL_ASSETS.xena}" width="73" height="12" alt="" style="display:block;width:73px;height:12px;border:0;outline:none"></td>
<td class="muted mono" style="vertical-align:middle;${label};font-size:12px;line-height:12px;color:${L.muted}">&copy; ${year} Xena Studios</td>
</tr></table>
</td></tr>
</table>
<!--[if mso]></td></tr></table><![endif]-->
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
const BECAUSE_WAS_ACCOUNT =
  "You got this email because this was the address of a Raptr Cloud account.";

export function signInEmail(a: { to: string; key: string; url: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "sign_in",
    subject: "Sign in to Raptr Cloud",
    preheader: "Your sign-in link. It works once, for 15 minutes.",
    heading: "Sign in to Raptr Cloud",
    body: [`Use this link to sign in as ${a.to}. New here? Signing in makes your account.`],
    action: { label: "Sign in", url: a.url, expires: LINK_EXPIRES },
    note: "Didn't ask for this? Ignore this email. Nobody can sign in without the link.",
    reason: "You got this email because someone asked to sign in to Raptr Cloud with this address.",
  });
}

export function emailChangeEmail(a: { to: string; key: string; url: string }): Email {
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "email_change",
    subject: "Confirm your new email for Raptr Cloud",
    preheader: "Confirm this address for your Raptr Cloud account. The link works for 15 minutes.",
    heading: "Confirm your new email",
    body: [
      `Confirm ${a.to} as the email for your Raptr Cloud account. Open the link in a browser where you're signed in.`,
    ],
    action: { label: "Confirm email", url: a.url, expires: LINK_EXPIRES },
    note: "Your email changes only when you confirm. Didn't ask for this? Ignore this email.",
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
      `Your Raptr Cloud account's email is now ${a.newEmail}. Sign-in links and security notices go there from now on, not here.`,
    ],
    note: "If you didn't make this change, sign in with a passkey or a connected account, change it back and check your devices. Or reply to this email and we'll help.",
    reason: BECAUSE_WAS_ACCOUNT,
  });
}

/** Tells the account about changes to its ways in. Each of `what` is a sentence without
 *  its full stop: "A passkey ("Laptop") was added". `more` follows them. */
export function securityNoticeEmail(a: {
  to: string;
  key: string;
  what: string | string[];
  heading?: string;
  more?: string;
}): Email {
  const what = (Array.isArray(a.what) ? a.what : [a.what]).map(plainLine);
  return renderEmail({
    to: a.to,
    key: a.key,
    type: "security_notice",
    subject: "Security notice for your Raptr Cloud account",
    preheader: `${what[0]}.`,
    heading: a.heading ?? "A change to how you sign in",
    body: [...what.map((w) => `${w}.`), ...(a.more ? [a.more] : [])],
    note: "If this was you, there's nothing to do. If it wasn't, sign in and check Settings → Sign-in & security and Settings → Devices, or reply to this email.",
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
    note: "Not expecting this, or don't know who sent it? Ignore this email. Nothing happens unless you accept.",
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
      "Your Raptr Cloud account is gone, with its sign-in methods, devices and profile picture, and the machines in your personal organisation. You've left your other organisations.",
      "Raptr keeps working on your computers without an account. You can make a new account with this email any time.",
    ],
    note: "If you didn't do this, reply to this email right away.",
    reason: BECAUSE_WAS_ACCOUNT,
  });
}
