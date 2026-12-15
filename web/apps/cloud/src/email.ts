// Sending email: sign-in links, confirming a new address, and telling the old one it
// changed. Accounts are email-based, so Cloud needs a sender: Resend's HTTP API in
// production, behind one small function so another can replace it. In tests and local
// development (EMAIL_DEV_LOG=1, or a loopback CLOUD_URL as under `wrangler dev`) emails
// are written to the log instead of sent.
import type { Env } from "./env.ts";
import { ApiError } from "./util.ts";

export interface Email {
  to: string;
  subject: string;
  text: string;
  html: string;
}

/** The line that starts a logged email (tests and scripts read the link from it). */
export const DEV_EMAIL_TAG = "[raptr email]";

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

export async function sendEmail(env: Env, email: Email): Promise<void> {
  if (devLog(env)) {
    console.warn(
      DEV_EMAIL_TAG,
      JSON.stringify({ to: email.to, subject: email.subject, text: email.text }),
    );
    return;
  }
  if (!resend(env))
    throw new ApiError(
      503,
      "email_not_configured",
      "This Raptr Cloud can't send email yet (RESEND_API_KEY and EMAIL_FROM aren't set), so it can't sign anyone in by email.",
    );
  let ok = false;
  try {
    const res = await fetch("https://api.resend.com/emails", {
      method: "POST",
      headers: {
        Authorization: `Bearer ${env.RESEND_API_KEY}`,
        "Content-Type": "application/json",
      },
      // Only these fields: no tracking. (Open and click tracking are Resend domain settings
      // and stay off: click tracking would rewrite the sign-in links.)
      body: JSON.stringify({ from: env.EMAIL_FROM, ...email }),
    });
    ok = res.ok;
    if (!ok) console.error(`resend: ${res.status} ${(await res.text()).slice(0, 200)}`);
  } catch (e) {
    console.error(e);
  }
  if (!ok)
    throw new ApiError(502, "email_failed", "Couldn't send the email. Try again in a minute.");
}

export function escapeHtml(s: string): string {
  return s.replace(
    /[&<>"']/g,
    (ch) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[ch] as string,
  );
}

/** A short email: a line, maybe one link, and a closing note. */
export function shortEmail(opts: {
  to: string;
  subject: string;
  intro: string;
  link?: { action: string; url: string };
  outro: string;
}): Email {
  const { to, subject, intro, link, outro } = opts;
  return {
    to,
    subject,
    text: `${intro}\n\n${link ? `${link.action}: ${link.url}\n\n` : ""}${outro}\n`,
    html: `<p>${escapeHtml(intro)}</p>${
      link ? `<p><a href="${escapeHtml(link.url)}">${escapeHtml(link.action)}</a></p>` : ""
    }<p style="color:#666">${escapeHtml(outro)}</p>`,
  };
}
