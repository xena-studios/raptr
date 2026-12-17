// Email-based accounts and the ways in: email links, GitHub, Google and Discord (state, the
// binding cookie, PKCE, the verified email they must give, joining the account with that
// email, connecting and conflicts), the second step with a passkey, an authenticator code
// or a recovery code, changing the email, and turning 2FA off. The providers are stand-ins
// (helpers/providers.ts); emails are logged, and read back (helpers/mailbox.ts).
import { env } from "cloudflare:workers";
import { b64url, generateP256, rawPublic, sha256 } from "@raptr/protocol/link";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { idempotencyKey, renderEmail, sendEmail } from "../src/email.ts";
import type { Env } from "../src/env.ts";
import { fromBase32, hotp, stepAt } from "../src/totp.ts";
import { Api, proof, signUp, type User } from "./helpers/api.ts";
import { lastEmail, lastLink, sent } from "./helpers/mailbox.ts";
import { Passkey } from "./helpers/passkey.ts";
import { exchanges, installProviders, oauth, setExchangeFailing } from "./helpers/providers.ts";

beforeAll(() => installProviders());

// The clock is held still (Date only) so authenticator codes are exact; each test moves it.
let clock = Date.UTC(2031, 0, 1) / 1000;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  clock += 3600;
  vi.setSystemTime(clock * 1000);
});
afterEach(() => vi.useRealTimers());

const tick = (seconds: number) => {
  clock += seconds;
  vi.setSystemTime(clock * 1000);
};

let n = 0;
const uniqueEmail = (tag = "p") => `${tag}${++n}@example.com`;
let subjects = 1000;
const subject = () => String(++subjects);
const errorOf = (res: { headers: Headers }) =>
  new URL(res.headers.get("location") as string).searchParams.get("error");

async function audits(userId: string) {
  const rows = await env.DB.prepare(
    "SELECT action, detail FROM audit WHERE user_id = ? ORDER BY id",
  )
    .bind(userId)
    .all<{ action: string; detail: string | null }>();
  return rows.results;
}

/** Signs in (or up) by email link in a fresh browser; the verify response and its Api. */
async function emailSignIn(email: string, body: Record<string, unknown> = {}) {
  const api = new Api();
  const start = await api.post("/v1/auth/email/start", { email, ...body });
  expect(start.body).toEqual({ ok: true });
  const { token } = lastLink(email.trim().toLowerCase());
  const res = await api.post("/v1/auth/email/verify", { token });
  return { api, res, token };
}

/** The code for the current step plus `offset` steps. */
const codeAt = async (secret: string, offset: number) =>
  hotp(fromBase32(secret), stepAt(clock) + offset);

/** Sets up the authenticator app on a signed-in account; its secret, and the recovery codes
 *  if it was the first second factor (else null). */
async function enableTotp(api: Api, check: object = {}) {
  const setup = await api.post("/v1/auth/totp/setup", check);
  expect(setup.status).toBe(200);
  const secret = setup.body.secret as string;
  const enabled = await api.post("/v1/auth/totp/enable", { code: await codeAt(secret, 0) });
  expect(enabled.status).toBe(200);
  return { secret, codes: enabled.body.recovery_codes as string[] | null, uri: setup.body.uri };
}

/** An email-link sign-in that stops at the second step: its browser and flow id. */
async function secondStep(email: string) {
  const b = new Api();
  await b.post("/v1/auth/email/start", { email });
  const r = await b.post("/v1/auth/email/verify", { token: lastLink(email).token });
  expect(Object.keys(r.body)).toEqual(["mfa"]);
  expect(b.cookie).toBeUndefined();
  return { b, id: r.body.mfa as string };
}

