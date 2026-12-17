// Deleting an account (`DELETE /me`): the typed email and fresh check it needs, the
// organisations that stop it (its only owner, with others in it), and everything that goes
// with it: orgs it's alone in and their machines (tombstoned), memberships, grants,
// invites, devices, sessions, sign-in methods and the picture.
import { env } from "cloudflare:workers";
import { describe, expect, it, vi } from "vitest";
import { Api, pair, proof, signUp, type User } from "./helpers/api.ts";
import { lastEmail } from "./helpers/mailbox.ts";
import { pngBytes } from "./helpers/providers.ts";

const count = async (sql: string, ...binds: unknown[]) =>
  (
    await env.DB.prepare(sql)
      .bind(...binds)
      .first<{ n: number }>()
  )?.n ?? 0;

async function joinOrg(by: User, orgId: string, role: string, name = "Bob"): Promise<User> {
  const inv = await by.api.post(`/v1/orgs/${orgId}/invites`, { role });
  const user = await signUp(name);
  const acc = await user.api.post(`/v1/invites/${inv.body.token}/accept`);
  if (acc.status !== 200) throw new Error(JSON.stringify(acc.body));
  return user;
}

const deleteMe = async (user: User, body: Record<string, unknown> = {}) =>
  user.api.del("/v1/me", { email: user.email, ...(await proof(user)), ...body });

