// Regression tests for the PR #117 security review: a stolen session can't change the ways
// in without a factor the account already had, and is told about every change; removals
// can't race 2FA off; recovery codes are keyed per account; only plain email addresses;
// provider accounts join only after the second step; a link's `verify` takes only its own
// browser's device; and the derived keys don't depend on how LINK_SIGNING_KEY is written.
import { env } from "cloudflare:workers";
import { b64url, loadSigningKey, pemFromPkcs8, pkcs8FromSeed, sha256 } from "@raptr/protocol/link";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { Env } from "../src/env.ts";
import { fromBase32, hashRecoveryCode, hotp, openSecret, sealSecret, stepAt } from "../src/totp.ts";
import { mailboxKey, normalizeEmail } from "../src/util.ts";
import { Api, addPasskey, proof, signUp } from "./helpers/api.ts";
import { lastLink, sent } from "./helpers/mailbox.ts";
import { Passkey } from "./helpers/passkey.ts";
import { installProviders, oauth } from "./helpers/providers.ts";

beforeAll(() => installProviders());

let clock = Date.UTC(2032, 0, 1) / 1000;
beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  clock += 3600;
  vi.setSystemTime(clock * 1000);
});
afterEach(() => vi.useRealTimers());

const code = (secret: string, offset = 0) => hotp(fromBase32(secret), stepAt(clock) + offset);
let subjects = 5000;
const subject = () => String(++subjects);
/** The security notices sent to `to` since `from` (an index into `sent`). */
const notices = (to: string, from: number) =>
  sent.slice(from).filter((m) => m.to === to && m.type === "security_notice");

describe("a stolen session (finding 1)", () => {
  it("can't add, remove or renew factors, or connect providers, without an existing one", async () => {
    const victim = await signUp("Vic");
    const thief = victim.api;
    const need = (r: { status: number; body: { error?: string } }) => {
      expect(r.status).toBe(403);
      expect(r.body.error).toBe("second_factor_required");
    };
    need(await thief.post("/v1/auth/totp/setup"));
    need(await thief.post("/v1/auth/passkeys/options"));
    need(await thief.del(`/v1/auth/passkeys/${victim.passkey.id}`, {}));
    need(await thief.post("/v1/auth/recovery-codes"));
    need(await thief.post("/v1/auth/oauth/github/start", { intent: "link" }));
    // A made-up code or someone else's passkey is no proof either.
    const wrong = await thief.post("/v1/auth/totp/setup", { code: "123456" });
    expect(wrong.body.error).toBe("wrong_code");
    const re = await thief.post("/v1/auth/reauth/options");
    const stranger = await Passkey.create();
    const forged = await thief.post("/v1/auth/passkeys/options", {
      passkey: {
        flow_id: re.body.flow_id,
        response: await stranger.authenticate(re.body.options, victim.userId),
      },
    });
    expect(forged.body.error).toBe("webauthn_failed");
    const me = (await thief.get("/v1/me")).body;
    expect(me).toMatchObject({ totp: false, recovery_codes_left: 10 });
    expect(me.passkeys).toHaveLength(1);
  });

  it("can't use a factor it set up before 2FA was on once a passkey arrives", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const pending = await ada.api.post("/v1/auth/totp/setup");
    expect(pending.status).toBe(200);
    await addPasskey(ada.api, await Passkey.create());
    const late = await ada.api.post("/v1/auth/totp/enable", {
      code: await code(pending.body.secret),
    });
    expect(late.status).toBe(400);
    expect((await ada.api.get("/v1/me")).body.totp).toBe(false);
  });

  it("works with a fresh check, and every change is emailed to the account", async () => {
    const ada = await signUp("Ada");
    let from = sent.length;
    // A second passkey.
    const phone = await Passkey.create();
    await addPasskey(ada.api, phone, "Phone", await proof(ada));
    // Notices go after the answer.
    await vi.waitFor(() => expect(notices(ada.email, from)).toHaveLength(1));
    expect(notices(ada.email, from).map((m) => m.text)).toEqual([
      expect.stringContaining('A passkey ("Phone") was added.'),
    ]);
    // The authenticator app.
    from = sent.length;
    const setup = await ada.api.post("/v1/auth/totp/setup", await proof(ada));
    expect(setup.status).toBe(200);
    await ada.api.post("/v1/auth/totp/enable", { code: await code(setup.body.secret) });
    // New recovery codes.
    const renewed = await ada.api.post("/v1/auth/recovery-codes", await proof(ada));
    expect(renewed.status).toBe(200);
    // Connecting and disconnecting GitHub.
    const linked = await oauth(
      ada.api,
      "github",
      { subject: subject(), email: "ada-gh@example.com" },
      { intent: "link", check: await proof(ada) },
    );
    expect(linked.query.get("linked")).toBe("github");
    const bare = await ada.api.del("/v1/auth/identities/github");
    expect(bare.body.error).toBe("second_factor_required");
    expect((await ada.api.del("/v1/auth/identities/github", await proof(ada))).status).toBe(200);
    // Removing the phone's passkey, then turning the app off.
    expect((await ada.api.del(`/v1/auth/passkeys/${phone.id}`, await proof(ada))).status).toBe(200);
    clock += 30;
    vi.setSystemTime(clock * 1000);
    const off = await ada.api.del("/v1/auth/totp", { code: await code(setup.body.secret) });
    expect(off.body).toEqual({ ok: true, two_factor: true });
    // The text's first line is the heading; the second says what changed. Each goes after
    // its answer, so their order can vary.
    await vi.waitFor(() => expect(notices(ada.email, from)).toHaveLength(6));
    expect(
      notices(ada.email, from)
        .map((m) => m.text.split("\n\n")[1])
        .sort(),
    ).toEqual(
      [
        "An authenticator app was set up.",
        "New recovery codes were made (the old ones stopped working).",
        "A GitHub account (ada-gh@example.com) was connected.",
        "A GitHub account was disconnected.",
        'A passkey ("Phone") was removed.',
        "The authenticator app was turned off.",
      ].sort(),
    );
  });
});