describe("sign-in methods and the sender", () => {
  it("lists what this Cloud offers, signed in or not", async () => {
    const res = await new Api().get("/v1/auth/methods");
    expect(res.body).toEqual({
      passkey: true,
      github: true,
      google: true,
      discord: true,
      email: true,
    });
  });

  it("sends through Resend, and says 503 email_not_configured without a sender", async () => {
    const prod = { ...env, EMAIL_DEV_LOG: undefined, CLOUD_URL: "https://api.example.com" };
    const mail = {
      to: "a@example.com",
      subject: "Hi",
      text: "t",
      html: "<p>t</p>",
      type: "sign_in" as const,
      key: "challenge-1",
    };
    await expect(sendEmail(prod as Env, mail)).rejects.toMatchObject({
      status: 503,
      code: "email_not_configured",
    });
    const calls: { url: string; headers: Headers; body: unknown }[] = [];
    const replies = [
      new Response('{"id":"e1"}'),
      new Response(
        '{"statusCode":429,"name":"daily_quota_exceeded","message":"quota for a@example.com"}',
        { status: 429 },
      ),
      new Response('{"name":"validation_error","message":"bad a@example.com"}', { status: 422 }),
    ];
    vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
      const req = new Request(input, init);
      calls.push({ url: req.url, headers: req.headers, body: await req.json() });
      return replies.shift() ?? new Response("{}", { status: 500 });
    });
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      const resend = {
        ...prod,
        RESEND_API_KEY: "re_k",
        EMAIL_FROM: "Raptr <notifications@raptr.dev>",
        EMAIL_REPLY_TO: "support@raptr.dev",
      };
      await sendEmail(resend as Env, mail);
      expect(calls[0]?.url).toBe("https://api.resend.com/emails");
      expect(calls[0]?.headers.get("authorization")).toBe("Bearer re_k");
      expect(calls[0]?.body).toEqual({
        from: "Raptr <notifications@raptr.dev>",
        to: ["a@example.com"],
        subject: "Hi",
        text: "t",
        html: "<p>t</p>",
        reply_to: "support@raptr.dev",
        tags: [{ name: "type", value: "sign_in" }],
      });
      // The same challenge always gets the same key; another gets another.
      const key = calls[0]?.headers.get("idempotency-key");
      expect(key).toBe(await idempotencyKey(mail));
      expect(key).toMatch(/^sign_in\/[\w-]{43}$/);
      expect(key).not.toContain("challenge-1");
      expect(await idempotencyKey({ ...mail, key: "challenge-2" })).not.toBe(key);
      // A quota (429) and any other failure: 503 email_unavailable, logged without the address.
      for (let i = 0; i < 2; i++)
        await expect(sendEmail(resend as Env, mail)).rejects.toMatchObject({
          status: 503,
          code: "email_unavailable",
        });
      const lines = logged.mock.calls.map((a) => a.join(" "));
      expect(lines).toEqual([
        "resend: 429 daily_quota_exceeded (sign_in)",
        "resend: 422 validation_error (sign_in)",
      ]);
      expect(lines.join("\n")).not.toContain("@");
    } finally {
      logged.mockRestore();
      installProviders();
    }
  });

  it("writes every email as plain text and HTML, with the link and when it expires", async () => {
    const email = uniqueEmail("copy");
    await new Api().post("/v1/auth/email/start", { email });
    const mail = renderEmail({
      to: email,
      subject: "S",
      type: "sign_in",
      key: "k",
      preheader: "P",
      heading: "H",
      body: ["Sign in as <you>."],
      action: { label: "Go", url: "https://cloud.example.com/x#token=a&b", expires: "Soon." },
      note: "Ignore it.",
      reason: "Because.",
    });
    expect(mail.text).toContain("Go:\nhttps://cloud.example.com/x#token=a&b\n\nSoon.");
    expect(mail.html).toContain('href="https://cloud.example.com/x#token=a&amp;b"');
    expect(mail.html).toContain("Sign in as &lt;you&gt;.");
    expect(mail.html).not.toMatch(/unsubscribe/i);
    const text = lastEmail(email).text;
    expect(text).toContain(`sign in as ${email}`);
    expect(text).toContain("expires in 15 minutes");
    expect(text).toContain("Didn't ask for this? Ignore this email.");
  });
});

