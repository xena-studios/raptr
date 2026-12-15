// Sending email: sign-in links, confirming a new address, and telling the old one it
// changed. Accounts are email-based, so Cloud needs a sender: Resend's HTTP API in
// production, behind one small function so another can replace it. In tests and local
// development (EMAIL_DEV_LOG=1, or a loopback CLOUD_URL as under `wrangler dev`) emails
// are written to the log instead of sent.
//
// Every email is transactional: a plain-text part and HTML, replies to EMAIL_REPLY_TO, a
// Resend tag for its type, and an Idempotency-Key from the challenge it's for, so a retried
// request can't send it twice. No unsubscribe link and no tracking.
import type { Env } from "./env.ts";
import { ApiError, hashSecret } from "./util.ts";

export type EmailType = "sign_in" | "email_change" | "email_changed_notice" | "security_notice";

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

/** A short transactional email: what it is, maybe one link and when it expires, and a
 *  closing note. Plain text and HTML say the same. */
export function shortEmail(opts: {
  to: string;
  subject: string;
  type: EmailType;
  key: string;
  intro: string;
  link?: { action: string; url: string; expires: string };
  outro: string;
}): Email {
  const { to, subject, type, key, intro, link, outro } = opts;
  const footer = "Raptr Cloud · Questions? Reply to this email.";
  const text = [
    intro,
    ...(link ? [`${link.action}:\n${link.url}`, link.expires] : []),
    outro,
    `--\n${footer}`,
  ].join("\n\n");
  const p = (s: string, style = "") => `<p style="margin:0 0 16px;${style}">${escapeHtml(s)}</p>`;
  const button = link
    ? `<p style="margin:0 0 16px"><a href="${escapeHtml(link.url)}" style="display:inline-block;background:#111;color:#fff;padding:10px 16px;border-radius:6px;text-decoration:none;font-weight:600">${escapeHtml(link.action)}</a></p>` +
      p(`Or open this link: ${link.url}`, "font-size:13px;color:#666;word-break:break-all") +
      p(link.expires)
    : "";
  const html = `<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>${escapeHtml(subject)}</title></head><body style="margin:0;padding:24px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;font-size:15px;line-height:1.5;color:#111;background:#fff"><div style="max-width:480px">${p(intro)}${button}${p(outro, "color:#666")}${p(footer, "font-size:12px;color:#999;margin:24px 0 0")}</div></body></html>`;
  return { to, subject, text, html, type, key };
}
