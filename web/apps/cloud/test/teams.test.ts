// Teams: orgs, members and roles, invites, grants and the perms they put in link tokens,
// transfers, service accounts and API tokens, the audit log, and the escalations that
// must fail.
import { env } from "cloudflare:workers";
import {
  b64url,
  fromB64url,
  importP256Private,
  importPublicKey,
  newApiTokenKey,
} from "@raptr/protocol/link";
import { describe, expect, it, vi } from "vitest";
import { verifyLinkToken } from "../src/link/token.ts";
import {
  Api,
  type Machine,
  mustOpen,
  nowSec,
  openSocket,
  pair,
  proof,
  signUp,
  type User,
} from "./helpers/api.ts";
import { connectEngine, openE2ESession } from "./helpers/engine.ts";
import vectors from "./vectors/e2e.json";

const cloudKey = () => importPublicKey(vectors.tokens.cloud_key.public);

async function newOrg(owner: User, name = "SMP staff"): Promise<string> {
  const res = await owner.api.post("/v1/orgs", { name });
  if (res.status !== 200) throw new Error(`orgs: ${JSON.stringify(res.body)}`);
  return res.body.id;
}

type GrantIn = { machine_id: string; target: string; permissions: string[] };

/** A new account that joins `orgId` through an invite from `by`. */
async function join(
  by: User,
  orgId: string,
  role: string,
  grants?: GrantIn[],
  name = "Bob",
): Promise<User> {
  const inv = await by.api.post(`/v1/orgs/${orgId}/invites`, { role, grants });
  if (inv.status !== 200) throw new Error(`invite: ${JSON.stringify(inv.body)}`);
  const user = await signUp(name);
  const acc = await user.api.post("/v1/invites/accept", { token: inv.body.token });
  if (acc.status !== 200) throw new Error(`accept: ${JSON.stringify(acc.body)}`);
  return user;
}

/** A team: an owner, an org with a machine in it, and its engine connected. */
async function team() {
  const owner = await signUp("Olive");
  const orgId = await newOrg(owner);
  const machine = await pair(owner, "prod box", orgId);
  return { owner, orgId, machine };
}

async function perms(user: User | { api: Api }, machine: Machine) {
  const res = await user.api.post(`/v1/machines/${machine.id}/token`);
  if (res.status !== 200) return { status: res.status, body: res.body };
  const v = await verifyLinkToken(res.body.token, {
    publicKey: await cloudKey(),
    iss: "https://cloud.raptr.dev",
    aud: machine.id,
    now: nowSec(),
  });
  if (!v.ok) throw new Error(v.error);
  return { status: 200, claims: v.claims };
}

/** Cloud's now, give or take the test's own seconds. */
const nearNow = () =>
  expect.toSatisfy((at: unknown) => typeof at === "number" && Math.abs(at - nowSec()) <= 5);

async function auditActions(orgId: string): Promise<string[]> {
  const rows = await env.DB.prepare("SELECT action FROM audit WHERE org_id = ? ORDER BY id")
    .bind(orgId)
    .all<{ action: string }>();
  return rows.results.map((r) => r.action);
}

describe("orgs", () => {
  it("lists the personal org, creates, renames and deletes a team org", async () => {
    const ada = await signUp("Ada");
    const list = await ada.api.get("/v1/orgs");
    expect(list.body).toEqual([
      expect.objectContaining({
        name: "Ada",
        personal: true,
        role: "owner",
        members: 1,
        machines: 0,
        invites: 0,
      }),
    ]);
    const created = await ada.api.post("/v1/orgs", { name: "  SMP staff " });
    expect(created.status).toBe(200);
    expect(created.body).toMatchObject({
      name: "SMP staff",
      personal: false,
      role: "owner",
      members: 1,
    });
    const id = created.body.id;
    expect((await ada.api.patch(`/v1/orgs/${id}`, { name: "Staff" })).body.name).toBe("Staff");
    expect((await ada.api.get("/v1/orgs")).body.map((o: { name: string }) => o.name)).toEqual([
      "Ada",
      "Staff",
    ]);
    expect((await ada.api.post("/v1/orgs", { name: "" })).status).toBe(400);
    expect((await ada.api.del(`/v1/orgs/${id}`)).body).toEqual({ ok: true });
    expect((await ada.api.get("/v1/orgs")).body).toHaveLength(1);
    expect(await auditActions(id)).toEqual(["org_created", "org_renamed", "org_deleted"]);
  });

  it("won't delete a personal org, an org with machines, or let an admin delete", async () => {
    const { owner, orgId, machine } = await team();
    const personal = (await owner.api.get("/v1/orgs")).body[0];
    expect((await owner.api.del(`/v1/orgs/${personal.id}`)).status).toBe(403);
    const full = await owner.api.del(`/v1/orgs/${orgId}`);
    expect(full.status).toBe(409);
    expect(full.body.error).toBe("org_not_empty");
    const admin = await join(owner, orgId, "admin");
    expect((await admin.api.del(`/v1/orgs/${orgId}`)).status).toBe(403);
    expect((await admin.api.patch(`/v1/orgs/${orgId}`, { name: "Ours" })).status).toBe(200);
    // Unlinked machines don't count, and their tombstones survive the org.
    await owner.api.del(`/v1/machines/${machine.id}`);
    expect((await owner.api.del(`/v1/orgs/${orgId}`)).status).toBe(200);
    const tomb = await env.DB.prepare("SELECT org_id, unlinked_at FROM machines WHERE id = ?")
      .bind(machine.id)
      .first<{ org_id: string | null; unlinked_at: number | null }>();
    expect(tomb?.org_id).toBeNull();
    expect(tomb?.unlinked_at).toEqual(expect.any(Number));
  });

  it("is 404 for anyone outside the org, and 403 for members who can't manage", async () => {
    const { owner, orgId } = await team();
    const eve = await signUp("Eve");
    for (const res of [
      await eve.api.get(`/v1/orgs/${orgId}/members`),
      await eve.api.patch(`/v1/orgs/${orgId}`, { name: "mine" }),
      await eve.api.del(`/v1/orgs/${orgId}`),
      await eve.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" }),
      await eve.api.get(`/v1/orgs/${orgId}/grants`),
      await eve.api.get(`/v1/orgs/${orgId}/audit`),
      await eve.api.get(`/v1/orgs/${orgId}/service-accounts`),
      await eve.api.del(`/v1/orgs/${orgId}/members/${owner.userId}`),
    ]) {
      expect(res.status).toBe(404);
    }
    const viewer = await join(owner, orgId, "viewer");
    for (const role of ["operator", "viewer", "guest"]) {
      const m = await join(owner, orgId, role, undefined, role);
      expect((await m.api.patch(`/v1/orgs/${orgId}`, { name: "x" })).status).toBe(403);
      expect((await m.api.get(`/v1/orgs/${orgId}/grants`)).status).toBe(403);
      expect((await m.api.get(`/v1/orgs/${orgId}/audit`)).status).toBe(403);
      expect((await m.api.get(`/v1/orgs/${orgId}/service-accounts`)).status).toBe(403);
      expect((await m.api.get(`/v1/orgs/${orgId}/invites`)).status).toBe(403);
      expect((await m.api.del(`/v1/orgs/${orgId}/members/${viewer.userId}`)).status).toBe(403);
      // Any member sees the members and the org (without the pending invites).
      expect((await m.api.get(`/v1/orgs/${orgId}/members`)).status).toBe(200);
    }
    await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" });
    const seen = (await viewer.api.get("/v1/orgs")).body.find(
      (o: { id: string }) => o.id === orgId,
    );
    expect(seen).toMatchObject({ role: "viewer", invites: 0, members: 5 });
    const own = (await owner.api.get("/v1/orgs")).body.find((o: { id: string }) => o.id === orgId);
    expect(own.invites).toBe(1);
  });
});