describe("removing passkeys at once (finding 2)", () => {
  it("can't leave 2FA off with recovery codes, or without a check", async () => {
    const ada = await signUp("Rac");
    const second = await Passkey.create();
    await addPasskey(ada.api, second, "Second", await proof(ada));
    const ids = [ada.passkey.id, second.id];
    // No check: neither goes.
    const bare = await Promise.all(ids.map((id) => ada.api.del(`/v1/auth/passkeys/${id}`, {})));
    expect(bare.map((r) => r.status)).toEqual([403, 403]);
    expect((await ada.api.get("/v1/me")).body.passkeys).toHaveLength(2);
    // Both at once, each proven: 2FA ends off, and its recovery codes with it.
    const both = await Promise.all(
      ids.map((id, i) => ada.api.del(`/v1/auth/passkeys/${id}`, { code: ada.recoveryCodes[i] })),
    );
    expect(both.map((r) => r.status)).toEqual([200, 200]);
    expect(both.map((r) => r.body.two_factor)).toContain(false);
    const me = (await ada.api.get("/v1/me")).body;
    expect(me).toMatchObject({ passkeys: [], two_factor: false, recovery_codes_left: 0 });
  });
});

describe("recovery codes and sealed secrets (findings 3 and 7)", () => {
  it("hashes recovery codes per account, under a key", async () => {
    const e = env as unknown as Env;
    const a = await hashRecoveryCode(e, "usr_a", "abcd-efgh-jkmn");
    expect(a).toBe(await hashRecoveryCode(e, "usr_a", "abcd-efgh-jkmn"));
    expect(a).not.toBe(await hashRecoveryCode(e, "usr_b", "abcd-efgh-jkmn"));
    expect(a).not.toBe(b64url(await sha256("recovery:abcd-efgh-jkmn")));
    const other = { ...e, LINK_SIGNING_KEY: pemFromPkcs8(pkcs8FromSeed(new Uint8Array(32))) };
    expect(await hashRecoveryCode(other, "usr_a", "abcd-efgh-jkmn")).not.toBe(a);
  });

  it("derives the same keys from a PEM and a JWK of the signing key", async () => {
    const e = env as unknown as Env;
    const key = await loadSigningKey(e.LINK_SIGNING_KEY);
    const pem = { ...e, LINK_SIGNING_KEY: pemFromPkcs8(pkcs8FromSeed(key.seed)) };
    const jwk = {
      ...e,
      LINK_SIGNING_KEY: JSON.stringify({
        kty: "OKP",
        crv: "Ed25519",
        d: b64url(key.seed),
        x: key.x,
      }),
    };
    const secret = new Uint8Array(20).fill(7);
    expect(await openSecret(jwk, "usr_a", await sealSecret(pem, "usr_a", secret))).toEqual(secret);
    expect(await hashRecoveryCode(jwk, "usr_a", "x")).toBe(
      await hashRecoveryCode(pem, "usr_a", "x"),
    );
  });

  it("answers 409 totp_unreadable, not a 500, when a secret can't be opened", async () => {
    const e = env as unknown as Env;
    await expect(openSecret(e, "usr_a", "bm90LWEtc2VjcmV0")).rejects.toMatchObject({
      status: 409,
      code: "totp_unreadable",
    });
    const ada = await signUp("Ada", { passkey: false });
    const setup = await ada.api.post("/v1/auth/totp/setup");
    await ada.api.post("/v1/auth/totp/enable", { code: await code(setup.body.secret) });
    await env.DB.prepare("UPDATE totp SET secret = ? WHERE user_id = ?")
      .bind(await sealSecret(e, "usr_someone_else", new Uint8Array(20)), ada.userId)
      .run();
    const r = await ada.api.post("/v1/auth/recovery-codes", { code: "123456" });
    expect(r.status).toBe(409);
    expect(r.body.error).toBe("totp_unreadable");
  });
});