describe("email links", () => {
  it("never says whether an account exists", async () => {
    const known = uniqueEmail("known");
    await emailSignIn(known);
    const unknown = uniqueEmail("unknown");
    const api = new Api();
    const a = await api.post("/v1/auth/email/start", { email: known });
    const b = await api.post("/v1/auth/email/start", { email: unknown });
    expect(a.status).toBe(200);
    expect(a.body).toEqual(b.body);
    expect(
      sent
        .filter((m) => m.to === known || m.to === unknown)
        .slice(-2)
        .map((m) => m.subject),
    ).toEqual(["Sign in to Raptr Cloud", "Sign in to Raptr Cloud"]);
    // The token rides in the fragment.
    const link = lastLink(unknown);
    expect(link.url.origin + link.url.pathname).toBe("https://cloud.raptr.dev/signin/email");
    expect(link.kind).toBe("token");
    expect(link.url.search).toBe("");
  });

  it("makes an account with that email, then signs in to it", async () => {
    const email = uniqueEmail("New.Person").toUpperCase();
    const { api, res } = await emailSignIn(` ${email} `);
    expect(res.status).toBe(200);
    expect(res.body).toEqual({ user_id: expect.any(String), device_id: expect.any(String) });
    const me = await api.get("/v1/me");
    expect(me.body.user.email).toBe(email.toLowerCase());
    // Named after the address, its dots as spaces (so it can't read as a domain).
    expect(me.body.user.name).toBe(email.toLowerCase().split("@")[0]?.replace(".", " "));
    expect(me.body).toMatchObject({ two_factor: false, totp: false, recovery_codes_left: 0 });
    expect(await audits(res.body.user_id)).toContainEqual({ action: "signed_up", detail: "email" });
    // A name given when asking.
    const named = await emailSignIn(uniqueEmail(), { name: "  Grace  " });
    expect((await named.api.get("/v1/me")).body.user.name).toBe("Grace");
    // The next link signs in to the same account, keeping the browser's device if it asks.
    const again = await emailSignIn(email.toLowerCase());
    expect(again.res.body.user_id).toBe(res.body.user_id);
    const keep = new Api();
    await keep.post("/v1/auth/email/start", { email: email.toLowerCase() });
    const kept = await keep.post("/v1/auth/email/verify", {
      token: lastLink(email.toLowerCase()).token,
      device_id: res.body.device_id,
    });
    expect(kept.body.device_id).toBe(res.body.device_id);
  });

  it("works once, for 15 minutes", async () => {
    const email = uniqueEmail();
    const { api, res, token } = await emailSignIn(email);
    expect(res.status).toBe(200);
    const again = await api.post("/v1/auth/email/verify", { token });
    expect(again.status).toBe(400);
    expect(again.body.error).toBe("invalid_token");
    await api.post("/v1/auth/email/start", { email });
    const late = lastLink(email).token;
    tick(901);
    expect((await api.post("/v1/auth/email/verify", { token: late })).body.error).toBe(
      "invalid_token",
    );
  });

  it("says what a link is for without using it (mail scanners open links)", async () => {
    const email = uniqueEmail("scanned");
    const api = new Api();
    await api.post("/v1/auth/email/start", { email });
    const { token } = lastLink(email);
    // A scanner (or the page itself) can look as often as it likes: nobody is signed in.
    for (let i = 0; i < 3; i++) {
      const seen = await new Api().post("/v1/auth/email/link", { token });
      expect(seen.body).toEqual({
        kind: "sign_in",
        email,
        new_account: true,
        name: email.split("@")[0],
      });
      expect(seen.headers.get("set-cookie")).toBeNull();
    }
    // The button press still has a token to use, once.
    expect((await api.post("/v1/auth/email/verify", { token })).status).toBe(200);
    expect((await new Api().post("/v1/auth/email/link", { token })).body.error).toBe(
      "invalid_token",
    );
    // A confirm link too, before and after its 15 minutes.
    const { api: signedIn } = await emailSignIn(uniqueEmail("changer"));
    const next = uniqueEmail("changed");
    await signedIn.post("/v1/auth/email/change", { email: next });
    const confirm = lastLink(next).token;
    expect((await new Api().post("/v1/auth/email/link", { token: confirm })).body).toEqual({
      kind: "email_change",
      email: next,
      new_account: false,
    });
    tick(901);
    expect((await new Api().post("/v1/auth/email/link", { token: confirm })).status).toBe(400);
  });

  it("refuses what isn't an email address", async () => {
    for (const email of ["nope", "a@b", "a b@c.de", `${"x".repeat(250)}@example.com`]) {
      const res = await new Api().post("/v1/auth/email/start", { email });
      expect(res.status).toBe(400);
    }
  });

  it("limits links per address and per email", async () => {
    const email = uniqueEmail("limited");
    let last = 0;
    for (let i = 0; i < 6; i++)
      last = (await new Api().post("/v1/auth/email/start", { email })).status;
    expect(last).toBe(429);
    const api = new Api();
    for (let i = 0; i < 10; i++)
      expect((await api.post("/v1/auth/email/start", { email: uniqueEmail() })).status).toBe(200);
    const over = await api.post("/v1/auth/email/start", { email: uniqueEmail() });
    expect(over.status).toBe(429);
    expect(over.body.error).toBe("rate_limited");
  });

  it("signs in to the account that took the address after the link was sent", async () => {
    const email = uniqueEmail("race");
    const api = new Api();
    await api.post("/v1/auth/email/start", { email });
    const token = lastLink(email).token;
    const other = new Api();
    await oauth(other, "github", { subject: subject(), email });
    const owner = (await other.get("/v1/me")).body.user.id;
    expect((await api.post("/v1/auth/email/verify", { token })).body.user_id).toBe(owner);
  });

  it("keeps one account per email in the database too", async () => {
    const email = uniqueEmail("unique");
    await emailSignIn(email);
    await expect(
      env.DB.prepare(
        "INSERT INTO users (id, name, email, created_at) VALUES ('usr_dup', 'x', ?, 1)",
      )
        .bind(email)
        .run(),
    ).rejects.toThrow();
  });
});