describe("invites", () => {
  it("creates a link, previews it without signing in, and accepts it once", async () => {
    const { owner, orgId, machine } = await team();
    const inv = await owner.api.post(`/v1/orgs/${orgId}/invites`, {
      role: "guest",
      grants: [{ machine_id: machine.id, target: "server:smp", permissions: ["console.read"] }],
    });
    expect(inv.status).toBe(200);
    // The token rides in the fragment, never a path (CL-13).
    expect(inv.body.url).toBe(`https://cloud.raptr.dev/invite#token=${inv.body.token}`);
    expect(inv.body.expires_at - nowSec()).toBeGreaterThan(7 * 86400 - 10);
    const stored = await env.DB.prepare("SELECT token_hash FROM invites WHERE id = ?")
      .bind(inv.body.id)
      .first<{ token_hash: string }>();
    expect(stored?.token_hash).not.toBe(inv.body.token);

    const list = await owner.api.get(`/v1/orgs/${orgId}/invites`);
    expect(list.body).toEqual([
      expect.objectContaining({
        id: inv.body.id,
        role: "guest",
        created_by_name: "Olive",
        grants: [{ machine_id: machine.id, target: "server:smp", permissions: ["console.read"] }],
      }),
    ]);

    const preview = await new Api().post("/v1/invites/lookup", { token: inv.body.token });
    expect(preview.body).toEqual({
      org: { id: orgId, name: "SMP staff" },
      role: "guest",
      inviter: { name: "Olive", avatar_url: null },
      expires_at: inv.body.expires_at,
    });
    // Links from before (the token in the path) still work.
    expect((await new Api().get(`/v1/invites/${inv.body.token}`)).body).toEqual(preview.body);
    expect((await new Api().post("/v1/invites/lookup", { token: "nope" })).body.error).toBe(
      "invalid_invite",
    );

    const bob = await signUp("Bob");
    const acc = await bob.api.post("/v1/invites/accept", { token: inv.body.token });
    expect(acc.body).toEqual({ org: { id: orgId, name: "SMP staff" }, role: "guest" });
    // Both may have joined within the same second: don't rely on the order.
    const members = await bob.api.get(`/v1/orgs/${orgId}/members`);
    expect(members.body).toHaveLength(2);
    expect(members.body).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ name: "Olive", role: "owner", you: false }),
        expect.objectContaining({ user_id: bob.userId, name: "Bob", role: "guest", you: true }),
      ]),
    );
    expect((await owner.api.get(`/v1/orgs/${orgId}/grants`)).body).toEqual([
      {
        user_id: bob.userId,
        machine_id: machine.id,
        target: "server:smp",
        permissions: ["console.read"],
      },
    ]);

    // Used: gone for everyone, including a second account.
    const carol = await signUp("Carol");
    const again = await carol.api.post(`/v1/invites/${inv.body.token}/accept`);
    expect(again.status).toBe(404);
    expect(again.body.error).toBe("invalid_invite");
    expect((await new Api().get(`/v1/invites/${inv.body.token}`)).status).toBe(404);
    expect(await auditActions(orgId)).toEqual(
      expect.arrayContaining(["invite_created", "invite_accepted"]),
    );
  });

  it("refuses expired, revoked and unknown invites, and existing members", async () => {
    const { owner, orgId } = await team();
    const bob = await signUp("Bob");
    const expired = await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" });
    await env.DB.prepare("UPDATE invites SET expires_at = ? WHERE id = ?")
      .bind(nowSec() - 1, expired.body.id)
      .run();
    expect((await bob.api.post(`/v1/invites/${expired.body.token}/accept`)).body.error).toBe(
      "invalid_invite",
    );
    const revoked = await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" });
    expect((await owner.api.del(`/v1/orgs/${orgId}/invites/${revoked.body.id}`)).body).toEqual({
      ok: true,
    });
    expect((await owner.api.del(`/v1/orgs/${orgId}/invites/${revoked.body.id}`)).status).toBe(404);
    expect((await bob.api.post(`/v1/invites/${revoked.body.token}/accept`)).status).toBe(404);
    expect((await bob.api.post("/v1/invites/nope/accept")).status).toBe(404);

    const mine = await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" });
    const dup = await owner.api.post(`/v1/invites/${mine.body.token}/accept`);
    expect(dup.status).toBe(409);
    expect(dup.body.error).toBe("already_member");
    // Not used up by that.
    expect((await bob.api.post(`/v1/invites/${mine.body.token}/accept`)).status).toBe(200);
    // Accepting needs an account.
    const other = await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" });
    expect((await new Api().post(`/v1/invites/${other.body.token}/accept`)).status).toBe(401);
  });

  it("checks who may invite whom, and what", async () => {
    const { owner, orgId, machine } = await team();
    const viewer = await join(owner, orgId, "viewer");
    const operator = await join(owner, orgId, "operator", undefined, "Opal");
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    // A viewer (or operator) creating invites.
    expect((await viewer.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" })).status).toBe(
      403,
    );
    expect((await operator.api.post(`/v1/orgs/${orgId}/invites`, { role: "guest" })).status).toBe(
      403,
    );
    // Only owners invite owners.
    expect((await admin.api.post(`/v1/orgs/${orgId}/invites`, { role: "owner" })).status).toBe(403);
    expect((await admin.api.post(`/v1/orgs/${orgId}/invites`, { role: "admin" })).status).toBe(200);
    expect((await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "owner" })).status).toBe(200);
    // Bad roles and grants.
    expect((await owner.api.post(`/v1/orgs/${orgId}/invites`, { role: "god" })).status).toBe(400);
    const adminGrant = await owner.api.post(`/v1/orgs/${orgId}/invites`, {
      role: "guest",
      grants: [{ machine_id: machine.id, target: "machine", permissions: ["admin"] }],
    });
    expect(adminGrant.status).toBe(400);
    const elsewhere = await pair(await signUp("Eve"));
    const foreign = await owner.api.post(`/v1/orgs/${orgId}/invites`, {
      role: "guest",
      grants: [{ machine_id: elsewhere.id, target: "machine", permissions: ["status"] }],
    });
    expect(foreign.status).toBe(404);
  });

  it("drops an inviter's invites when they leave or lose the role to give them", async () => {
    const { owner, orgId } = await team();
    const pending = async () =>
      (await owner.api.get(`/v1/orgs/${orgId}/invites`)).body.map(
        (i: { role: string; created_by_name: string }) => `${i.created_by_name}:${i.role}`,
      );
    const invite = async (by: User, role: string) => {
      const res = await by.api.post(`/v1/orgs/${orgId}/invites`, { role });
      expect(res.status).toBe(200);
      return res.body.token as string;
    };
    const accept = async (token: string) =>
      (await (await signUp("Newbie")).api.post(`/v1/invites/${token}/accept`)).body;

    // An admin demoted to operator: all their invites go.
    const adam = await join(owner, orgId, "admin", undefined, "Adam");
    const fromAdam = await invite(adam, "viewer");
    await owner.api.patch(`/v1/orgs/${orgId}/members/${adam.userId}`, { role: "operator" });
    expect(await pending()).toEqual([]);
    expect((await accept(fromAdam)).error).toBe("invalid_invite");

    // An owner demoted to admin: only their owner invites go.
    const otto = await join(owner, orgId, "owner", undefined, "Otto");
    const ownerInvite = await invite(otto, "owner");
    const adminInvite = await invite(otto, "admin");
    await owner.api.patch(`/v1/orgs/${orgId}/members/${otto.userId}`, { role: "admin" });
    expect(await pending()).toEqual(["Otto:admin"]);
    expect((await accept(ownerInvite)).error).toBe("invalid_invite");

    // Removed (or leaving): all their invites go.
    await owner.api.del(`/v1/orgs/${orgId}/members/${otto.userId}`);
    expect(await pending()).toEqual([]);
    expect((await accept(adminInvite)).error).toBe("invalid_invite");
    const ada = await join(owner, orgId, "admin", undefined, "Ada");
    const fromAda = await invite(ada, "guest");
    await ada.api.del(`/v1/orgs/${orgId}/members/${ada.userId}`);
    expect((await accept(fromAda)).error).toBe("invalid_invite");
  });

  it("checks on accept that the inviter may still give that role", async () => {
    const { owner, orgId } = await team();
    const otto = await join(owner, orgId, "owner", undefined, "Otto");
    const adam = await join(owner, orgId, "admin", undefined, "Adam");
    const ownerInvite = (await otto.api.post(`/v1/orgs/${orgId}/invites`, { role: "owner" })).body;
    const viewerInvite = (await otto.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" }))
      .body;
    const fromAdam = (await adam.api.post(`/v1/orgs/${orgId}/invites`, { role: "viewer" })).body;
    // Role changes that skipped the clean-up (an older Cloud, a race): accept still checks.
    const setRole = (u: User, role: string) =>
      env.DB.prepare("UPDATE org_members SET role = ? WHERE org_id = ? AND user_id = ?")
        .bind(role, orgId, u.userId)
        .run();
    await setRole(otto, "admin");
    await setRole(adam, "viewer");
    const bob = await signUp("Bob");
    for (const inv of [ownerInvite, fromAdam]) {
      expect((await new Api().get(`/v1/invites/${inv.token}`)).body.error).toBe("invalid_invite");
      const res = await bob.api.post(`/v1/invites/${inv.token}/accept`);
      expect(res.status).toBe(404);
      expect(res.body.error).toBe("invalid_invite");
    }
    // An admin may still give viewer.
    expect((await bob.api.post(`/v1/invites/${viewerInvite.token}/accept`)).body.role).toBe(
      "viewer",
    );
    // And an inviter who's gone entirely.
    const fromOtto = (await otto.api.post(`/v1/orgs/${orgId}/invites`, { role: "guest" })).body;
    await env.DB.prepare("DELETE FROM org_members WHERE org_id = ? AND user_id = ?")
      .bind(orgId, otto.userId)
      .run();
    expect(
      (await (await signUp("Carol")).api.post(`/v1/invites/${fromOtto.token}/accept`)).body.error,
    ).toBe("invalid_invite");
  });

  it("lets a personal org share with friends, but keeps one owner", async () => {
    const ada = await signUp("Ada");
    const personal = (await ada.api.get("/v1/orgs")).body[0].id;
    const friend = await join(ada, personal, "operator", undefined, "Friend");
    expect((await friend.api.get("/v1/orgs")).body.map((o: { id: string }) => o.id)).toContain(
      personal,
    );
    expect((await ada.api.post(`/v1/orgs/${personal}/invites`, { role: "owner" })).status).toBe(
      403,
    );
    expect(
      (await ada.api.patch(`/v1/orgs/${personal}/members/${friend.userId}`, { role: "owner" }))
        .status,
    ).toBe(403);
    // The owner can't leave their own personal org.
    const leave = await ada.api.del(`/v1/orgs/${personal}/members/${ada.userId}`);
    expect(leave.status).toBe(409);
    expect(leave.body.error).toBe("last_owner");
    // The friend can.
    expect((await friend.api.del(`/v1/orgs/${personal}/members/${friend.userId}`)).status).toBe(
      200,
    );
    expect(await auditActions(personal)).toContain("member_left");
  });
});

