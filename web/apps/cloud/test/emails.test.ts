// Every email Cloud sends, rendered: golden files in test/emails/ (open the .html ones in a
// browser to review), and the rules each must keep: a preheader, one button with the link
// spelled out, the expiry, a "didn't ask" line, the footer, no images or tracking, escaped
// text, and a plain-text version that says the same. Also invites sent by email.
import { describe, expect, it } from "vitest";
import {
  accountDeletedEmail,
  type Email,
  emailChangedNotice,
  emailChangeEmail,
  inviteEmail,
  securityNoticeEmail,
  signInEmail,
} from "../src/email.ts";
import { Api, signUp } from "./helpers/api.ts";
import { lastEmail, lastLink, sent } from "./helpers/mailbox.ts";

const TO = "ada@example.com";
const LINK = "https://cloud.raptr.dev/signin/email#token=AbC_dEf-123";

const all: Record<string, Email> = {
  sign_in: signInEmail({ to: TO, key: "k", url: LINK }),
  email_change: emailChangeEmail({
    to: "ada.new@example.com",
    key: "k",
    url: "https://cloud.raptr.dev/signin/email#confirm=AbC_dEf-123",
  }),
  email_changed_notice: emailChangedNotice({ to: TO, key: "k", newEmail: "ada.new@example.com" }),
  security_notice: securityNoticeEmail({ to: TO, key: "k", what: 'A passkey ("Phone") was added' }),
  invite: inviteEmail({
    to: "bob@example.com",
    key: "k",
    url: "https://cloud.raptr.dev/invite/AbC_dEf-123",
    inviter: "Olive",
    org: "SMP staff",
    role: "operator",
    expires: "This invite works once and expires in 7 days.",
  }),
  account_deleted: accountDeletedEmail({ to: TO, key: "k" }),
};

describe("emails", () => {
  for (const [type, mail] of Object.entries(all)) {
    it(`renders ${type}`, async () => {
      expect(mail.type).toBe(type);
      await expect(mail.html).toMatchFileSnapshot(`./emails/${type}.html`);
      await expect(mail.text).toMatchFileSnapshot(`./emails/${type}.txt`);

      // The layout: one 560px column of tables, light and dark, a hidden preheader.
      expect(mail.html).toMatch(/^<!doctype html>/);
      expect(mail.html).toContain("max-width:560px");
      expect(mail.html).toContain('<meta name="color-scheme" content="light dark">');
      expect(mail.html).toContain("prefers-color-scheme:dark");
      expect(mail.html).toMatch(/<div style="display:none;[^"]*">[^<]+/);
      // Nothing loaded from elsewhere, nothing tracked, nothing to unsubscribe from.
      expect(mail.html).not.toMatch(/<img|<script|<link |url\(|unsubscribe/i);
      const hrefs = [...mail.html.matchAll(/href="([^"]+)"/g)].map((m) => m[1]);
      for (const href of hrefs)
        expect(href).toMatch(
          /^(https:\/\/raptr\.dev|https:\/\/cloud\.raptr\.dev\/|mailto:support@raptr\.dev$)/,
        );
      // The footer, in both versions.
      for (const part of [mail.html, mail.text]) {
        expect(part).toContain("support@raptr.dev");
        expect(part).toContain("Raptr Cloud");
        expect(part).toMatch(/You got this email because/);
      }
      // A link: one button, the same link spelled out, and when it stops working.
      const link = /(https:\/\/cloud\.raptr\.dev\/\S+)/.exec(mail.text)?.[1];
      if (link) {
        expect(mail.html.match(/class="btn-a"/g)).toHaveLength(1);
        expect(hrefs.filter((h) => h === link)).toHaveLength(2);
        expect(mail.text).toMatch(/expires in (15 minutes|7 days)/);
      } else expect(mail.html).not.toContain('class="btn-a"');
    });
  }

  it("escapes everything a person can type", () => {
    const mail = inviteEmail({
      to: "bob@example.com",
      key: "k",
      url: "https://cloud.raptr.dev/invite/x",
      inviter: '<img src=x onerror="alert(1)">',
      org: "A&B <script>",
      role: "viewer",
      expires: "Soon.",
    });
    expect(mail.html).not.toContain("<img");
    expect(mail.html).not.toContain("<script>");
    expect(mail.html).toContain("A&amp;B &lt;script&gt;");
    expect(mail.subject).toContain("<img"); // the subject is plain text
  });
});

describe("invites by email", () => {
  it("emails the link when asked, and refuses a bad address", async () => {
    const olive = await signUp("Olive", { passkey: false });
    const org = (await olive.api.post("/v1/orgs", { name: "SMP staff" })).body.id;
    const before = sent.length;
    const plain = await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer" });
    expect(plain.body.emailed).toBe(false);
    expect(sent.length).toBe(before);

    const to = "invitee1@example.com";
    const r = await olive.api.post(`/v1/orgs/${org}/invites`, {
      role: "operator",
      email: ` ${to} `,
    });
    expect(r.status).toBe(200);
    expect(r.body.emailed).toBe(true);
    const mail = lastEmail(to);
    expect(mail.type).toBe("invite");
    expect(mail.subject).toBe("Olive invited you to SMP staff on Raptr Cloud");
    expect(lastLink(to).url.href).toBe(r.body.url);
    expect(r.body.url).toMatch(/^https:\/\/cloud\.raptr\.dev\/invite\//);

    for (const email of ["not an email", "a@b", 7, "<x>@example.com"]) {
      const bad = await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer", email });
      expect(bad.status, String(email)).toBe(400);
    }
    // Only people who can invite.
    const eve = await signUp("Eve", { passkey: false });
    expect(
      (await eve.api.post(`/v1/orgs/${org}/invites`, { role: "viewer", email: to })).status,
    ).toBe(404);
    expect(
      (await new Api().post(`/v1/orgs/${org}/invites`, { role: "viewer", email: to })).status,
    ).toBe(401);
  });

  it("caps emails to one address, wherever they come from", async () => {
    const olive = await signUp("Olive", { passkey: false });
    const org = (await olive.api.post("/v1/orgs", { name: "Crew" })).body.id;
    const to = "capped@example.com";
    const statuses: number[] = [];
    for (let i = 0; i < 6; i++)
      statuses.push(
        (await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer", email: to })).status,
      );
    expect(statuses).toEqual([200, 200, 200, 200, 200, 429]);
  });
});
