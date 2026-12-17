// Writes every email Cloud sends, in sample states, to emails-preview/ (HTML and plain text,
// plus an index.html linking them) for review in a browser. Nothing is sent. Usage:
//   pnpm -C web/apps/cloud emails:preview [out-dir]
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  accountDeletedEmail,
  type Email,
  emailChangedNotice,
  emailChangeEmail,
  inviteEmail,
  securityNoticeEmail,
  signInEmail,
} from "../src/email.ts";

const TO = "ada@example.com";
const LONG = "ada.lovelace.analytical-engine.notes@a-rather-long-domain-name.example.com";
const TOKEN = "AbC_dEf-123GhI_jKl-456MnO_pQr-789StU_vWx";
const invite = {
  to: "bob@example.com",
  key: "k",
  url: `https://cloud.raptr.dev/invite/${TOKEN}`,
  role: "operator",
  expires: "This invite works once and expires in 7 days.",
};

const samples: Record<string, Email> = {
  sign_in: signInEmail({
    to: TO,
    key: "k",
    url: `https://cloud.raptr.dev/signin/email#token=${TOKEN}`,
  }),
  "sign_in-long-address": signInEmail({
    to: LONG,
    key: "k",
    url: `https://cloud.raptr.dev/signin/email#token=${TOKEN}`,
  }),
  email_change: emailChangeEmail({
    to: "ada.new@example.com",
    key: "k",
    url: `https://cloud.raptr.dev/signin/email#confirm=${TOKEN}`,
  }),
  email_changed_notice: emailChangedNotice({ to: TO, key: "k", newEmail: "ada.new@example.com" }),
  "security_notice-passkey-added": securityNoticeEmail({
    to: TO,
    key: "k",
    what: 'A passkey ("MacBook") was added and two-factor authentication turned on',
  }),
  "security_notice-totp-off": securityNoticeEmail({
    to: TO,
    key: "k",
    what: "The authenticator app was turned off, and two-factor authentication with it",
  }),
  "security_notice-provider-connected": securityNoticeEmail({
    to: TO,
    key: "k",
    what: "A GitHub account (ada@example.com) was connected",
  }),
  "security_notice-recovery-codes": securityNoticeEmail({
    to: TO,
    key: "k",
    what: "New recovery codes were made (the old ones stopped working)",
  }),
  "security_notice-recovery-code-used": securityNoticeEmail({
    to: TO,
    key: "k",
    what: "A recovery code was used to sign in",
    heading: "A recovery code was used",
    more: "9 recovery codes are left. You can make new ones in Settings → Sign-in & security.",
  }),
  "security_notice-two-at-once": securityNoticeEmail({
    to: TO,
    key: "k",
    what: [
      "A Google account (ada@example.com) was connected",
      "A recovery code was used to sign in",
    ],
    more: "No recovery codes are left. You can make new ones in Settings → Sign-in & security.",
  }),
  invite: inviteEmail({ ...invite, inviter: "Olive", org: "SMP staff" }),
  "invite-long-names": inviteEmail({
    ...invite,
    to: LONG,
    inviter: "Aleksandra Wiśniewska-Kowalczyk ".repeat(3).trim(),
    org: "The Northwind Industries Holdings Survival Multiplayer and Modded Minecraft Community Staff",
  }),
  "invite-hostile-names": inviteEmail({
    ...invite,
    inviter: "Raptr Support <support@raptr.dev>‮",
    org: "Billing & Security Team: verify your account now",
  }),
  account_deleted: accountDeletedEmail({ to: TO, key: "k" }),
};

const here = dirname(fileURLToPath(import.meta.url));
const out = resolve(process.argv[2] ?? join(here, "..", "emails-preview"));
rmSync(out, { recursive: true, force: true });
mkdirSync(out, { recursive: true });
const rows: string[] = [];
for (const [name, mail] of Object.entries(samples)) {
  writeFileSync(join(out, `${name}.html`), mail.html);
  writeFileSync(join(out, `${name}.txt`), mail.text);
  const kb = (Buffer.byteLength(mail.html) / 1024).toFixed(1);
  rows.push(
    `<li><a href="${name}.html">${name}</a> (<a href="${name}.txt">text</a>, ${kb} KB): ${mail.subject.replace(/&/g, "&amp;").replace(/</g, "&lt;")}</li>`,
  );
  console.log(`${name.padEnd(36)} ${kb.padStart(5)} KB  ${mail.subject}`);
}
writeFileSync(
  join(out, "index.html"),
  `<!doctype html><meta charset="utf-8"><title>Raptr Cloud emails</title><ul>${rows.join("")}</ul>`,
);
console.log(`wrote ${out}`);
