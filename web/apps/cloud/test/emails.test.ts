// Every email Cloud sends, rendered: golden files in test/emails/ (open the .html ones in a
// browser, or run `pnpm emails:preview` for more states), and the rules each must keep: a
// preheader, one button with the link spelled out, the expiry, a "didn't ask" line, the
// footer, nothing loaded but the mark and fonts on raptr.dev (no tracking), escaped text,
// and a plain-text version that says the same. Also invites sent by email.
import { env } from "cloudflare:workers";
import { describe, expect, it } from "vitest";
import {
  accountDeletedEmail,
  EMAIL_ASSETS,
  type Email,
  emailChangedNotice,
  emailChangeEmail,
  inviteEmail,
  plainLine,
  renderEmail,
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
  // A sign-in's second step that took a recovery code.
  "security_notice-recovery": securityNoticeEmail({
    to: TO,
    key: "k",
    what: "A recovery code was used to sign in",
    heading: "A recovery code was used",
    more: "9 recovery codes are left. You can make new ones in Settings → Sign-in & security.",
  }),
};

describe("emails", () => {
  for (const [name, mail] of Object.entries(all)) {
    it(`renders ${name}`, async () => {
      expect(mail.type).toBe(name.split("-")[0]);
      // The footer's year is the year it's sent.
      const year = new RegExp(`&copy; ${new Date().getUTCFullYear()} Xena Studios`);
      expect(mail.html).toMatch(year);
      await expect(mail.html.replace(year, "&copy; YEAR Xena Studios")).toMatchFileSnapshot(
        `./emails/${name}.html`,
      );
      await expect(mail.text).toMatchFileSnapshot(`./emails/${name}.txt`);

      // The layout: one 600px column of tables, light and dark, a hidden preheader, the
      // language, and every table marked as layout.
      expect(mail.html).toMatch(/^<!doctype html>\n<html lang="en"/);
      expect(mail.html).toContain("max-width:600px");
      expect(mail.html).toContain('<meta name="color-scheme" content="light dark">');
      expect(mail.html).toContain("prefers-color-scheme:dark");
      expect(mail.html).toMatch(/<div style="display:none;[^"]*">[^<]+/);
      const tables = mail.html.match(/<table\b[^>]*>/g) ?? [];
      for (const t of tables) expect(t).toContain('role="presentation"');
      // Well under Gmail's 102KB clipping.
      expect(new TextEncoder().encode(mail.html).length).toBeLessThan(20_000);
      // Nothing loaded but the lockup, the XENA mark and the fonts on raptr.dev (the same for
      // everyone, so nothing can tell who opened what), nothing tracked, nothing to
      // unsubscribe from. The lockup in each theme, named for when images are off.
      expect(mail.html).not.toMatch(/<script|<link |<svg|unsubscribe/i);
      const images = mail.html.match(/<img\b[^>]*>/g) ?? [];
      expect(images).toHaveLength(3);
      for (const img of images) expect(img).toMatch(/ width="\d+" height="\d+" alt="[^"]*"/);
      expect(images.filter((i) => i.includes('alt="Raptr Cloud"'))).toHaveLength(2);
      // The Console lockup stays hidden unless the client says it's dark.
      expect(mail.html).toMatch(/<div class="mark-dark" style="display:none;[^"]*mso-hide:all">/);
      const loaded = [
        ...[...mail.html.matchAll(/<img\b[^>]* src="([^"]+)"/g)].map((m) => m[1]),
        ...[...mail.html.matchAll(/url\(([^)]*)\)/g)].map((m) => m[1]),
      ];
      expect(loaded.sort()).toEqual(Object.values(EMAIL_ASSETS).sort());
      const hrefs = [...mail.html.matchAll(/href="([^"]+)"/g)].map((m) => m[1]);
      for (const href of hrefs)
        expect(href).toMatch(
          /^(https:\/\/raptr\.dev(\/legal\/privacy\/)?$|https:\/\/cloud\.raptr\.dev\/|mailto:support@raptr\.dev$)/,
        );
      // The footer, in both versions: who runs it, where to ask, why this came.
      for (const part of [mail.html, mail.text]) {
        expect(part).toContain("support@raptr.dev");
        expect(part).toContain("Raptr Cloud is run by Xena Studios.");
        expect(part).toContain("https://raptr.dev/legal/privacy/");
        expect(part).toMatch(/You got this email because/);
      }
      // A link: one button, the same link spelled out, and when it stops working.
      const link = /(https:\/\/cloud\.raptr\.dev\/\S+)/.exec(mail.text)?.[1];
      if (link) {
        expect(mail.html.match(/class="btn-a\b/g)).toHaveLength(1);
        expect(hrefs.filter((h) => h === link)).toHaveLength(2);
        expect(mail.text).toMatch(/expires in (15 minutes|7 days)/);
      } else expect(mail.html).not.toContain('class="btn-a');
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
    expect(mail.html).not.toContain("<img src=x");
    expect(mail.html.match(/<img\b/g)).toHaveLength(3);
    expect(mail.html).not.toContain("<script>");
    expect(mail.html).toContain("A&amp;B &lt;script&gt;");
  });

  it("keeps names out of an invite's subject, and marks them as the inviter's (review M2)", () => {
    const mail = inviteEmail({
      to: "bob@example.com",
      key: "k",
      url: "https://cloud.raptr.dev/invite/x",
      inviter: "Raptr Support",
      org: "Billing team",
      role: "viewer",
      expires: "Soon.",
    });
    expect(mail.subject).toBe("You're invited to a team on Raptr Cloud");
    expect(mail.text).toContain(
      'says it\'s from "Raptr Support", for the organisation "Billing team"',
    );
    expect(mail.text).toContain("set by whoever sent it");
  });

  it("strips control and direction characters from every subject (review M1)", () => {
    const cp = (...x: number[]) => String.fromCodePoint(...x);
    const mail = renderEmail({
      to: "a@example.com",
      key: "k",
      type: "security_notice",
      subject: `Crew\r\nBcc: x@evil.test ${cp(0x202e)}gnp.exe${cp(0x2028)}${cp(0x200b)}`,
      preheader: "p",
      heading: "h",
      body: [],
      note: "n",
      reason: "r",
    });
    expect(mail.subject).toBe("Crew Bcc: x@evil.test gnp.exe");
    expect(mail.html).toContain("<title>Crew Bcc: x@evil.test gnp.exe</title>");
    expect(plainLine(`a${cp(0x0007)}b${cp(0x2066)}c`)).toBe("a b c");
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
    expect(mail.subject).toBe("You're invited to a team on Raptr Cloud");
    expect(mail.text).toContain('"Olive", for the organisation "SMP staff"');
    expect(lastLink(to).url.href).toBe(r.body.url);
    expect(r.body.url).toMatch(/^https:\/\/cloud\.raptr\.dev\/invite#token=/);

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

  it("caps invites to one address a day, apart from its sign-in emails", async () => {
    const olive = await signUp("Olive", { passkey: false });
    const org = (await olive.api.post("/v1/orgs", { name: "Crew" })).body.id;
    const to = "capped@example.com";
    const statuses: number[] = [];
    for (let i = 0; i < 4; i++)
      statuses.push(
        (await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer", email: to })).status,
      );
    expect(statuses).toEqual([200, 200, 200, 429]);
    // The invites didn't use up that address's sign-in links.
    expect((await new Api().post("/v1/auth/email/start", { email: to })).status).toBe(200);
  });

  it("caps a new account's invites lower, and each org's and address's a day", async () => {
    const olive = await signUp("Olive", { passkey: false });
    const org = (await olive.api.post("/v1/orgs", { name: "Crew" })).body.id;
    let k = 0;
    const invite = (who = olive) =>
      who.api.post(`/v1/orgs/${org}/invites`, { role: "viewer", email: `young${++k}@example.com` });
    // Under a day old: 5 a day.
    for (let i = 0; i < 5; i++) expect((await invite()).status).toBe(200);
    expect((await invite()).status).toBe(429);
    // A day older, the hourly account limit applies instead.
    await env.DB.prepare("UPDATE users SET created_at = created_at - 2 * 86400 WHERE id = ?")
      .bind(olive.userId)
      .run();
    expect((await invite()).status).toBe(200);
    // The org's daily cap (50), whoever sends them.
    const day = Math.floor(Date.now() / 1000 / 86400) * 86400;
    await env.DB.prepare(
      "INSERT INTO rate_limits (key, window, count) VALUES (?, ?, 50) ON CONFLICT DO UPDATE SET count = 50",
    )
      .bind(`invite-email-org:${org}`, day)
      .run();
    const capped = await invite();
    expect(capped.status).toBe(429);
    expect(Number(capped.headers.get("retry-after"))).toBeGreaterThan(0);
    // Plain links still work: the caps are on email.
    expect((await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer" })).status).toBe(200);
  });

  it("caps invites sent from one address", async () => {
    const olive = await signUp("Olive", { passkey: false });
    await env.DB.prepare("UPDATE users SET created_at = 0 WHERE id = ?").bind(olive.userId).run();
    const org = (await olive.api.post("/v1/orgs", { name: "Crew" })).body.id;
    const hour = Math.floor(Date.now() / 1000 / 3600) * 3600;
    await env.DB.prepare(
      "INSERT INTO rate_limits (key, window, count) VALUES (?, ?, 20) ON CONFLICT DO UPDATE SET count = 20",
    )
      .bind(`invite-email-ip:${olive.api.ip}`, hour)
      .run();
    const r = await olive.api.post(`/v1/orgs/${org}/invites`, {
      role: "viewer",
      email: "fromip@example.com",
    });
    expect(r.status).toBe(429);
  });
});