describe("changing the email", () => {
  it("changes only once the new address's link is opened there, and tells the old one", async () => {
    const { api } = await emailSignIn(uniqueEmail("plain"));
    const me = (await api.get("/v1/me")).body;
    const email = uniqueEmail("new");
    // No 2FA: no second factor asked.
    expect((await api.post("/v1/auth/email/change", { email })).body).toEqual({ ok: true });
    const link = lastLink(email);
    expect(link.kind).toBe("confirm");
    expect((await api.get("/v1/me")).body.user.email).toBe(me.user.email);
    // Someone else signed in can't use it (and doesn't use it up).
    const bob = await signUp("Bob");
    expect((await bob.api.post("/v1/auth/email/confirm", { token: link.token })).status).toBe(400);
    const ok = await api.post("/v1/auth/email/confirm", { token: link.token });
    expect(ok.body).toEqual({ email });
    expect((await api.get("/v1/me")).body.user.email).toBe(email);
    // Sent after the answer.
    await vi.waitFor(() =>
      expect(lastEmail(me.user.email).subject).toBe("Your Raptr Cloud email was changed"),
    );
    expect(lastEmail(me.user.email).text).toContain(email);
    // Links to the new address sign in to it.
    expect((await emailSignIn(email)).res.body.user_id).toBe(me.user.id);
  });

  it("asks for a second factor first when 2FA is on, and keeps emails unique", async () => {
    const ada = await signUp("Ada");
    const email = uniqueEmail("ada");
    const bare = await ada.api.post("/v1/auth/email/change", { email });
    expect(bare.status).toBe(403);
    expect(bare.body.error).toBe("second_factor_required");
    const wrong = await ada.api.post("/v1/auth/email/change", { email, code: "abcd-efgh-jkmn" });
    expect(wrong.body.error).toBe("wrong_code");
    const ok = await ada.api.post("/v1/auth/email/change", {
      email,
      code: ada.recoveryCodes[0],
    });
    expect(ok.status).toBe(200);
    // Another account's address can't be confirmed.
    const bob = await signUp("Bob", { passkey: false });
    await bob.api.post("/v1/auth/email/change", { email: ada.email });
    const dup = await bob.api.post("/v1/auth/email/confirm", { token: lastLink(ada.email).token });
    expect(dup.status).toBe(409);
    expect(dup.body.error).toBe("email_in_use");
  });
});

