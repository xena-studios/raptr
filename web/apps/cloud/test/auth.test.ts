// Accounts: email sign-up, passkey sign-in, sessions, CSRF, CORS, passkeys, keys and health.
import { env, exports } from "cloudflare:workers";
import { generateP256, rawPublic } from "@raptr/protocol/link";
import { describe, expect, it } from "vitest";
import { Api, proof, signUp, withPasskey } from "./helpers/api.ts";
import { lastLink } from "./helpers/mailbox.ts";
import { ORIGIN, Passkey } from "./helpers/passkey.ts";
import vectors from "./vectors/e2e.json";

describe("sign-up and sign-in", () => {
  it("signs up by email, makes a personal org, and starts a session", async () => {
    const ada = await signUp("Ada");
    expect(ada.api.cookie).toMatch(/^__Host-raptr_session=/);
    const me = await ada.api.get("/v1/me");
    expect(me.status).toBe(200);
    expect(me.body.user).toMatchObject({ id: ada.userId, name: "Ada", email: ada.email });
    expect(me.body.org).toMatchObject({ name: "Ada", role: "owner" });
    expect(me.body.device_id).toBe(ada.deviceId);
    expect(me.body.passkeys).toHaveLength(1);
    const audit = await env.DB.prepare("SELECT action FROM audit WHERE user_id = ?")
      .bind(ada.userId)
      .all();
    expect(audit.results.map((r) => r.action)).toContain("signed_up");
  });

  it("sets a Secure, HttpOnly, SameSite=Lax cookie", async () => {
    const api = new Api();
    await api.post("/v1/auth/email/start", { email: "cookie@example.com" });
    const res = await api.post("/v1/auth/email/verify", {
      token: lastLink("cookie@example.com").token,
    });
    const cookie = res.headers.get("set-cookie") ?? "";
    expect(cookie).toContain("HttpOnly");
    expect(cookie).toContain("Secure");
    expect(cookie).toContain("SameSite=Lax");
    expect(cookie).toContain("Path=/");
  });

  it("signs in again with the same passkey, keeping the browser's device", async () => {
    const ada = await signUp();
    const api = new Api();
    const opts = await api.post("/v1/auth/login/options");
    expect(opts.status).toBe(200);
    const res = await api.post("/v1/auth/login/verify", {
      flow_id: opts.body.flow_id,
      response: await ada.passkey.authenticate(opts.body.options, ada.userId),
      device_id: ada.deviceId,
    });
    expect(res.status).toBe(200);
    expect(res.body).toEqual({ user_id: ada.userId, device_id: ada.deviceId });
    expect((await api.get("/v1/me")).body.user.id).toBe(ada.userId);
  });

  it("makes a new device when the browser has none (or someone else's)", async () => {
    const ada = await signUp();
    const bob = await signUp("Bob");
    const api = new Api();
    const opts = await api.post("/v1/auth/login/options");
    const res = await api.post("/v1/auth/login/verify", {
      flow_id: opts.body.flow_id,
      response: await ada.passkey.authenticate(opts.body.options, ada.userId),
      device_id: bob.deviceId,
    });
    expect(res.status).toBe(200);
    expect(res.body.device_id).not.toBe(bob.deviceId);
    expect(res.body.device_id).not.toBe(ada.deviceId);
  });

  it("refuses a reused challenge, a wrong origin, an unknown passkey and a forged signature", async () => {
    const ada = await signUp();
    const api = new Api();
    const opts = await api.post("/v1/auth/login/options");
    const response = await ada.passkey.authenticate(opts.body.options, ada.userId);
    expect(
      (await api.post("/v1/auth/login/verify", { flow_id: opts.body.flow_id, response })).status,
    ).toBe(200);
    const again = await api.post("/v1/auth/login/verify", { flow_id: opts.body.flow_id, response });
    expect(again.body.error).toBe("webauthn_failed");

    const evil = await Passkey.create("https://evil.example");
    const opts2 = await ada.api.post("/v1/auth/passkeys/options", await proof(ada));
    const r2 = await ada.api.post("/v1/auth/passkeys", {
      flow_id: opts2.body.flow_id,
      response: await evil.register(opts2.body.options),
    });
    expect(r2.status).toBe(400);
    expect(r2.body.error).toBe("webauthn_failed");

    const stranger = await Passkey.create();
    const opts3 = await api.post("/v1/auth/login/options");
    const r3 = await api.post("/v1/auth/login/verify", {
      flow_id: opts3.body.flow_id,
      response: await stranger.authenticate(opts3.body.options, ada.userId),
    });
    expect(r3.body.error).toBe("webauthn_failed");

    // Ada's credential id, signed by another key.
    const opts4 = await api.post("/v1/auth/login/options");
    const signedByStranger = await stranger.authenticate(opts4.body.options, ada.userId);
    const r4 = await api.post("/v1/auth/login/verify", {
      flow_id: opts4.body.flow_id,
      response: { ...signedByStranger, id: ada.passkey.id, rawId: ada.passkey.id },
    });
    expect(r4.body.error).toBe("webauthn_failed");
  });

  it("requires user verification, adding a passkey and signing in", async () => {
    const api = new Api();
    const lazy = await Passkey.create();
    lazy.verified = false;
    const ada = await signUp();
    const opts = await ada.api.post("/v1/auth/passkeys/options", await proof(ada));
    expect(opts.body.options.authenticatorSelection.userVerification).toBe("required");
    const r = await ada.api.post("/v1/auth/passkeys", {
      flow_id: opts.body.flow_id,
      response: await lazy.register(opts.body.options),
    });
    expect(r.body.error).toBe("webauthn_failed");

    ada.passkey.verified = false;
    const login = await api.post("/v1/auth/login/options");
    expect(login.body.options.userVerification).toBe("required");
    const r2 = await api.post("/v1/auth/login/verify", {
      flow_id: login.body.flow_id,
      response: await ada.passkey.authenticate(login.body.options, ada.userId),
    });
    expect(r2.body.error).toBe("webauthn_failed");
  });

  it("signs out: the session ends and the device is revoked", async () => {
    const ada = await signUp();
    const cookie = ada.api.cookie;
    const res = await ada.api.post("/v1/auth/logout");
    expect(res.status).toBe(200);
    expect(ada.api.cookie).toBeUndefined();
    ada.api.cookie = cookie;
    expect((await ada.api.get("/v1/me")).status).toBe(401);
    const row = await env.DB.prepare("SELECT revoked_at FROM devices WHERE id = ?")
      .bind(ada.deviceId)
      .first();
    expect(row?.revoked_at).not.toBeNull();
  });

  it("needs a session for /me", async () => {
    const res = await new Api().get("/v1/me");
    expect(res.status).toBe(401);
    expect(res.body).toMatchObject({ error: "unauthorized" });
  });
});