describe("members and roles", () => {
  it("shows members' emails only to owners and admins", async () => {
    const { owner, orgId } = await team();
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const emails = async (who: User) =>
      (await who.api.get(`/v1/orgs/${orgId}/members`)).body.map(
        (m: { email: string | null }) => m.email,
      );
    await env.DB.prepare("UPDATE users SET email = name || '@example.com' WHERE id IN (?, ?)")
      .bind(owner.userId, admin.userId)
      .run();
    for (const role of ["operator", "viewer", "guest"]) {
      const m = await join(owner, orgId, role, undefined, role);
      expect((await emails(m)).every((e: string | null) => e === null)).toBe(true);
    }
    for (const who of [owner, admin])
      expect(await emails(who)).toEqual(
        expect.arrayContaining(["Olive@example.com", "Adam@example.com"]),
      );
  });

  it("lets owners and admins change roles, within the rules", async () => {
    const { owner, orgId } = await team();
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const operator = await join(owner, orgId, "operator", undefined, "Opal");
    const viewer = await join(owner, orgId, "viewer", undefined, "Vic");
    const role = (who: User, target: User, r: string) =>
      who.api.patch(`/v1/orgs/${orgId}/members/${target.userId}`, { role: r });

    // An operator granting themselves admin.
    expect((await role(operator, operator, "admin")).status).toBe(403);
    expect((await role(viewer, viewer, "operator")).status).toBe(403);
    // An admin promoting someone (or themselves) to owner.
    expect((await role(admin, viewer, "owner")).status).toBe(403);
    expect((await role(admin, admin, "owner")).status).toBe(403);
    // An admin demoting or removing the owner.
    expect((await role(admin, owner, "viewer")).status).toBe(403);
    expect((await admin.api.del(`/v1/orgs/${orgId}/members/${owner.userId}`)).status).toBe(403);
    // But an admin manages everyone else.
    const changed = await role(admin, viewer, "operator");
    expect(changed.body).toMatchObject({ user_id: viewer.userId, role: "operator", you: false });
    expect((await role(owner, viewer, "nope")).status).toBe(400);
    expect(
      (await owner.api.patch(`/v1/orgs/${orgId}/members/usr_nobody`, { role: "viewer" })).status,
    ).toBe(404);

    // The last owner can't step down or leave.
    const last = await role(owner, owner, "admin");
    expect(last.status).toBe(409);
    expect(last.body.error).toBe("last_owner");
    expect((await owner.api.del(`/v1/orgs/${orgId}/members/${owner.userId}`)).body.error).toBe(
      "last_owner",
    );
    // With a second owner, they can.
    expect((await role(owner, admin, "owner")).body.role).toBe("owner");
    expect((await role(owner, owner, "admin")).body.role).toBe("admin");
    // Now the old owner (an admin) can't touch the new one.
    expect((await role(owner, admin, "viewer")).status).toBe(403);
    expect(await auditActions(orgId)).toContain("member_role_changed");
  });

  it("removes a member: grants gone, no tokens, tickets or sessions, live ones closed", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const bob = await join(owner, orgId, "operator");
    await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: bob.userId,
      machine_id: machine.id,
      grants: [{ target: "server:smp", permissions: ["kill"] }],
    });
    const live = await openE2ESession(bob, machine, engine, await cloudKey());
    const ticket = (await bob.api.post(`/v1/machines/${machine.id}/ticket`)).body.ticket;

    expect((await owner.api.del(`/v1/orgs/${orgId}/members/${bob.userId}`)).body).toEqual({
      ok: true,
    });
    expect((await live.client.waitClose()).code).toBe(4014);
    expect(await engine.next("revoke")).toEqual({ t: "revoke", user: bob.userId, at: nearNow() });
    expect((await owner.api.get(`/v1/orgs/${orgId}/grants`)).body).toEqual([]);

    // The old ticket, the old cookie session, and new tokens: all refused.
    const viaTicket = await openSocket(`/v1/machines/${machine.id}/session?ticket=${ticket}`);
    expect(viaTicket).toBeInstanceOf(Response);
    expect((viaTicket as Response).status).toBe(404);
    const viaCookie = await openSocket(`/v1/machines/${machine.id}/session`, {
      cookie: bob.api.cookie ?? "",
      origin: "https://cloud.raptr.dev",
    });
    expect((viaCookie as Response).status).toBe(404);
    expect((await bob.api.post(`/v1/machines/${machine.id}/token`)).status).toBe(404);
    expect((await bob.api.get("/v1/machines")).body).toEqual([]);
    expect(await auditActions(orgId)).toContain("member_removed");
  });

  it("replays a member's revocation to an engine that was offline", async () => {
    const { owner, orgId, machine } = await team();
    const bob = await join(owner, orgId, "operator");
    const t = nowSec();
    await owner.api.del(`/v1/orgs/${orgId}/members/${bob.userId}`);
    const engine = await connectEngine(machine);
    const frame = await engine.next("revoke");
    expect(frame).toEqual({ t: "revoke", user: bob.userId, at: expect.any(Number) });
    expect(frame.at).toBeGreaterThanOrEqual(t);
  });

  it("closes a member's sessions when their role changes, so the new perms apply", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const bob = await join(owner, orgId, "operator");
    const live = await openE2ESession(bob, machine, engine, await cloudKey());
    await owner.api.patch(`/v1/orgs/${orgId}/members/${bob.userId}`, { role: "viewer" });
    expect((await live.client.waitClose()).code).toBe(4014);
    expect(await engine.next("revoke")).toEqual({ t: "revoke", user: bob.userId, at: nearNow() });
    expect((await perms(bob, machine)).claims?.perms).toEqual({
      machine: ["status", "console.read"],
      protected: false,
    });
  });
});