describe("OAuth", () => {
  it("starts with PKCE, a state and a binding cookie", async () => {
    const api = new Api();
    const start = await api.post("/v1/auth/oauth/github/start", { intent: "login" });
    expect(start.status).toBe(200);
    const url = new URL(start.body.url);
    expect(url.origin + url.pathname).toBe("https://github.com/login/oauth/authorize");
    const q = url.searchParams;
    expect(q.get("client_id")).toBe("gh-client");
    expect(q.get("redirect_uri")).toBe("https://cloud.raptr.dev/v1/auth/oauth/github/callback");
    expect(q.get("scope")).toBe("read:user user:email");
    expect(q.get("code_challenge_method")).toBe("S256");
    expect(q.get("state")).toMatch(/^[A-Za-z0-9_-]{43}$/);
    const cookie = start.headers.getSetCookie().find((s) => s.startsWith("__Host-raptr_oauth="));
    expect(cookie).toMatch(/HttpOnly/);
    expect(cookie).toMatch(/Secure/);
    expect(cookie).toMatch(/SameSite=Lax/);
    expect(cookie).toMatch(/Path=\//);
    expect(cookie).toMatch(/Max-Age=600/);
    const google = new URL((await api.post("/v1/auth/oauth/google/start")).body.url);
    expect(google.searchParams.get("scope")).toBe("openid email profile");
    const discord = new URL((await api.post("/v1/auth/oauth/discord/start")).body.url);
    expect(discord.searchParams.get("scope")).toBe("identify email");
  });

  it("makes an account from a new GitHub identity, by its numeric id, and signs in", async () => {
    const api = new Api();
    const email = uniqueEmail("gh");
    const id = subject();
    const r = await oauth(api, "github", { subject: id, name: "Octo Cat", email });
    expect(r.redirect.origin + r.redirect.pathname).toBe("https://cloud.raptr.dev/signin");
    expect(Object.fromEntries(r.query)).toEqual({ done: "1" });
    expect(api.oauthCookie).toBeUndefined();
    // The verifier sent with the code is the one behind the challenge.
    const ex = exchanges.at(-1);
    const challenge = new URL(r.start.body.url).searchParams.get("code_challenge");
    expect(b64url(await sha256(ex?.body.get("code_verifier") ?? ""))).toBe(challenge);
    const me = await api.get("/v1/me");
    expect(me.body.user).toMatchObject({ name: "Octo Cat", email });
    expect(me.body.identities).toEqual([
      expect.objectContaining({ provider: "github", email, last_used_at: expect.any(Number) }),
    ]);
    expect(me.body.org).toMatchObject({ name: "Octo Cat", role: "owner" });
    const row = await env.DB.prepare("SELECT subject FROM identities WHERE user_id = ?")
      .bind(me.body.user.id)
      .first();
    expect(row?.subject).toBe(id);
    expect(await audits(me.body.user.id)).toContainEqual({ action: "signed_up", detail: "github" });
    // Again, from another browser: the same account.
    const again = new Api();
    expect((await oauth(again, "github", { subject: id, email })).query.get("done")).toBe("1");
    expect((await again.get("/v1/me")).body.user.id).toBe(me.body.user.id);
  });

  it("registers the browser's key with the device", async () => {
    const api = new Api();
    const key = await rawPublic((await generateP256()).publicKey);
    await oauth(
      api,
      "discord",
      { subject: subject(), name: "Dee", email: uniqueEmail() },
      { device: { name: "Firefox on Linux", public_key: key } },
    );
    const devices = await api.get("/v1/devices");
    expect(devices.body).toEqual([
      expect.objectContaining({ name: "Firefox on Linux", kind: "web", current: true }),
    ]);
    expect(devices.body[0].key_id).toMatch(/^[A-Za-z0-9_-]{43}$/);
  });

  it("refuses a missing, wrong, reused or expired state, or another provider's", async () => {
    const profile = () => ({ subject: subject(), email: uniqueEmail("s") });
    const api = new Api();
    const none = await api.get("/v1/auth/oauth/github/callback?code=x");
    expect(none.status).toBe(302);
    expect(errorOf(none)).toBe("expired");
    const r1 = await oauth(new Api(), "github", profile(), {
      tamper: (q) => q.set("state", "made-up"),
    });
    expect(r1.query.get("error")).toBe("expired");
    // Without the cookie (another browser finishing someone's sign-in): login CSRF.
    const victim = new Api();
    const start = await new Api().post("/v1/auth/oauth/github/start");
    const state = new URL(start.body.url).searchParams.get("state") as string;
    const r2 = await victim.get(`/v1/auth/oauth/github/callback?state=${state}&code=c`);
    expect(errorOf(r2)).toBe("wrong_browser");
    expect(victim.cookie).toBeUndefined();
    // A cookie, but not the one for this state.
    const mixed = new Api();
    const r3 = await oauth(mixed, "github", profile(), {
      tamper: () => {
        mixed.oauthCookie = "__Host-raptr_oauth=wrong";
      },
    });
    expect(r3.query.get("error")).toBe("wrong_browser");
    // Used once already.
    const twice = new Api();
    const ok = await oauth(twice, "github", profile());
    expect(ok.query.get("done")).toBe("1");
    const replay = await twice.get(`/v1/auth/oauth/github/callback?state=${ok.state}&code=c`);
    expect(errorOf(replay)).toBe("expired");
    // Too late: ten minutes.
    const late = await oauth(new Api(), "github", profile(), { tamper: () => tick(601) });
    expect(late.query.get("error")).toBe("expired");
    // Started for GitHub, finished at Google's callback.
    const wrong = await oauth(new Api(), "github", profile(), { callbackProvider: "google" });
    expect(wrong.query.get("error")).toBe("wrong_browser");
  });

  it("says cancelled or failed without the provider's words", async () => {
    const cancelled = await oauth(new Api(), "google", null);
    expect(Object.fromEntries(cancelled.query)).toEqual({ error: "cancelled" });
    setExchangeFailing(true);
    try {
      const failed = await oauth(new Api(), "google", { subject: subject() });
      expect(Object.fromEntries(failed.query)).toEqual({ error: "provider_failed" });
    } finally {
      setExchangeFailing(false);
    }
  });

  it("needs an email the provider verified", async () => {
    for (const provider of ["google", "discord", "github"]) {
      const api = new Api();
      const email = uniqueEmail("unverified");
      const r = await oauth(api, provider, { subject: subject(), email, verified: false });
      expect(Object.fromEntries(r.query)).toEqual({ error: "email_unverified" });
      expect(api.cookie).toBeUndefined();
      const none = await oauth(new Api(), provider, { subject: subject() });
      expect(none.query.get("error")).toBe("email_unverified");
      const users = await env.DB.prepare("SELECT COUNT(*) AS n FROM users WHERE email = ?")
        .bind(email)
        .first<{ n: number }>();
      expect(users?.n).toBe(0);
    }
  });

  it("joins the account with that email, and asks its second factor when 2FA is on", async () => {
    const email = uniqueEmail("join");
    const { res } = await emailSignIn(email);
    const api = new Api();
    const r = await oauth(api, "google", { subject: subject(), email, name: "Someone" });
    expect(r.query.get("done")).toBe("1");
    const me = (await api.get("/v1/me")).body;
    expect(me.user.id).toBe(res.body.user_id);
    expect(me.identities).toEqual([expect.objectContaining({ provider: "google", email })]);
    expect(await audits(me.user.id)).toContainEqual({ action: "identity_linked", detail: null });

    // An account with a passkey: the provider's word isn't enough on its own.
    const ada = await signUp("Ada");
    const viaGithub = await oauth(new Api(), "github", { subject: subject(), email: ada.email });
    expect(viaGithub.query.get("mfa")).toMatch(/^mfa_/);
    expect(viaGithub.query.get("done")).toBeNull();
  });

  it("connects an identity to the signed-in account, and refuses someone else's", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const sub = subject();
    // Its email needn't be the account's.
    const other = uniqueEmail("ada-elsewhere");
    const r = await oauth(ada.api, "discord", { subject: sub, email: other }, { intent: "link" });
    expect(Object.fromEntries(r.query)).toEqual({ linked: "discord" });
    const me = await ada.api.get("/v1/me");
    expect(me.body.user.email).toBe(ada.email);
    expect(me.body.identities).toEqual([
      expect.objectContaining({ provider: "discord", email: other }),
    ]);
    // Signing in with it is Ada.
    const later = new Api();
    await oauth(later, "discord", { subject: sub, email: other });
    expect((await later.get("/v1/me")).body.user.id).toBe(ada.userId);
    // Bob can't take it.
    const bob = await signUp("Bob");
    const taken = await oauth(
      bob.api,
      "discord",
      { subject: sub },
      { intent: "link", check: await proof(bob) },
    );
    expect(Object.fromEntries(taken.query)).toEqual({ error: "identity_in_use" });
    // A second Discord account on Ada's: disconnect the first one first.
    const second = await oauth(ada.api, "discord", { subject: subject() }, { intent: "link" });
    expect(second.query.get("error")).toBe("already_linked");
    // Connecting needs a person signed in.
    const anon = await new Api().post("/v1/auth/oauth/discord/start", { intent: "link" });
    expect(anon.status).toBe(401);
    // Disconnecting is fine (the email is a way in); without 2FA, no check.
    expect((await ada.api.del("/v1/auth/identities/discord")).status).toBe(200);
    expect((await ada.api.del("/v1/auth/identities/discord")).status).toBe(404);
    expect((await ada.api.get("/v1/me")).body.identities).toEqual([]);
  });

  it("checks the provider and the origin it returns to", async () => {
    const api = new Api();
    expect((await api.post("/v1/auth/oauth/twitter/start")).body.error).toBe("not_enabled");
    expect(
      (await api.post("/v1/auth/oauth/github/start", { origin: "https://evil.example" })).status,
    ).toBe(400);
    expect((await api.post("/v1/auth/oauth/github/start", { intent: "admin" })).status).toBe(400);
  });
});

