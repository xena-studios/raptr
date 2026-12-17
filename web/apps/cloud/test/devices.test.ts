// The desktop sign-in (device authorization flow), the device list and revoking.
import { env } from "cloudflare:workers";
import { generateP256, rawPublic } from "@raptr/protocol/link";
import { describe, expect, it, vi } from "vitest";
import { Api, proof, signUp } from "./helpers/api.ts";
import { sent } from "./helpers/mailbox.ts";

/** Lets the next poll through without slow_down. */
const rewindPoll = (code: string) =>
  env.DB.prepare("UPDATE device_codes SET last_polled_at = last_polled_at - 10 WHERE user_code = ?")
    .bind(code.replace("-", ""))
    .run();

async function startDesktop(name = "Ada's Mac", withKey = true) {
  const desktop = new Api();
  desktop.origin = undefined;
  const key = await generateP256();
  const res = await desktop.post("/v1/device/code", {
    name,
    ...(withKey ? { public_key: await rawPublic(key.publicKey) } : {}),
  });
  return { desktop, res, key };
}

describe("desktop sign-in", () => {
  it("issues a code, waits, and gives a revocable token once approved", async () => {
    const ada = await signUp();
    const { desktop, res } = await startDesktop();
    expect(res.status).toBe(200);
    expect(res.body).toMatchObject({
      verification_uri: "https://cloud.raptr.dev/device",
      expires_in: 600,
      interval: 5,
    });
    expect(res.body.user_code).toMatch(/^[A-HJKMNP-Z2-9]{4}-[A-HJKMNP-Z2-9]{4}$/);
    expect(res.body.verification_uri_complete).toBe(
      `https://cloud.raptr.dev/device?code=${res.body.user_code}`,
    );
    const code = res.body.device_code;

    const pending = await desktop.post("/v1/device/token", { device_code: code });
    expect(pending.status).toBe(400);
    expect(pending.body.error).toBe("authorization_pending");
    const fast = await desktop.post("/v1/device/token", { device_code: code });
    expect(fast.body.error).toBe("slow_down");

    // 2FA is on (Ada has a passkey): approving takes a fresh check.
    const unproven = await ada.api.post("/v1/device/approve", {
      user_code: res.body.user_code.toLowerCase(),
    });
    expect(unproven.status).toBe(403);
    expect(unproven.body.error).toBe("second_factor_required");
    const approved = await ada.api.post("/v1/device/approve", {
      user_code: res.body.user_code.toLowerCase(),
      ...(await proof(ada)),
    });
    expect(approved.status).toBe(200);
    expect(approved.body).toEqual({ ok: true, name: "Ada's Mac", approved: true });

    await rewindPoll(res.body.user_code);
    const done = await desktop.post("/v1/device/token", { device_code: code });
    expect(done.status).toBe(200);
    expect(done.body.token).toMatch(/^rdt_/);
    expect(done.body.user_id).toBe(ada.userId);

    // Single use.
    expect((await desktop.post("/v1/device/token", { device_code: code })).body.error).toBe(
      "expired_token",
    );

    // The token works as Bearer, and the device shows in the list with its key.
    desktop.bearer = done.body.token;
    expect((await desktop.get("/v1/me")).body.device_id).toBe(done.body.device_id);
    const list = await ada.api.get("/v1/devices");
    const mac = list.body.find((d: { id: string }) => d.id === done.body.device_id);
    expect(mac).toMatchObject({ name: "Ada's Mac", kind: "desktop", current: false });
    expect(mac.key_id).toBeTruthy();
    expect(list.body.find((d: { current: boolean }) => d.current).id).toBe(ada.deviceId);

    // Revoking it ends the token.
    expect((await ada.api.del(`/v1/devices/${done.body.device_id}`)).status).toBe(200);
    expect((await desktop.get("/v1/me")).status).toBe(401);
    expect((await ada.api.get("/v1/devices")).body.map((d: { id: string }) => d.id)).not.toContain(
      done.body.device_id,
    );
    const audit = await env.DB.prepare(
      "SELECT action FROM audit WHERE user_id = ? AND action = 'device_revoked'",
    )
      .bind(ada.userId)
      .all();
    expect(audit.results).toHaveLength(1);
  });

  it("shows what's asking before it's approved, and answers only once", async () => {
    const ada = await signUp();
    const { res } = await startDesktop("Eve's laptop");
    const look = await ada.api.post("/v1/device/lookup", { user_code: res.body.user_code });
    expect(look.status).toBe(200);
    expect(look.body).toMatchObject({ name: "Eve's laptop", created_at: expect.any(Number) });
    expect("ip" in look.body && "location" in look.body).toBe(true);
    expect(
      (await new Api().post("/v1/device/lookup", { user_code: res.body.user_code })).status,
    ).toBe(401);
    await ada.api.post("/v1/device/approve", { user_code: res.body.user_code, deny: true });
    // Answered: no second answer, and no more lookups.
    expect(
      (await ada.api.post("/v1/device/approve", { user_code: res.body.user_code })).body.error,
    ).toBe("invalid_code");
    expect(
      (await ada.api.post("/v1/device/lookup", { user_code: res.body.user_code })).body.error,
    ).toBe("invalid_code");
  });

  it("says access_denied when the user declines", async () => {
    const ada = await signUp();
    const { desktop, res } = await startDesktop();
    await ada.api.post("/v1/device/approve", { user_code: res.body.user_code, deny: true });
    const r = await desktop.post("/v1/device/token", { device_code: res.body.device_code });
    expect(r.body.error).toBe("access_denied");
  });

  it("says expired_token for unknown and expired codes, and invalid_code to the approver", async () => {
    const ada = await signUp();
    const { desktop, res } = await startDesktop();
    await env.DB.prepare("UPDATE device_codes SET expires_at = 0 WHERE user_code = ?")
      .bind(res.body.user_code.replace("-", ""))
      .run();
    expect(
      (await ada.api.post("/v1/device/approve", { user_code: res.body.user_code })).body.error,
    ).toBe("invalid_code");
    expect(
      (await desktop.post("/v1/device/token", { device_code: res.body.device_code })).body.error,
    ).toBe("expired_token");
    expect((await desktop.post("/v1/device/token", { device_code: "rdc_nope" })).body.error).toBe(
      "expired_token",
    );
    expect((await ada.api.post("/v1/device/approve", { user_code: "0000-0000" })).body.error).toBe(
      "invalid_code",
    );
  });

  it("needs a session to approve", async () => {
    const { res } = await startDesktop();
    expect(
      (await new Api().post("/v1/device/approve", { user_code: res.body.user_code })).status,
    ).toBe(401);
  });

  it("rate-limits new codes per IP", async () => {
    const desktop = new Api();
    let status = 0;
    for (let i = 0; i < 11; i++)
      status = (await desktop.post("/v1/device/code", { name: "x" })).status;
    expect(status).toBe(429);
  });

  it("can't revoke someone else's device", async () => {
    const ada = await signUp();
    const bob = await signUp("Bob");
    expect((await bob.api.del(`/v1/devices/${ada.deviceId}`)).status).toBe(404);
  });
});