describe("passkeys", () => {
  it("adds another passkey, signs in with it, and asks before removing the last one", async () => {
    const ada = await signUp();
    const second = await Passkey.create();
    const opts = await ada.api.post("/v1/auth/passkeys/options", await proof(ada));
    expect(opts.body.options.excludeCredentials).toEqual([
      expect.objectContaining({ id: ada.passkey.id }),
    ]);
    const added = await ada.api.post("/v1/auth/passkeys", {
      flow_id: opts.body.flow_id,
      response: await second.register(opts.body.options),
      name: "Phone",
    });
    expect(added.status).toBe(200);
    // Not the first second factor: no new recovery codes.
    expect(added.body).toEqual({ id: second.id, name: "Phone", recovery_codes: null });

    const api = new Api();
    const login = await api.post("/v1/auth/login/options");
    const res = await api.post("/v1/auth/login/verify", {
      flow_id: login.body.flow_id,
      response: await second.authenticate(login.body.options, ada.userId),
    });
    expect(res.status).toBe(200);

    // Removing any passkey takes a fresh check.
    const bare = await ada.api.del(`/v1/auth/passkeys/${ada.passkey.id}`);
    expect(bare.status).toBe(403);
    expect(bare.body.error).toBe("second_factor_required");
    const first = await ada.api.del(`/v1/auth/passkeys/${ada.passkey.id}`, await proof(ada));
    expect(first.body).toEqual({ ok: true, two_factor: true });
    // The last one turns 2FA off.
    const off = await ada.api.del(
      `/v1/auth/passkeys/${second.id}`,
      await withPasskey(ada.api, second, ada.userId),
    );
    expect(off.body).toEqual({ ok: true, two_factor: false });
    const me = await ada.api.get("/v1/me");
    expect(me.body).toMatchObject({ passkeys: [], two_factor: false, recovery_codes_left: 0 });
    expect((await ada.api.del("/v1/auth/passkeys/nope")).status).toBe(404);
  });

  it("can't finish someone else's add-passkey ceremony", async () => {
    const ada = await signUp();
    const bob = await signUp("Bob");
    const opts = await ada.api.post("/v1/auth/passkeys/options", await proof(ada));
    const res = await bob.api.post("/v1/auth/passkeys", {
      flow_id: opts.body.flow_id,
      response: await (await Passkey.create()).register(opts.body.options),
    });
    expect(res.body.error).toBe("webauthn_failed");
  });
});

