// The made-up Cloud keeps up with Raptr Cloud's hardening: invite tokens out of paths, API
// tokens that expire in 90 days and go with their maker, a fresh check to approve a
// desktop, 32 KB pictures, and the name and role checks on machines and passkeys.
import { describe, expect, it } from "vitest";
import type { CloudApiTokenCreated, CloudInviteCreated, CloudServiceAccount } from "../src/cloud";
import { FAKE_CLOUD_CODES, FAKE_TEAM, FakeCloud } from "../src/fake";
import { newApiTokenKey } from "../src/link/e2e";

const signedIn = () => new FakeCloud({ signedIn: true, speed: 0 });

describe("the fake Cloud's invites", () => {
  it("puts the token in the fragment and takes it in bodies (old paths still work)", async () => {
    const cloud = signedIn();
    const org = await cloud.request<{ id: string }>("POST", "/v1/orgs", { name: "Crew" });
    const inv = await cloud.request<CloudInviteCreated>("POST", `/v1/orgs/${org.id}/invites`, {
      role: "viewer",
    });
    expect(inv.url).toBe(`https://cloud.raptr.dev/invite#token=${inv.token}`);
    const out = new FakeCloud({ speed: 0 });
    const preview = await out.request<{ org: { name: string } }>("POST", "/v1/invites/lookup", {
      token: FAKE_TEAM.invite,
    });
    expect(preview.org.name).toBe("Bea's SMP");
    expect(await out.request("GET", `/v1/invites/${FAKE_TEAM.invite}`)).toEqual(preview);
    await expect(
      cloud.request("POST", "/v1/invites/lookup", { token: "nope" }),
    ).rejects.toMatchObject({ code: "invalid_invite" });
    const joined = await cloud.request<{ role: string }>("POST", "/v1/invites/accept", {
      token: FAKE_TEAM.invite,
    });
    expect(joined.role).toBe("operator");
  });
});

describe("the fake Cloud's API tokens", () => {
  it("expire in 90 days unless asked, say who made them, and go when Ada leaves", async () => {
    const cloud = signedIn();
    await cloud.request("POST", "/v1/invites/accept", { token: FAKE_TEAM.invite });
    // Ada becomes an admin of Bea's org (the fake's test hook), then makes a token there.
    cloud.actAs("admin");
    const sa = await cloud.request<CloudServiceAccount>(
      "POST",
      `/v1/orgs/${FAKE_TEAM.org}/service-accounts`,
      { name: "CI", role: "viewer" },
    );
    const key = await newApiTokenKey();
    const make = (body: object) =>
      cloud.request<CloudApiTokenCreated>("POST", `/v1/service-accounts/${sa.id}/tokens`, {
        public_key: key.publicKey,
        ...body,
      });
    const t = Math.floor(Date.now() / 1000);
    const plain = await make({});
    expect(Math.abs((plain.expires_at ?? 0) - (t + 90 * 86_400))).toBeLessThan(5);
    expect(plain).toMatchObject({ created_by: "usr_fakeada", created_by_name: "Ada" });
    expect((await make({ expires_in_days: null })).expires_at).toBeNull();
    await expect(make({ expires_in_days: 0 })).rejects.toMatchObject({ code: "bad_request" });
    await expect(make({ name: "see evil.example.com" })).rejects.toMatchObject({
      code: "bad_request",
    });
    const list = () =>
      cloud.request<CloudServiceAccount[]>("GET", `/v1/orgs/${FAKE_TEAM.org}/service-accounts`);
    expect((await list())[0]?.tokens).toHaveLength(2);
    // Ada leaves: the tokens she made stop (Bea, an owner, would see an empty list).
    await cloud.request("DELETE", `/v1/orgs/${FAKE_TEAM.org}/members/usr_fakeada`);
    cloud.actAs("owner");
    expect((await list())[0]?.tokens).toEqual([]);
  });
});

describe("the fake Cloud's desktop approval", () => {
  it("takes a fresh check to approve with 2FA on, and none to decline", async () => {
    const cloud = signedIn();
    await expect(
      cloud.request("POST", "/v1/device/approve", { user_code: FAKE_CLOUD_CODES.device }),
    ).rejects.toMatchObject({ code: "second_factor_required" });
    const ok = await cloud.request<{ approved: boolean }>("POST", "/v1/device/approve", {
      user_code: FAKE_CLOUD_CODES.device,
      code: FAKE_CLOUD_CODES.totp,
    });
    expect(ok.approved).toBe(true);
    const other = signedIn();
    const no = await other.request<{ approved: boolean }>("POST", "/v1/device/approve", {
      user_code: FAKE_CLOUD_CODES.device,
      deny: true,
    });
    expect(no.approved).toBe(false);
  });
});

describe("the fake Cloud's limits and names", () => {
  it("caps pictures at 32 KB", async () => {
    const cloud = signedIn();
    await expect(
      cloud.upload("PUT", "/v1/me/avatar", new Blob([new Uint8Array(33 * 1024)]), "image/webp"),
    ).rejects.toMatchObject({ code: "payload_too_large" });
  });

  it("checks machine and passkey names, and who may rename or unlink", async () => {
    const cloud = signedIn();
    const rename = (name: string) =>
      cloud.request<{ name: string }>("PATCH", "/v1/machines/mch_fakefriendsbox", { name });
    expect((await rename("mc.example.net")).name).toBe("mc.example.net");
    await expect(rename("box​")).rejects.toMatchObject({ code: "bad_request" });
    await expect(
      cloud.request("POST", "/v1/auth/passkeys", { name: "evil.example.com" }),
    ).rejects.toMatchObject({ code: "bad_request" });
    cloud.actAs("operator");
    await expect(rename("mine")).rejects.toMatchObject({ code: "forbidden" });
    await expect(cloud.request("DELETE", "/v1/machines/mch_fakefriendsbox")).rejects.toMatchObject({
      code: "forbidden",
    });
    await expect(cloud.request("DELETE", "/v1/devices/dev_nope")).rejects.toMatchObject({
      code: "not_found",
    });
  });
});