describe("desktop sign-in and 2FA (CL-4)", () => {
  it("approves without a check when 2FA is off, and emails the account either way", async () => {
    const bo = await signUp("Bo", { passkey: false });
    const { desktop, res } = await startDesktop("Raptr on bos-mac");
    const ok = await bo.api.post("/v1/device/approve", { user_code: res.body.user_code });
    expect(ok.status).toBe(200);
    await rewindPoll(res.body.user_code);
    const from = sent.length;
    const done = await desktop.post("/v1/device/token", { device_code: res.body.device_code });
    expect(done.status).toBe(200);
    // Sent after the answer (waitUntil).
    await vi.waitFor(() =>
      expect(
        sent.slice(from).filter((m) => m.to === bo.email && m.type === "security_notice"),
      ).toHaveLength(1),
    );
    const notice = sent.slice(from).find((m) => m.to === bo.email);
    // "bos-mac" isn't a domain: the name goes in. One that reads as a link wouldn't.
    expect(notice?.text).toContain('A desktop app ("Raptr on bos-mac") signed in');
  });

  it("takes a recovery code, and leaves out a name that reads as a link", async () => {
    const ada = await signUp();
    const { desktop, res } = await startDesktop("Raptr on evil.example.com");
    const wrong = await ada.api.post("/v1/device/approve", {
      user_code: res.body.user_code,
      code: "000000",
    });
    expect(wrong.body.error).toBe("wrong_code");
    // Declining never needs a check; a recovery code works for approving.
    const ok = await ada.api.post("/v1/device/approve", {
      user_code: res.body.user_code,
      code: ada.recoveryCodes[0],
    });
    expect(ok.status).toBe(200);
    await rewindPoll(res.body.user_code);
    const from = sent.length;
    expect(
      (await desktop.post("/v1/device/token", { device_code: res.body.device_code })).status,
    ).toBe(200);
    await vi.waitFor(() =>
      expect(sent.slice(from).some((m) => m.to === ada.email && m.type === "security_notice")).toBe(
        true,
      ),
    );
    const notice = sent.slice(from).find((m) => m.to === ada.email && m.type === "security_notice");
    expect(notice?.text).toContain("A desktop app signed in");
    expect(notice?.text).not.toContain("evil.example.com");
  });

  it("cleans the name a desktop sends instead of refusing it", async () => {
    const { res } = await startDesktop("Raptr on \u202emy-pc\u0007");
    expect(res.status).toBe(200);
    const row = await env.DB.prepare("SELECT name FROM device_codes WHERE user_code = ?")
      .bind(res.body.user_code.replace("-", ""))
      .first<{ name: string }>();
    expect(row?.name).toBe("Raptr on my-pc");
    const blank = await startDesktop("\u200b\u200b");
    const row2 = await env.DB.prepare("SELECT name FROM device_codes WHERE user_code = ?")
      .bind(blank.res.body.user_code.replace("-", ""))
      .first<{ name: string }>();
    expect(row2?.name).toBe("Raptr desktop");
  });
});