describe("grants and token perms", () => {
  it("puts each role's perms in the token, with the role", async () => {
    const { owner, orgId, machine } = await team();
    expect((await perms(owner, machine)).claims).toMatchObject({
      perms: { machine: ["*"], protected: true },
      role: "owner",
      org: orgId,
    });
    const admin = await join(owner, orgId, "admin");
    expect((await perms(admin, machine)).claims).toMatchObject({
      perms: { machine: ["*"], protected: true },
      role: "admin",
    });
    const operator = await join(owner, orgId, "operator");
    expect((await perms(operator, machine)).claims).toMatchObject({
      perms: {
        machine: [
          "status",
          "console.read",
          "console.send",
          "power",
          "files.read",
          "files.write",
          "addons",
          "backups",
        ],
        protected: false,
      },
      role: "operator",
    });
    const viewer = await join(owner, orgId, "viewer");
    expect((await perms(viewer, machine)).claims?.perms).toEqual({
      machine: ["status", "console.read"],
      protected: false,
    });
    // A guest with no grants sees no machines, gets no token or ticket, and isn't told the
    // machine exists (CL-15).
    const guest = await join(owner, orgId, "guest");
    expect((await guest.api.get("/v1/machines")).body).toEqual([]);
    const none = await perms(guest, machine);
    expect(none.status).toBe(404);
    expect(none.body.error).toBe("not_found");
    expect((await guest.api.post(`/v1/machines/${machine.id}/ticket`)).status).toBe(404);
    expect((await guest.api.post(`/v1/machines/${machine.id}/token`)).body).toEqual(
      (await guest.api.post("/v1/machines/mch_nosuchmachine/token")).body,
    );
  });

  it("gives a guest exactly their grants, with groups left for the engine", async () => {
    const { owner, orgId, machine } = await team();
    const guest = await join(owner, orgId, "guest");
    const put = await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: guest.userId,
      machine_id: machine.id,
      grants: [
        { target: "server:smp-1", permissions: ["console.read", "power"] },
        { target: "server:smp-1", permissions: ["power", "files.read"] },
        { target: "group:prod", permissions: ["status"] },
        { target: "machine", permissions: ["status"] },
      ],
    });
    expect(put.status).toBe(200);
    expect(put.body).toEqual([
      {
        user_id: guest.userId,
        machine_id: machine.id,
        target: "group:prod",
        permissions: ["status"],
      },
      { user_id: guest.userId, machine_id: machine.id, target: "machine", permissions: ["status"] },
      {
        user_id: guest.userId,
        machine_id: machine.id,
        target: "server:smp-1",
        permissions: ["console.read", "power", "files.read"],
      },
    ]);
    const list = await guest.api.get("/v1/machines");
    expect(list.body).toEqual([
      expect.objectContaining({ id: machine.id, role: "guest", org_name: "SMP staff" }),
    ]);
    expect((await perms(guest, machine)).claims).toMatchObject({
      perms: {
        machine: ["status"],
        servers: { "smp-1": ["console.read", "power", "files.read"] },
        groups: { prod: ["status"] },
        protected: false,
      },
      role: "guest",
    });
    // Grants add to a viewer's machine perms.
    const viewer = await join(owner, orgId, "viewer");
    await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: viewer.userId,
      machine_id: machine.id,
      grants: [{ target: "server:smp-1", permissions: ["console.send"] }],
    });
    expect((await perms(viewer, machine)).claims?.perms).toEqual({
      machine: ["status", "console.read"],
      servers: { "smp-1": ["console.send"] },
      protected: false,
    });
    // Replacing with nothing clears them.
    const cleared = await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: guest.userId,
      machine_id: machine.id,
      grants: [],
    });
    expect(cleared.body).toEqual([]);
    expect((await perms(guest, machine)).status).toBe(404);
    expect(await auditActions(orgId)).toContain("grants_changed");
  });

  it("refuses grants from non-managers, of admin, to outsiders and on foreign machines", async () => {
    const { owner, orgId, machine } = await team();
    const operator = await join(owner, orgId, "operator");
    const admin = await join(owner, orgId, "admin");
    const put = (who: User, body: object) => who.api.put(`/v1/orgs/${orgId}/grants`, body);
    const mine = (who: User, permissions: string[]) => ({
      user_id: who.userId,
      machine_id: machine.id,
      grants: [{ target: "machine", permissions }],
    });
    // An operator granting themselves more.
    expect((await put(operator, mine(operator, ["delete", "kill"]))).status).toBe(403);
    // Grants can't carry admin, or unknown names, or odd targets.
    expect((await put(owner, mine(operator, ["admin"]))).status).toBe(400);
    expect((await put(owner, mine(operator, ["*"]))).status).toBe(400);
    expect(
      (
        await put(owner, {
          user_id: operator.userId,
          machine_id: machine.id,
          grants: [{ target: "everything", permissions: ["status"] }],
        })
      ).status,
    ).toBe(400);
    // Admins can't change an owner's grants.
    expect((await put(admin, mine(owner, ["status"]))).status).toBe(403);
    // Outsiders and other orgs' machines.
    const eve = await signUp("Eve");
    expect((await put(owner, mine(eve, ["status"]))).status).toBe(404);
    const evesBox = await pair(eve);
    expect(
      (
        await put(owner, {
          user_id: operator.userId,
          machine_id: evesBox.id,
          grants: [{ target: "machine", permissions: ["status"] }],
        })
      ).status,
    ).toBe(404);
    // Without X-Raptr, PUT is refused like every other write.
    const csrf = await owner.api.req(
      "PUT",
      `/v1/orgs/${orgId}/grants`,
      mine(operator, ["status"]),
      {
        "x-raptr": "0",
      },
    );
    expect(csrf.body.error).toBe("csrf");
  });

  it("closes the subject's sessions on that machine when their grants change", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const guest = await join(owner, orgId, "guest");
    const grant = (permissions: string[]) =>
      owner.api.put(`/v1/orgs/${orgId}/grants`, {
        user_id: guest.userId,
        machine_id: machine.id,
        grants: [{ target: "server:smp", permissions }],
      });
    await grant(["status", "console.read"]);
    const live = await openE2ESession(guest, machine, engine, await cloudKey());
    await grant(["status"]);
    expect((await live.client.waitClose()).code).toBe(4014);
    expect(await engine.next("revoke")).toEqual({
      t: "revoke",
      user: guest.userId,
      at: nearNow(),
    });
  });

  it("allows PUT in CORS preflights", async () => {
    const api = new Api();
    const res = await api.req("OPTIONS", "/v1/orgs/x/grants", undefined, {
      "access-control-request-method": "PUT",
      "x-raptr": "1",
    });
    expect(res.headers.get("access-control-allow-methods")).toContain("PUT");
  });
});

