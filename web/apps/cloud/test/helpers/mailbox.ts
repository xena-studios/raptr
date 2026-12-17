// The emails the Worker writes to the log in tests (EMAIL_DEV_LOG=1): kept here so tests
// can open the links in them.
import { vi } from "vitest";
import { DEV_EMAIL_TAG } from "../../src/email.ts";

export interface SentEmail {
  to: string;
  subject: string;
  text: string;
  type: string;
}

export const sent: SentEmail[] = [];

export function installMailbox(): void {
  const warn = console.warn.bind(console);
  vi.spyOn(console, "warn").mockImplementation((...args: unknown[]) => {
    if (args[0] === DEV_EMAIL_TAG) sent.push(JSON.parse(String(args[1])) as SentEmail);
    else warn(...args);
  });
}

/** The last email to `to`. */
export function lastEmail(to: string): SentEmail {
  const mail = [...sent].reverse().find((m) => m.to === to);
  if (!mail) throw new Error(`no email to ${to}`);
  return mail;
}

/** Emails that carry a link to open (notices, sent after the answer, never do). */
const WITH_LINK = new Set(["sign_in", "email_change", "invite"]);

/** The link in the last email with one sent to `to`, and its token. */
export function lastLink(to: string): { url: URL; token: string; kind: string } {
  const mail = [...sent].reverse().find((m) => m.to === to && WITH_LINK.has(m.type));
  if (!mail) throw new Error(`no email with a link to ${to}`);
  const m = /(https:\/\/\S+)/.exec(mail.text);
  if (!m) throw new Error("no link");
  const url = new URL(m[1] as string);
  const [kind, token] = url.hash.slice(1).split("=") as [string, string];
  return { url, token, kind };
}
