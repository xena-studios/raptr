// The made-up Cloud's profile and account endpoints, as the app uses them (the contract
// Raptr Cloud implements): a display name, a picture uploaded or copied from a provider,
// people's pictures in team lists, and deleting the account.
import { describe, expect, it } from "vitest";
import type { CloudMe, CloudMember } from "../src/cloud";
import { FAKE_TEAM, FakeCloud } from "../src/fake";

const me = (c: FakeCloud) => c.request<CloudMe>("GET", "/v1/me");

describe("the fake Cloud's profile", () => {
  it("renames, refusing empty, long and control-character names", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    await expect(cloud.request("PATCH", "/v1/me", { name: "  " })).rejects.toMatchObject({
      code: "bad_request",
    });
    await expect(cloud.request("PATCH", "/v1/me", { name: "x".repeat(61) })).rejects.toMatchObject({
      code: "bad_request",
    });
    await expect(cloud.request("PATCH", "/v1/me", { name: "a\u0007b" })).rejects.toMatchObject({
      code: "bad_request",
    });
    await expect(
      cloud.request("PATCH", "/v1/me", { name: "raptr-support.com" }),
    ).rejects.toMatchObject({ message: "Your name can't be a web address or a domain." });
    await cloud.request("PATCH", "/v1/me", { name: "  Ada Lovelace " });
    expect((await me(cloud)).user.name).toBe("Ada Lovelace");
  });

  it("takes a picture's bytes, shows it in member lists, and removes it", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    expect((await me(cloud)).user.avatar_url).toBeNull();
    const bytes = new Blob([new Uint8Array([0x52, 0x49, 0x46, 0x46])], { type: "image/webp" });
    await expect(cloud.upload("PUT", "/v1/me/avatar", bytes, "image/gif")).rejects.toMatchObject({
      code: "unsupported_media_type",
    });
    await expect(
      cloud.upload("PUT", "/v1/me/avatar", new Blob([new Uint8Array(201 * 1024)]), "image/png"),
    ).rejects.toMatchObject({ code: "payload_too_large" });
    const r = await cloud.upload<{ avatar_url: string }>(
      "PUT",
      "/v1/me/avatar",
      bytes,
      "image/webp",
    );
    expect(r.avatar_url).toMatch(/^data:image\/webp;base64,/);
    expect((await me(cloud)).user.avatar_url).toBe(r.avatar_url);
    const members = await cloud.request<CloudMember[]>("GET", "/v1/orgs/org_fakeada/members");
    expect(members.find((m) => m.you)?.avatar_url).toBe(r.avatar_url);
    await cloud.request("DELETE", "/v1/me/avatar");
    expect((await me(cloud)).user.avatar_url).toBeNull();
  });

  it("copies a connected provider's picture, and only a connected one's", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    await expect(
      cloud.request("POST", "/v1/me/avatar/from-provider", { provider: "github" }),
    ).rejects.toMatchObject({ code: "no_avatar" });
    await cloud.request("POST", "/v1/auth/oauth/github/start", { intent: "link", passkey: {} });
    const linked = (await me(cloud)).identities.find((i) => i.provider === "github");
    expect(linked?.avatar_url).toMatch(/^https:\/\/avatars\.githubusercontent\.com\//);
    const r = await cloud.request<{ avatar_url: string }>("POST", "/v1/me/avatar/from-provider", {
      provider: "github",
    });
    expect(r.avatar_url).toMatch(/^data:image\/svg\+xml,/);
  });

  it("deletes the account after its email and a second factor, unless it alone owns a team", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    await expect(
      cloud.request("DELETE", "/v1/me", { email: "someone@else.example", passkey: {} }),
    ).rejects.toMatchObject({ code: "email_mismatch" });
    await expect(
      cloud.request("DELETE", "/v1/me", { email: "ada@example.com" }),
    ).rejects.toMatchObject({ code: "second_factor_required" });
    cloud.teams.actAs("mch_fakefriendsbox", "owner");
    await cloud.request("PATCH", `/v1/orgs/${FAKE_TEAM.org}/members/usr_fakebea`, {
      role: "admin",
    });
    await expect(
      cloud.request("DELETE", "/v1/me", { email: "ADA@example.com", passkey: {} }),
    ).rejects.toMatchObject({ code: "sole_owner" });
    await cloud.request("PATCH", `/v1/orgs/${FAKE_TEAM.org}/members/usr_fakebea`, {
      role: "owner",
    });
    await cloud.request("DELETE", "/v1/me", { email: "ADA@example.com", passkey: {} });
    await expect(me(cloud)).rejects.toMatchObject({ status: 401 });
  });
});