describe("transfer", () => {
  it("moves a machine between orgs its caller owns, dropping grants and old sessions", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const operator = await join(owner, orgId, "operator");
    await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: operator.userId,
      machine_id: machine.id,
      grants: [{ target: "machine", permissions: ["kill"] }],
    });
    const live = await openE2ESession(operator, machine, engine, await cloudKey());
    const other = await newOrg(owner, "Network");

    // Not by an admin of the source, nor into an org you don't own.
    const admin = await join(owner, orgId, "admin");
    const adminsOrg = await newOrg(admin, "Admin's");
    expect(
      (await admin.api.post(`/v1/machines/${machine.id}/transfer`, { org: adminsOrg })).status,
    ).toBe(403);
    await join(owner, other, "admin", undefined, "Ned");
    expect(
      (await owner.api.post(`/v1/machines/${machine.id}/transfer`, { org: adminsOrg })).status,
    ).toBe(404);
    const eve = await signUp("Eve");
    expect((await eve.api.post(`/v1/machines/${machine.id}/transfer`, { org: other })).status).toBe(
      404,
    );

    const res = await owner.api.post(`/v1/machines/${machine.id}/transfer`, { org: other });
    expect(res.status).toBe(200);
    expect(res.body).toMatchObject({
      id: machine.id,
      org_id: other,
      org_name: "Network",
      role: "owner",
    });
    expect((await live.client.waitClose()).code).toBe(4014);
    const revoked = new Set<string>();
    for (let i = 0; i < 3; i++) revoked.add((await engine.next("revoke")).user);
    expect(revoked).toEqual(new Set([owner.userId, operator.userId, admin.userId]));
    expect((await owner.api.get(`/v1/orgs/${orgId}/grants`)).body).toEqual([]);
    expect((await operator.api.post(`/v1/machines/${machine.id}/token`)).status).toBe(404);
    expect((await perms(owner, machine)).claims?.org).toBe(other);
    expect(await auditActions(orgId)).toContain("machine_transferred");
    expect(await auditActions(other)).toContain("machine_transferred");
  });
});