describe("request hygiene", () => {
  it("refuses mutating requests without X-Raptr: 1 (CSRF)", async () => {
    const ada = await signUp();
    const res = await ada.api.req("POST", "/v1/auth/logout", {}, { "x-raptr": "0" });
    expect(res.status).toBe(403);
    expect(res.body.error).toBe("csrf");
  });

  it("allows CORS with credentials from the app origin only", async () => {
    const pre = await exports.default.fetch("https://cloud.raptr.dev/v1/me", {
      method: "OPTIONS",
      headers: {
        origin: ORIGIN,
        "access-control-request-method": "POST",
        "access-control-request-headers": "x-raptr",
      },
    });
    expect(pre.headers.get("access-control-allow-origin")).toBe(ORIGIN);
    expect(pre.headers.get("access-control-allow-credentials")).toBe("true");
    expect(pre.headers.get("access-control-allow-headers")?.toLowerCase()).toContain("x-raptr");
    const evil = await exports.default.fetch("https://cloud.raptr.dev/v1/me", {
      method: "OPTIONS",
      headers: { origin: "https://evil.example", "access-control-request-method": "POST" },
    });
    expect(evil.headers.get("access-control-allow-origin")).toBeNull();
  });

  it("refuses bodies that aren't small JSON objects", async () => {
    const api = new Api();
    expect((await api.req("POST", "/v1/pair/start", "[1]")).body.error).toBe("bad_request");
    const big = await api.post("/v1/auth/email/start", { name: "x".repeat(70_000) });
    expect(big.status).toBe(413);
  });

  it("rate-limits the auth endpoints per IP", async () => {
    const api = new Api();
    let last = 0;
    for (let i = 0; i < 31; i++) last = (await api.post("/v1/auth/login/options")).status;
    expect(last).toBe(429);
    const res = await api.post("/v1/auth/login/options");
    expect(res.body.error).toBe("rate_limited");
    expect(Number(res.headers.get("retry-after"))).toBeGreaterThan(0);
    // Another address is unaffected.
    expect((await new Api().post("/v1/auth/login/options")).status).toBe(200);
  });
});

describe("keys and health", () => {
  it("publishes the signing key as a JWK set", async () => {
    const res = await new Api().get("/v1/keys");
    expect(res.status).toBe(200);
    expect(res.body).toEqual({
      issuer: "https://cloud.raptr.dev",
      keys: [
        {
          kty: "OKP",
          crv: "Ed25519",
          x: vectors.tokens.cloud_key.public,
          kid: vectors.tokens.cloud_key.kid,
          alg: "EdDSA",
          use: "sig",
        },
      ],
    });
  });

  it("answers health on both paths, and 404s in JSON", async () => {
    const api = new Api();
    expect((await api.get("/health")).body).toEqual({ ok: true, service: "raptr-cloud" });
    expect((await api.get("/v1/health")).body).toEqual({ ok: true, service: "raptr-cloud" });
    expect((await api.get("/v1/nope")).body.error).toBe("not_found");
  });
});

/** Changes one character of y, which takes the point off the curve. */
const offCurve = (key: string) => key.slice(0, 60) + (key[60] === "A" ? "B" : "A") + key.slice(61);

describe("device keys", () => {
  it("lets a device set its own E2E key, never another's, and checks the point", async () => {
    const ada = await signUp();
    const key = await rawPublic((await generateP256()).publicKey);
    const res = await ada.api.post(`/v1/devices/${ada.deviceId}/key`, { public_key: key });
    expect(res.status).toBe(200);
    expect(res.body.key_id).toMatch(/^[A-Za-z0-9_-]{43}$/);
    const bad = await ada.api.post(`/v1/devices/${ada.deviceId}/key`, {
      public_key: offCurve(key),
    });
    expect(bad.status).toBe(400);
    const bob = await signUp("Bob");
    expect(
      (await bob.api.post(`/v1/devices/${ada.deviceId}/key`, { public_key: key })).status,
    ).toBe(403);
  });
});