describe("deleting an account", () => {
  it("needs the account's email typed again, and a fresh check with 2FA on", async () => {
    const ada = await signUp("Ada");
    for (const email of [undefined, "", "someone@example.com", 42]) {
      const r = await ada.api.del("/v1/me", { email, ...(await proof(ada)) });
      expect(r.status).toBe(400);
      expect(r.body.error).toBe("email_mismatch");
    }
    const bare = await ada.api.del("/v1/me", { email: ada.email });
    expect(bare.status).toBe(403);
    expect(bare.body.error).toBe("second_factor_required");
    // Case and spaces don't matter (it's the same address).
    const ok = await ada.api.del("/v1/me", {
      email: ` ${ada.email.toUpperCase()} `,
      ...(await proof(ada)),
    });
    expect(ok.status).toBe(200);
    expect(ok.body).toEqual({ ok: true });
    expect(ok.headers.get("set-cookie")).toMatch(/__Host-raptr_session=;/);
  });

  it("works without 2FA from the email alone, and not for others or signed out", async () => {
    const bob = await signUp("Bob", { passkey: false });
    expect((await new Api().del("/v1/me", { email: bob.email })).status).toBe(401);
    expect(
      (await bob.api.req("DELETE", "/v1/me", { email: bob.email }, { "x-raptr": "0" })).status,
    ).toBe(403);
    expect((await bob.api.del("/v1/me", { email: bob.email })).status).toBe(200);
    expect((await bob.api.get("/v1/me")).status).toBe(401);
  });

  it("is refused while it's the only owner of an org with others in it", async () => {
    const olive = await signUp("Olive");
    const org = (await olive.api.post("/v1/orgs", { name: "Crew & Co" })).body.id;
    const bob = await joinOrg(olive, org, "admin");
    const r = await deleteMe(olive);
    expect(r.status).toBe(409);
    expect(r.body.error).toBe("sole_owner");
    expect(r.body.message).toContain('"Crew & Co"');
    expect((await olive.api.get("/v1/me")).status).toBe(200);
    // Bob made owner: now Olive can go, and Bob keeps the org.
    expect(
      (await olive.api.patch(`/v1/orgs/${org}/members/${bob.userId}`, { role: "owner" })).status,
    ).toBe(200);
    expect((await deleteMe(olive)).status).toBe(200);
    const members = await bob.api.get(`/v1/orgs/${org}/members`);
    expect(members.body.map((m: { user_id: string }) => m.user_id)).toEqual([bob.userId]);
    const log = await bob.api.get(`/v1/orgs/${org}/audit`);
    expect(log.body[0]).toMatchObject({ action: "member_left", detail: "Account deleted (owner)" });
  });

  it("takes everything of the account with it", async () => {
    const ada = await signUp("Ada");
    await ada.api.send("PUT", "/v1/me/avatar", pngBytes(), { "content-type": "image/png" });
    const me = (await ada.api.get("/v1/me")).body;
    const personal = me.org.id as string;
    const box = await pair(ada, "ada's box");
    // An org only Ada is in, with a machine; and a team she's in with a grant there.
    const solo = (await ada.api.post("/v1/orgs", { name: "Solo" })).body.id as string;
    const soloBox = await pair(ada, "solo box", solo);
    const olive = await signUp("Olive");
    const team = (await olive.api.post("/v1/orgs", { name: "Team" })).body.id as string;
    const teamBox = await pair(olive, "team box", team);
    const inv = await olive.api.post(`/v1/orgs/${team}/invites`, { role: "admin" });
    await ada.api.post(`/v1/invites/${inv.body.token}/accept`);
    await olive.api.put(`/v1/orgs/${team}/grants`, {
      user_id: ada.userId,
      machine_id: teamBox.id,
      grants: [{ target: "machine", permissions: ["status"] }],
    });
    // An invite Ada made in the team.
    await ada.api.post(`/v1/orgs/${team}/invites`, { role: "viewer" });
    // A desktop signed in to Ada (a device token).
    const desktop = new Api();
    desktop.origin = undefined;
    const code = await desktop.post("/v1/device/code", { name: "Desktop" });
    await ada.api.post("/v1/device/approve", {
      user_code: code.body.user_code,
      ...(await proof(ada)),
    });
    const token = await desktop.post("/v1/device/token", { device_code: code.body.device_code });
    desktop.bearer = token.body.token;
    expect((await desktop.get("/v1/me")).status).toBe(200);

    expect((await deleteMe(ada)).status).toBe(200);

    expect((await ada.api.get("/v1/me")).status).toBe(401);
    expect((await desktop.get("/v1/me")).status).toBe(401);
    for (const table of [
      "users WHERE id = ?1",
      "devices WHERE user_id = ?1",
      "sessions WHERE user_id = ?1",
      "passkeys WHERE user_id = ?1",
      "recovery_codes WHERE user_id = ?1",
      "identities WHERE user_id = ?1",
      "user_avatars WHERE user_id = ?1",
      "org_members WHERE user_id = ?1",
      "grants WHERE user_id = ?1",
      "invites WHERE created_by = ?1",
      "challenges WHERE user_id = ?1",
    ])
      expect(await count(`SELECT COUNT(*) AS n FROM ${table}`, ada.userId), table).toBe(0);
    expect(await count("SELECT COUNT(*) AS n FROM orgs WHERE id IN (?, ?)", personal, solo)).toBe(
      0,
    );
    // Her machines are nameless tombstones; the team's is untouched.
    for (const m of [box, soloBox]) {
      const row = await env.DB.prepare(
        "SELECT org_id, name, unlinked_at, created_by FROM machines WHERE id = ?",
      )
        .bind(m.id)
        .first();
      expect(row).toEqual({
        org_id: null,
        name: "",
        unlinked_at: expect.any(Number),
        created_by: null,
      });
    }
    const kept = await env.DB.prepare("SELECT org_id, unlinked_at FROM machines WHERE id = ?")
      .bind(teamBox.id)
      .first();
    expect(kept).toEqual({ org_id: team, unlinked_at: null });
    expect((await olive.api.get(`/v1/orgs/${team}/members`)).body).toHaveLength(1);
    // The audit keeps the bare event, and the address hears about it.
    expect(
      await count(
        "SELECT COUNT(*) AS n FROM audit WHERE user_id = ? AND action = 'account_deleted'",
        ada.userId,
      ),
    ).toBe(1);
    // Sent after the answer.
    await vi.waitFor(() => expect(lastEmail(ada.email).type).toBe("account_deleted"));
    const bye = lastEmail(ada.email);
    expect(bye.subject).toBe("Your Raptr Cloud account was deleted");

    // The address is free for a new account.
    const api = new Api();
    await api.post("/v1/auth/email/start", { email: ada.email });
    const { lastLink } = await import("./helpers/mailbox.ts");
    const again = await api.post("/v1/auth/email/verify", { token: lastLink(ada.email).token });
    expect(again.status).toBe(200);
    expect(again.body.user_id).not.toBe(ada.userId);
  });

  it("deletes a personal org with others in it, without asking", async () => {
    const ada = await signUp("Ada");
    const personal = (await ada.api.get("/v1/me")).body.org.id;
    const bob = await joinOrg(ada, personal, "viewer");
    expect((await deleteMe(ada)).status).toBe(200);
    expect((await bob.api.get("/v1/orgs")).body.map((o: { id: string }) => o.id)).not.toContain(
      personal,
    );
  });

  it("leaves an org an owner when its two owners delete at once (review L1)", async () => {
    const a = await signUp("Ann");
    const org = (await a.api.post("/v1/orgs", { name: "Crew" })).body.id;
    const b = await joinOrg(a, org, "owner", "Ben");
    await joinOrg(a, org, "viewer", "Max");
    const [ra, rb] = await Promise.all([deleteMe(a), deleteMe(b)]);
    expect([ra.status, rb.status].sort()).toEqual([200, 409]);
    const loser = ra.status === 409 ? ra : rb;
    expect(loser.body.error).toBe("sole_owner");
    expect(
      await count("SELECT COUNT(*) AS n FROM org_members WHERE org_id = ? AND role = 'owner'", org),
    ).toBe(1);
    // The one refused is untouched.
    const kept = ra.status === 409 ? a : b;
    expect((await kept.api.get("/v1/me")).status).toBe(200);
  });

  it("fails closed when someone joins its solo org in the meantime (review L1)", async () => {
    const ada = await signUp("Ada");
    const solo = (await ada.api.post("/v1/orgs", { name: "Solo" })).body.id;
    // Bob joins between the check and the deletion: right before the batch runs.
    const bob = await signUp("Bob");
    const body = { email: ada.email, ...(await proof(ada)) };
    const batch = env.DB.batch.bind(env.DB);
    const spy = vi.spyOn(env.DB, "batch").mockImplementationOnce(async (statements) => {
      await env.DB.prepare(
        "INSERT INTO org_members (org_id, user_id, role, created_at) VALUES (?, ?, 'viewer', 0)",
      )
        .bind(solo, bob.userId)
        .run();
      return batch(statements);
    });
    let r: Awaited<ReturnType<typeof deleteMe>>;
    try {
      r = await ada.api.del("/v1/me", body);
    } finally {
      spy.mockRestore();
    }
    expect(r.status).toBe(409);
    expect(r.body.error).toBe("sole_owner");
    // Nothing was deleted: the org, Bob's place in it, and Ada.
    expect(await count("SELECT COUNT(*) AS n FROM orgs WHERE id = ?", solo)).toBe(1);
    expect(await count("SELECT COUNT(*) AS n FROM org_members WHERE org_id = ?", solo)).toBe(2);
    expect((await ada.api.get("/v1/me")).status).toBe(200);
  });

  it("finishes, closes sessions it can and says goodbye even if a relay fails (review L2)", async () => {
    const ada = await signUp("Ada");
    await pair(ada, "box");
    const olive = await signUp("Olive");
    const team = (await olive.api.post("/v1/orgs", { name: "Team" })).body.id;
    await pair(olive, "team box", team);
    const inv = await olive.api.post(`/v1/orgs/${team}/invites`, { role: "viewer" });
    await ada.api.post(`/v1/invites/${inv.body.token}/accept`);
    const calls: string[] = [];
    const get = vi.spyOn(env.MACHINE, "get").mockImplementation(
      () =>
        ({
          fetch: async (url: string) => {
            calls.push(new URL(url).pathname);
            throw new Error("relay down");
          },
        }) as never,
    );
    const logged = vi.spyOn(console, "error").mockImplementation(() => {});
    try {
      const r = await deleteMe(ada);
      expect(r.status).toBe(200);
      expect(r.headers.get("set-cookie")).toMatch(/__Host-raptr_session=;/);
    } finally {
      get.mockRestore();
      logged.mockRestore();
    }
    // Both the unlink and the revoke were tried, though the first failed.
    expect(calls.sort()).toEqual(["/revoke-user", "/unlink"]);
    // The goodbye goes after the answer.
    await vi.waitFor(() => expect(lastEmail(ada.email).type).toBe("account_deleted"));
    expect(await count("SELECT COUNT(*) AS n FROM users WHERE id = ?", ada.userId)).toBe(0);
  });
});