describe("service accounts and API tokens", () => {
  async function serviceToken(owner: User, orgId: string, role: string, body: object = {}) {
    const sa = await owner.api.post(`/v1/orgs/${orgId}/service-accounts`, { name: "CI", role });
    if (sa.status !== 200) throw new Error(JSON.stringify(sa.body));
    // The key is made here, like the app does: Cloud only gets the public half.
    const key = await newApiTokenKey();
    const tok = await owner.api.post(`/v1/service-accounts/${sa.body.id}/tokens`, {
      name: "deploy",
      public_key: key.publicKey,
      ...body,
    });
    if (tok.status !== 200) throw new Error(JSON.stringify(tok.body));
    const api = new Api();
    api.origin = undefined;
    api.bearer = `${tok.body.token}.${key.key}`;
    return { sa: sa.body, tok: tok.body, api, key };
  }

  it("creates, lists and deletes service accounts and tokens", async () => {
    const { owner, orgId } = await team();
    expect(
      (await owner.api.post(`/v1/orgs/${orgId}/service-accounts`, { name: "x", role: "owner" }))
        .status,
    ).toBe(400);
    const { sa, tok, key } = await serviceToken(owner, orgId, "operator", {
      expires_in_days: 30,
    });
    expect(sa).toMatchObject({
      name: "CI",
      role: "operator",
      created_by_name: "Olive",
      tokens: [],
    });
    expect(sa.id).toMatch(/^sva_/);
    expect(tok.id).toMatch(/^apt_/);
    // Cloud returns only `rat_<id>.<secret>`: it never makes or sees the private key.
    expect(tok.token).toMatch(/^rat_apt_[a-z2-7]{24}\.[A-Za-z0-9_-]{43}$/);
    expect(JSON.stringify(tok)).not.toContain(key.key);
    expect(tok.expires_at - tok.created_at).toBe(30 * 86400);
    const row = await env.DB.prepare("SELECT secret_hash, public_key FROM api_tokens WHERE id = ?")
      .bind(tok.id)
      .first<{ secret_hash: string; public_key: string }>();
    expect(row?.secret_hash).not.toContain(tok.token.split(".")[1]);
    expect(row?.public_key).toBe(key.publicKey);
    // The public key is required, and must be a P-256 point.
    for (const public_key of [undefined, "", "abc", b64url(new Uint8Array(65))]) {
      const bad = await owner.api.post(`/v1/service-accounts/${sa.id}/tokens`, { public_key });
      expect(bad.status).toBe(400);
      expect(bad.body.error).toBe("bad_request");
    }

    const list = await owner.api.get(`/v1/orgs/${orgId}/service-accounts`);
    expect(list.body).toEqual([
      expect.objectContaining({
        id: sa.id,
        created_by_name: "Olive",
        tokens: [expect.objectContaining({ id: tok.id, name: "deploy", last_used_at: null })],
      }),
    ]);
    expect(
      (
        await owner.api.post(`/v1/service-accounts/${sa.id}/tokens`, {
          expires_in_days: 0,
          public_key: key.publicKey,
        })
      ).status,
    ).toBe(400);
    const viewer = await join(owner, orgId, "viewer");
    expect((await viewer.api.post(`/v1/service-accounts/${sa.id}/tokens`, {})).status).toBe(403);
    expect((await viewer.api.del(`/v1/api-tokens/${tok.id}`)).status).toBe(403);
    const eve = await signUp("Eve");
    expect((await eve.api.post(`/v1/service-accounts/${sa.id}/tokens`, {})).status).toBe(404);
    expect((await eve.api.del(`/v1/service-accounts/${sa.id}`)).status).toBe(404);

    expect((await owner.api.del(`/v1/service-accounts/${sa.id}`)).body).toEqual({ ok: true });
    expect((await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body).toEqual([]);
    expect(await auditActions(orgId)).toEqual(
      expect.arrayContaining([
        "service_account_created",
        "api_token_created",
        "service_account_deleted",
      ]),
    );
  });

  it("works like a device, only for the machine list, tokens, tickets and sessions", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const { sa, tok, api, key } = await serviceToken(owner, orgId, "operator");
    const list = await api.get("/v1/machines");
    expect(list.body).toEqual([
      expect.objectContaining({ id: machine.id, role: "operator", org_name: "SMP staff" }),
    ]);

    // Beyond its scope: every other endpoint is 403.
    for (const res of [
      await api.get("/v1/me"),
      await api.get("/v1/orgs"),
      await api.get("/v1/devices"),
      await api.post("/v1/orgs", { name: "mine" }),
      await api.get(`/v1/orgs/${orgId}/members`),
      await api.put(`/v1/orgs/${orgId}/grants`, {
        user_id: sa.id,
        machine_id: machine.id,
        grants: [],
      }),
      await api.post(`/v1/service-accounts/${sa.id}/tokens`, {}),
      await api.patch(`/v1/machines/${machine.id}`, { name: "x" }),
      await api.del(`/v1/machines/${machine.id}`),
      await api.post(`/v1/machines/${machine.id}/transfer`, { org: orgId }),
      await api.post("/v1/pair/claim", { code: "ABCD-EFGH" }),
    ]) {
      expect(res.status).toBe(403);
    }
    // Another org's machine is 404.
    const evesBox = await pair(await signUp("Eve"));
    expect((await api.post(`/v1/machines/${evesBox.id}/token`)).status).toBe(404);
    expect((await api.post(`/v1/machines/${evesBox.id}/ticket`)).status).toBe(404);

    // Its perms: its role's, plus its grants.
    await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: sa.id,
      machine_id: machine.id,
      grants: [{ target: "server:smp", permissions: ["kill"] }],
    });
    const p = await perms({ api }, machine);
    expect(p.claims).toMatchObject({
      sub: sa.id,
      dev: tok.id,
      name: "CI",
      dn: "deploy",
      role: "operator",
      perms: {
        machine: [
          "status",
          "console.read",
          "console.send",
          "power",
          "files.read",
          "files.write",
          "addons",
          "backups",
        ],
        servers: { smp: ["kill"] },
        protected: false,
      },
    });

    // A full E2E session with the token's own key (the third part, made by the client).
    const d = api.bearer?.split(".")[2] as string;
    expect(d).toBe(key.key);
    const pub = fromB64url(p.claims?.dk.pub as string);
    const deviceKey = {
      privateKey: await importP256Private({
        d,
        x: b64url(pub.subarray(1, 33)),
        y: b64url(pub.subarray(33)),
      }),
    } as CryptoKeyPair;
    const tokenUser = { api, userId: sa.id, deviceId: tok.id, deviceKey } as unknown as User;
    const live = await openE2ESession(tokenUser, machine, engine, await cloudKey());
    const msg = await live.clientChannel.seal('{"jsonrpc":"2.0","id":1,"method":"list_servers"}');
    live.client.send({ t: "data", body: msg });
    expect(await live.engineChannel.open((await engine.next("data")).body)).toContain(
      "list_servers",
    );

    // A ticket works too.
    const ticket = (await api.post(`/v1/machines/${machine.id}/ticket`)).body.ticket;
    const viaTicket = await mustOpen(`/v1/machines/${machine.id}/session?ticket=${ticket}`);
    viaTicket.close();

    // Without the key part it still authenticates; a wrong secret doesn't.
    const [idPart, secret] = (api.bearer as string).split(".");
    const short = new Api();
    short.bearer = `${idPart}.${secret}`;
    expect((await short.get("/v1/machines")).status).toBe(200);
    short.bearer = `${idPart}.${"A".repeat(43)}`;
    expect((await short.get("/v1/machines")).status).toBe(401);
    const used = await env.DB.prepare("SELECT last_used_at FROM api_tokens WHERE id = ?")
      .bind(tok.id)
      .first<{ last_used_at: number }>();
    expect(used?.last_used_at).toBeGreaterThan(0);
    expect(await auditActions(orgId)).toContain("session_opened");

    // Revoking: requests fail, its live session closes and the engine hears of it.
    expect((await owner.api.del(`/v1/api-tokens/${tok.id}`)).body).toEqual({ ok: true });
    expect((await live.client.waitClose()).code).toBe(4003);
    expect(await engine.next("revoke")).toEqual({ t: "revoke", device: tok.id, at: nearNow() });
    expect((await api.get("/v1/machines")).status).toBe(401);
    expect((await owner.api.del(`/v1/api-tokens/${tok.id}`)).status).toBe(404);
    expect(await auditActions(orgId)).toContain("api_token_revoked");
  });

  it("limits a guest service account to its grants, and expired tokens stop", async () => {
    const { owner, orgId, machine } = await team();
    const { sa, tok, api } = await serviceToken(owner, orgId, "guest", { expires_in_days: 1 });
    expect((await api.get("/v1/machines")).body).toEqual([]);
    expect((await api.post(`/v1/machines/${machine.id}/token`)).status).toBe(404);
    await owner.api.put(`/v1/orgs/${orgId}/grants`, {
      user_id: sa.id,
      machine_id: machine.id,
      grants: [{ target: "group:prod", permissions: ["status", "console.read"] }],
    });
    expect((await perms({ api }, machine)).claims?.perms).toEqual({
      groups: { prod: ["status", "console.read"] },
      protected: false,
    });
    await env.DB.prepare("UPDATE api_tokens SET expires_at = ? WHERE id = ?")
      .bind(nowSec() - 1, tok.id)
      .run();
    expect((await api.get("/v1/machines")).status).toBe(401);
  });
});