describe("email addresses (finding 4)", () => {
  it("takes only plain ASCII addresses, lowercased after the check", () => {
    for (const bad of [
      '"Call+1-800-SCAM"<victim@example.com>',
      "Victim <victim@example.com>",
      "victim@example.com, a@b.cd",
      '"a b"@example.com',
      "a b@example.com",
      "a@b",
      "a..b@example.com",
      ".a@example.com",
      "a@-x.com",
      "a@x.c",
      "Kelvin@example.com",
      "jörg@example.de",
      "a@exämple.de",
      "a\u0000@example.com",
      `${"x".repeat(65)}@example.com`,
    ])
      expect(normalizeEmail(bad), bad).toBeNull();
    expect(normalizeEmail("  Ada.Lovelace+cloud@Example.COM ")).toBe(
      "ada.lovelace+cloud@example.com",
    );
    expect(normalizeEmail("o'brien@mail.example.org")).toBe("o'brien@mail.example.org");
    expect(mailboxKey("ada+one@example.com")).toBe("ada@example.com");
    expect(mailboxKey("ada@example.com")).toBe("ada@example.com");
  });

  it("refuses display names in email/start", async () => {
    const r = await new Api().post("/v1/auth/email/start", {
      email: '"Call+1-800-SCAM"<victim@example.com>',
    });
    expect(r.status).toBe(400);
  });

  it("counts plus-addressed emails against the one mailbox, and sends to the address given", async () => {
    let last = 0;
    for (let i = 1; i <= 6; i++)
      last = (await new Api().post("/v1/auth/email/start", { email: `plus+${i}@example.com` }))
        .status;
    expect(last).toBe(429);
    expect(lastLink("plus+5@example.com").kind).toBe("token");
  });
});