describe("two-factor authentication", () => {
  it("sets up the authenticator; email and provider sign-ins then need a code", async () => {
    const email = uniqueEmail("tfa");
    const { api } = await emailSignIn(email);
    const pending = await api.post("/v1/auth/totp/setup");
    expect(pending.body.secret).toMatch(/^[A-Z2-7]{32}$/);
    expect(pending.body.uri).toBe(
      `otpauth://totp/Raptr:${encodeURIComponent(email)}?secret=${pending.body.secret}&issuer=Raptr`,
    );
    // Not on until a code from it is seen.
    expect((await api.get("/v1/me")).body.totp).toBe(false);
    expect((await api.post("/v1/auth/totp/enable", { code: "000000" })).body.error).toBe(
      "wrong_code",
    );
    const { secret, codes } = await enableTotp(api);
    // The first second factor makes the recovery codes.
    expect(codes).toHaveLength(10);
    const me = await api.get("/v1/me");
    expect(me.body).toMatchObject({ totp: true, two_factor: true, recovery_codes_left: 10 });
    const row = await env.DB.prepare("SELECT secret FROM totp WHERE user_id = ?")
      .bind(me.body.user.id)
      .first<{ secret: string }>();
    expect(row?.secret).not.toContain(secret);
    expect((await api.post("/v1/auth/totp/setup")).body.error).toBe("totp_enabled");

    const { b, id } = await secondStep(email);
    const options = await b.post("/v1/auth/mfa/options", { flow_id: id });
    expect(options.body).toEqual({ passkey: false, totp: true, recovery: true, options: null });
    // The code just used to turn it on doesn't work again; the next step's does.
    const replay = await b.post("/v1/auth/mfa/verify", {
      flow_id: id,
      code: await codeAt(secret, 0),
    });
    expect(replay.body.error).toBe("wrong_code");
    const ok = await b.post("/v1/auth/mfa/verify", { flow_id: id, code: await codeAt(secret, 1) });
    expect(ok.status).toBe(200);
    expect((await b.get("/v1/me")).body.user.id).toBe(me.body.user.id);
    const spent = await b.post("/v1/auth/mfa/verify", {
      flow_id: id,
      code: await codeAt(secret, 1),
    });
    expect(spent.body.error).toBe("mfa_expired");

    const sub = subject();
    await oauth(api, "github", { subject: sub }, { intent: "link", check: { code: codes?.[0] } });
    const viaGithub = await oauth(new Api(), "github", { subject: sub, email });
    expect(viaGithub.query.get("mfa")).toMatch(/^mfa_/);
  });

  it("takes the account's passkey as the second step", async () => {
    const ada = await signUp("Ada");
    const { b, id } = await secondStep(ada.email);
    const options = await b.post("/v1/auth/mfa/options", { flow_id: id });
    expect(options.body).toMatchObject({ passkey: true, totp: false, recovery: true });
    expect(options.body.options.allowCredentials).toEqual([
      expect.objectContaining({ id: ada.passkey.id }),
    ]);
    // Someone else's passkey doesn't do.
    const stranger = await Passkey.create();
    const bad = await b.post("/v1/auth/mfa/verify", {
      flow_id: id,
      response: await stranger.authenticate(options.body.options, ada.userId),
    });
    expect(bad.body.error).toBe("webauthn_failed");
    const ok = await b.post("/v1/auth/mfa/verify", {
      flow_id: id,
      response: await ada.passkey.authenticate(options.body.options, ada.userId),
    });
    expect(ok.status).toBe(200);
    expect(ok.body.user_id).toBe(ada.userId);
    expect(await audits(ada.userId)).toContainEqual({ action: "signed_in", detail: "email" });
  });

  it("makes recovery codes only with the first factor, and takes each once", async () => {
    const ada = await signUp("Ada");
    expect(ada.recoveryCodes).toHaveLength(10);
    const { codes } = await enableTotp(ada.api, await proof(ada));
    expect(codes).toBeNull();
    const first = await secondStep(ada.email);
    const code = (ada.recoveryCodes[3] as string).toUpperCase().replace(/-/g, " ");
    expect((await first.b.post("/v1/auth/mfa/verify", { flow_id: first.id, code })).status).toBe(
      200,
    );
    expect((await ada.api.get("/v1/me")).body.recovery_codes_left).toBe(9);
    const second = await secondStep(ada.email);
    const again = await second.b.post("/v1/auth/mfa/verify", { flow_id: second.id, code });
    expect(again.body.error).toBe("wrong_code");
  });

  it("allows five wrong tries per sign-in, then it's gone", async () => {
    const ada = await signUp("Ada");
    const { b, id } = await secondStep(ada.email);
    for (let i = 1; i <= 4; i++)
      expect(
        (await b.post("/v1/auth/mfa/verify", { flow_id: id, code: "111111" })).body.error,
      ).toBe("wrong_code");
    const fifth = await b.post("/v1/auth/mfa/verify", { flow_id: id, code: "111111" });
    expect(fifth.body.error).toBe("mfa_expired");
    const right = await b.post("/v1/auth/mfa/verify", { flow_id: id, code: ada.recoveryCodes[0] });
    expect(right.body.error).toBe("mfa_expired");
    expect(b.cookie).toBeUndefined();
  });

  it("isn't asked of a passkey sign-in", async () => {
    const ada = await signUp("Ada");
    await enableTotp(ada.api, await proof(ada));
    const api = new Api();
    const opts = await api.post("/v1/auth/login/options");
    const res = await api.post("/v1/auth/login/verify", {
      flow_id: opts.body.flow_id,
      response: await ada.passkey.authenticate(opts.body.options, ada.userId),
    });
    expect(res.status).toBe(200);
    expect(res.body.user_id).toBe(ada.userId);
  });

  it("renews recovery codes and turns off only after a fresh check", async () => {
    const ada: User = await signUp("Ada", { passkey: false });
    expect((await ada.api.post("/v1/auth/recovery-codes")).body.error).toBe("two_factor_off");
    const { secret, codes } = await enableTotp(ada.api);
    tick(30);
    expect((await ada.api.post("/v1/auth/recovery-codes")).body.error).toBe(
      "second_factor_required",
    );
    const renewed = await ada.api.post("/v1/auth/recovery-codes", {
      code: await codeAt(secret, 0),
    });
    expect(renewed.body.recovery_codes).toHaveLength(10);
    expect(renewed.body.recovery_codes).not.toContain(codes?.[0]);
    // The old ones are void.
    expect((await ada.api.del("/v1/auth/totp", { code: codes?.[0] })).body.error).toBe(
      "wrong_code",
    );
    expect((await ada.api.del("/v1/auth/totp")).body.error).toBe("second_factor_required");
    const off = await ada.api.del("/v1/auth/totp", { code: renewed.body.recovery_codes[0] });
    expect(off.body).toEqual({ ok: true, two_factor: false });
    const me = await ada.api.get("/v1/me");
    expect(me.body).toMatchObject({ totp: false, two_factor: false, recovery_codes_left: 0 });
    // 2FA off: email links sign straight in again.
    const back = await emailSignIn(ada.email);
    expect(back.res.body.user_id).toBe(ada.userId);
    expect((await audits(ada.userId)).map((a) => a.action)).toEqual(
      expect.arrayContaining(["totp_enabled", "recovery_codes_renewed", "totp_disabled"]),
    );
  });

  it("keeps 2FA on while a passkey stays", async () => {
    const ada = await signUp("Ada");
    const { secret } = await enableTotp(ada.api, await proof(ada));
    tick(30);
    const off = await ada.api.del("/v1/auth/totp", { code: await codeAt(secret, 0) });
    expect(off.body).toEqual({ ok: true, two_factor: true });
    expect((await ada.api.get("/v1/me")).body.recovery_codes_left).toBe(10);
  });

  it("limits code tries per account", async () => {
    const ada = await signUp("Ada", { passkey: false });
    await ada.api.post("/v1/auth/totp/setup");
    let last = 0;
    for (let i = 0; i < 11; i++)
      last = (await ada.api.post("/v1/auth/totp/enable", { code: "000000" })).status;
    expect(last).toBe(429);
  });
});