describe("audit log", () => {
  it("records who, where and what, as JSON and as CSV", async () => {
    const { owner, orgId, machine } = await team();
    await owner.api.patch(`/v1/orgs/${orgId}`, { name: 'Staff, "the good ones"' });
    await join(owner, orgId, "viewer");
    const json = await owner.api.get(`/v1/orgs/${orgId}/audit`);
    expect(json.status).toBe(200);
    const actions = json.body.map((r: { action: string }) => r.action);
    expect(actions).toEqual(
      expect.arrayContaining([
        "org_created",
        "machine_paired",
        "machine_confirmed",
        "org_renamed",
        "invite_created",
        "invite_accepted",
      ]),
    );
    // Newest first.
    expect(actions[0]).toBe("invite_accepted");
    const paired = json.body.find((r: { action: string }) => r.action === "machine_paired");
    expect(paired).toMatchObject({
      user_id: owner.userId,
      user_name: "Olive",
      device_id: owner.deviceId,
      device_name: "Olive's browser",
      machine_id: machine.id,
    });
    const [a, b, c] = owner.api.ip.split(".");
    expect(paired.ip).toBe(`${a}.${b}.${c}.0/24`);
    expect(Object.keys(paired).sort()).toEqual(
      [
        "id",
        "at",
        "action",
        "user_id",
        "user_name",
        "user_avatar_url",
        "device_id",
        "device_name",
        "machine_id",
        "target",
        "ip",
        "detail",
      ].sort(),
    );

    const csv = await owner.api.get(`/v1/orgs/${orgId}/audit?format=csv`);
    expect(csv.headers.get("content-type")).toContain("text/csv");
    const lines = (csv.body as string).split("\r\n");
    expect(lines[0]).toBe(
      "id,at,action,user_id,user_name,device_id,device_name,machine_id,target,ip,detail",
    );
    expect(lines.find((l) => l.includes("org_renamed"))).toContain(
      '"SMP staff → Staff, ""the good ones"""',
    );
    expect(lines).toHaveLength(json.body.length + 2);

    // since and limit.
    expect((await owner.api.get(`/v1/orgs/${orgId}/audit?limit=2`)).body).toHaveLength(2);
    expect((await owner.api.get(`/v1/orgs/${orgId}/audit?since=${nowSec() + 100}`)).body).toEqual(
      [],
    );
    expect((await owner.api.get(`/v1/orgs/${orgId}/audit?format=xml`)).status).toBe(400);
  });
});