describe("signing in with a recovery code", () => {
  it("tells the account, with how many are left; other codes don't", async () => {
    const ada = await signUp("Ada");
    const b = new Api();
    await b.post("/v1/auth/email/start", { email: ada.email });
    const verify = await b.post("/v1/auth/email/verify", { token: lastLink(ada.email).token });
    const flow = verify.body.mfa as string;
    expect(flow).toMatch(/^mfa_/);
    let from = sent.length;
    const ok = await b.post("/v1/auth/mfa/verify", { flow_id: flow, code: ada.recoveryCodes[0] });
    expect(ok.status).toBe(200);
    // Sent after the answer.
    await vi.waitFor(() => expect(notices(ada.email, from)).toHaveLength(1));
    const [notice, ...more] = notices(ada.email, from);
    expect(more).toEqual([]);
    expect(notice?.text.split("\n\n").slice(0, 3)).toEqual([
      "A recovery code was used",
      "A recovery code was used to sign in.",
      "9 recovery codes are left. You can make new ones in Settings → Sign-in & security.",
    ]);
    // A fresh check with one is about the change it allows, which has its own notice.
    from = sent.length;
    const renewed = await ada.api.post("/v1/auth/recovery-codes", { code: ada.recoveryCodes[1] });
    expect(renewed.status).toBe(200);
    await vi.waitFor(() => expect(notices(ada.email, from)).toHaveLength(1));
    expect(notices(ada.email, from).map((m) => m.text.split("\n\n")[1])).toEqual([
      "New recovery codes were made (the old ones stopped working).",
    ]);
  });
});

describe("joining an account by its email (finding 5)", () => {
  it("connects the provider only after the second step", async () => {
    const ada = await signUp("Ada");
    const sub = subject();
    const b = new Api();
    const r = await oauth(b, "google", { subject: sub, email: ada.email });
    const flow = r.query.get("mfa") as string;
    expect(flow).toMatch(/^mfa_/);
    const before = await env.DB.prepare(
      "SELECT 1 FROM identities WHERE provider = 'google' AND subject = ?",
    )
      .bind(sub)
      .first();
    expect(before).toBeNull();
    expect((await ada.api.get("/v1/me")).body.identities).toEqual([]);
    const from = sent.length;
    const ok = await b.post("/v1/auth/mfa/verify", { flow_id: flow, code: ada.recoveryCodes[0] });
    expect(ok.status).toBe(200);
    expect((await ada.api.get("/v1/me")).body.identities).toEqual([
      expect.objectContaining({ provider: "google", email: ada.email }),
    ]);
    // One notice for the sign-in: the provider it connected and the recovery code it took
    // (sent after the answer).
    await vi.waitFor(() => expect(notices(ada.email, from)).toHaveLength(1));
    const joined = notices(ada.email, from);
    expect(joined[0]?.text.split("\n\n").slice(1, 4)).toEqual([
      `A Google account (${ada.email}) was connected.`,
      "A recovery code was used to sign in.",
      "9 recovery codes are left. You can make new ones in Settings → Sign-in & security.",
    ]);
    // A sign-in that never passes the second step connects nothing.
    const sub2 = subject();
    const eve = await signUp("Eve");
    await oauth(new Api(), "discord", { subject: sub2, email: eve.email });
    expect((await eve.api.get("/v1/me")).body.identities).toEqual([]);
  });

  it("says already_linked before the second step when that provider is connected", async () => {
    const ada = await signUp("Ada");
    await oauth(
      ada.api,
      "github",
      { subject: subject(), email: ada.email },
      { intent: "link", check: await proof(ada) },
    );
    const r = await oauth(new Api(), "github", { subject: subject(), email: ada.email });
    expect(r.query.get("error")).toBe("already_linked");
  });
});

describe("the browser opening an email link (finding 6)", () => {
  it("is the device, not what was sent with start", async () => {
    const email = "device-check@example.com";
    const api = new Api();
    const planted = { name: "Planted", public_key: "BAAA" };
    await api.post("/v1/auth/email/start", { email, device: planted });
    const r = await api.post("/v1/auth/email/verify", { token: lastLink(email).token });
    expect(r.status).toBe(200);
    const row = await env.DB.prepare("SELECT name, public_key FROM devices WHERE id = ?")
      .bind(r.body.device_id)
      .first<{ name: string; public_key: string | null }>();
    expect(row).toEqual({ name: "Web browser", public_key: null });
  });
});