describe("API tokens outlive no one (CL-2)", () => {
  /** A service account made by `maker` in `orgId`, and a token for it. */
  async function token(maker: User, orgId: string, role = "admin", body: object = {}) {
    const sa = await maker.api.post(`/v1/orgs/${orgId}/service-accounts`, { name: "CI", role });
    if (sa.status !== 200) throw new Error(JSON.stringify(sa.body));
    const key = await newApiTokenKey();
    const tok = await maker.api.post(`/v1/service-accounts/${sa.body.id}/tokens`, {
      name: "deploy",
      public_key: key.publicKey,
      ...body,
    });
    if (tok.status !== 200) throw new Error(JSON.stringify(tok.body));
    const api = new Api();
    api.origin = undefined;
    api.bearer = `${tok.body.token}.${key.key}`;
    return { sa: sa.body, tok: tok.body, api };
  }

  it("the audit's probe: a removed admin's admin token stops minting machine tokens", async () => {
    const { owner, orgId, machine } = await team();
    const engine = await connectEngine(machine);
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const { tok, api } = await token(admin, orgId);
    expect((await perms({ api }, machine)).claims?.perms).toEqual({
      machine: ["*"],
      protected: true,
    });
    // Who made it shows in the list.
    const listed = (await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body[0].tokens[0];
    expect(listed).toMatchObject({ id: tok.id, created_by: admin.userId, created_by_name: "Adam" });

    expect((await owner.api.del(`/v1/orgs/${orgId}/members/${admin.userId}`)).status).toBe(200);
    expect((await api.post(`/v1/machines/${machine.id}/token`)).status).toBe(401);
    expect((await api.get("/v1/machines")).status).toBe(401);
    // The engine hears of it, and the audit log says why.
    let frame = await engine.next("revoke");
    while (frame.device !== tok.id) frame = await engine.next("revoke");
    expect(frame).toEqual({ t: "revoke", device: tok.id, at: nearNow() });
    const row = await env.DB.prepare(
      "SELECT detail FROM audit WHERE org_id = ? AND action = 'api_token_revoked' AND target = ?",
    )
      .bind(orgId, tok.id)
      .first<{ detail: string }>();
    expect(row?.detail).toContain("its maker can no longer manage tokens");
    // Gone from the list.
    expect((await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body[0].tokens).toEqual([]);
  });

  it("goes when its maker drops below admin, not when they stay an admin or owner", async () => {
    const { owner, orgId, machine } = await team();
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const { api } = await token(admin, orgId, "viewer");
    const ownerMade = await token(owner, orgId, "viewer");
    // Owner to admin and back: still manages tokens, nothing is revoked.
    await owner.api.patch(`/v1/orgs/${orgId}/members/${admin.userId}`, { role: "owner" });
    await owner.api.patch(`/v1/orgs/${orgId}/members/${admin.userId}`, { role: "admin" });
    expect((await perms({ api }, machine)).status).toBe(200);
    await owner.api.patch(`/v1/orgs/${orgId}/members/${admin.userId}`, { role: "operator" });
    expect((await api.post(`/v1/machines/${machine.id}/token`)).status).toBe(401);
    // Someone else's token is untouched.
    expect((await perms({ api: ownerMade.api }, machine)).status).toBe(200);
  });

  it("goes when its maker deletes their account", async () => {
    const { owner, orgId, machine } = await team();
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const { api } = await token(admin, orgId);
    const del = await admin.api.del("/v1/me", { email: admin.email, ...(await proof(admin)) });
    expect(del.status).toBe(200);
    expect((await api.post(`/v1/machines/${machine.id}/token`)).status).toBe(401);
    // The service account stays for the org's other admins to give new tokens.
    const list = (await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body;
    expect(list).toHaveLength(1);
    expect(list[0].tokens).toEqual([]);
  });

  it("counts a token from before Cloud kept its maker as its service account's maker's", async () => {
    const { owner, orgId, machine } = await team();
    const admin = await join(owner, orgId, "admin", undefined, "Adam");
    const { tok, api } = await token(admin, orgId);
    // As the rows live from before 0002 are.
    await env.DB.prepare("UPDATE api_tokens SET created_by = NULL WHERE id = ?").bind(tok.id).run();
    expect(
      (await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body[0].tokens[0],
    ).toMatchObject({ created_by: null, created_by_name: null });
    expect((await owner.api.del(`/v1/orgs/${orgId}/members/${admin.userId}`)).status).toBe(200);
    expect((await api.post(`/v1/machines/${machine.id}/token`)).status).toBe(401);
  });

  it("expires in 90 days unless its maker picks a number of days, or never", async () => {
    const { owner, orgId } = await team();
    const near = (at: number, days: number) =>
      Math.abs(at - (nowSec() + days * 86400)) <= 5 || `${at} isn't ${days} days away`;
    expect(near((await token(owner, orgId)).tok.expires_at, 90)).toBe(true);
    expect(
      near((await token(owner, orgId, "viewer", { expires_in_days: 7 })).tok.expires_at, 7),
    ).toBe(true);
    const never = await token(owner, orgId, "viewer", { expires_in_days: null });
    expect(never.tok.expires_at).toBeNull();
    expect(never.tok).toMatchObject({ created_by: owner.userId, created_by_name: "Olive" });
    const sa = (await owner.api.get(`/v1/orgs/${orgId}/service-accounts`)).body[0];
    const key = await newApiTokenKey();
    for (const bad of [0, 3651, 1.5, "30"]) {
      const r = await owner.api.post(`/v1/service-accounts/${sa.id}/tokens`, {
        public_key: key.publicKey,
        expires_in_days: bad,
      });
      expect(r.status, String(bad)).toBe(400);
    }
  });
});

describe("names (CL-14)", () => {
  it("checks service account, token and machine names; a machine may be a hostname", async () => {
    const { owner, orgId, machine } = await team();
    const sa = (name: string) =>
      owner.api.post(`/v1/orgs/${orgId}/service-accounts`, { name, role: "viewer" });
    for (const bad of [
      "",
      "   ",
      "https://evil.example",
      "evil.example.com",
      "a‮b",
      "x".repeat(101),
    ])
      expect((await sa(bad)).status, bad).toBe(400);
    const ok = await sa("  Deploy bot ");
    expect(ok.body.name).toBe("Deploy bot");
    const key = await newApiTokenKey();
    const tok = (name: string) =>
      owner.api.post(`/v1/service-accounts/${ok.body.id}/tokens`, {
        name,
        public_key: key.publicKey,
      });
    expect((await tok("see evil.example.com")).status).toBe(400);
    expect((await tok("ci\u0000")).status).toBe(400);
    expect((await tok("GitHub Actions")).body.name).toBe("GitHub Actions");

    const rename = (name: string) => owner.api.patch(`/v1/machines/${machine.id}`, { name });
    expect((await rename("mc.example.net")).body.name).toBe("mc.example.net");
    expect((await rename("box​")).status).toBe(400);
    expect((await rename("ㅤ")).status).toBe(400);
    expect((await rename("")).status).toBe(400);
  });

  it("cleans the hostname an engine sends instead of refusing it", async () => {
    const engine = new Api();
    engine.origin = undefined;
    const { importSeed, publicKeyOf, randomBytes } = await import("@raptr/protocol/link");
    const key = await importSeed(randomBytes(32));
    const start = await engine.post("/v1/pair/start", {
      machine_public_key: await publicKeyOf(key),
      name: "box.local‮",
      os: "linux",
      arch: "x86_64",
      version: "0.1.0",
    });
    expect(start.status).toBe(200);
    const row = await env.DB.prepare("SELECT name FROM pair_codes WHERE pair_id = ?")
      .bind(start.body.pair_id)
      .first<{ name: string }>();
    expect(row?.name).toBe("box.local");
  });
});

describe("a link token's iat (CL-21)", () => {
  it("is when the request came in, before the role was read", async () => {
    const { owner, machine } = await team();
    // Each read of the clock moves it on a second, as a slow request crossing seconds would.
    const real = Date.now();
    let calls = 0;
    const clock = vi.spyOn(Date, "now").mockImplementation(() => real + 1000 * calls++);
    let res: Awaited<ReturnType<Api["post"]>>;
    try {
      res = await owner.api.post(`/v1/machines/${machine.id}/token`);
    } finally {
      clock.mockRestore();
    }
    expect(res.status).toBe(200);
    const claims = JSON.parse(
      new TextDecoder().decode(fromB64url(res.body.token.split(".")[1] as string)),
    );
    // The very first reading, taken as the request came in.
    expect(claims.iat).toBe(Math.floor(real / 1000));
    expect(claims.exp - claims.iat).toBe(600);
  });
});
