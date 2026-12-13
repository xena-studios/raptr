// Teams: the permission rule (hello.caller), the fake engine's enforcement of a link
// caller's perms (roles, grants by server and group, protected servers and reasons), and
// the fake Cloud's organisations, invites and tokens.
import { afterEach, describe, expect, it } from "vitest";
import { allowed, type Caller, ErrorCode, ROLE_PERMS, type RpcError, readPerms } from "../src";
import { FAKE_TEAM, FakeCloud, FakeEngine } from "../src/fake";

let engine: FakeEngine;
afterEach(() => engine?.dispose());

const link = (claim: unknown, role = "viewer"): Caller => ({
  kind: "link",
  perms: readPerms(claim),
  role,
  name: "Cal",
});

async function refused(p: Promise<unknown>): Promise<number> {
  try {
    await p;
  } catch (e) {
    return (e as RpcError).code;
  }
  return 0;
}

describe("the permission rule", () => {
  it("reads both forms of the perms claim", () => {
    const owner = readPerms(["*"]);
    expect(owner.protected).toBe(true);
    expect(owner.machine).toContain("admin");
    const object = readPerms({
      machine: ["status", "nonsense"],
      servers: { smp: ["power", "admin"] },
      groups: { Tools: ["files.read"] },
    });
    expect(object.machine).toEqual(["status"]);
    // Grants never give admin.
    expect(object.servers).toEqual({ smp: ["power"] });
    expect(object.protected).toBe(false);
  });

  it("checks machine-wide, per server and per group", () => {
    const perms = readPerms({
      machine: ROLE_PERMS.viewer,
      servers: { smp: ["power"] },
      groups: { Tools: ["files.read"] },
    });
    expect(allowed(perms, "console.read", { id: "any" })).toBe(true);
    expect(allowed(perms, "power", { id: "smp" })).toBe(true);
    expect(allowed(perms, "power", { id: "valheim" })).toBe(false);
    expect(allowed(perms, "files.read", { id: "kuma", group: "Tools" })).toBe(true);
    expect(allowed(perms, "files.read", { id: "kuma", group: null })).toBe(false);
    // No server named: held anywhere.
    expect(allowed(perms, "power")).toBe(true);
    expect(allowed(perms, "admin")).toBe(false);
  });
});

describe("a link caller on the fake engine", () => {
  it("a viewer sees and reads, and nothing more", async () => {
    engine = new FakeEngine({ speed: 0 });
    const viewer = link({ machine: ROLE_PERMS.viewer });
    const hello = (await engine.callAs(viewer, "hello", {})) as { caller: Caller };
    expect(hello.caller.kind).toBe("link");
    expect(await engine.callAs(viewer, "console_tail", { id: "smp" })).toBeTruthy();
    expect(await refused(engine.callAs(viewer, "stop", { id: "smp" }))).toBe(ErrorCode.Forbidden);
    expect(await refused(engine.callAs(viewer, "list_files", { id: "smp" }))).toBe(
      ErrorCode.Forbidden,
    );
    expect(await refused(engine.callAs(viewer, "settings_get", {}))).toBe(ErrorCode.Forbidden);
  });

  it("a guest sees only the servers granted", async () => {
    engine = new FakeEngine({ speed: 0 });
    const guest = link({ servers: { smp: ["status", "console.read"] } }, "guest");
    const list = (await engine.callAs(guest, "list_servers", {})) as { id: string }[];
    expect(list.map((s) => s.id)).toEqual(["smp"]);
    expect(engine.hears(guest, { type: "state", id: "valheim" } as never)).toBe(false);
    expect(engine.hears(guest, { type: "state", id: "smp" } as never)).toBe(true);
  });

  it("a protected server asks a reason for power, and keeps it", async () => {
    engine = new FakeEngine({ speed: 0 });
    await engine.call("server_settings_set", { id: "smp", protected: true });
    const owner = link(["*"], "owner");
    expect(await refused(engine.callAs(owner, "stop", { id: "smp" }))).toBe(
      ErrorCode.ReasonRequired,
    );
    expect(await refused(engine.callAs(owner, "stop", { id: "smp", reason: "  " }))).toBe(
      ErrorCode.ReasonRequired,
    );
    await engine.callAs(owner, "stop", { id: "smp", reason: "Updating plugins" });
    const log = (await engine.call("activity_list", { id: "smp", limit: 1 })) as {
      detail: string;
      by: string;
    }[];
    expect(log[0]?.detail).toBe("Reason: Updating plugins");
    expect(log[0]?.by).toBe("Cal (owner) via Raptr Cloud");
    // Force stop needs an owner or admin's token.
    const operator = link({ machine: [...ROLE_PERMS.operator, "kill"] }, "operator");
    expect(await refused(engine.callAs(operator, "kill", { id: "smp", reason: "stuck" }))).toBe(
      ErrorCode.Forbidden,
    );
    // Only admin changes it.
    expect(
      await refused(
        engine.callAs(operator, "server_settings_set", { id: "smp", protected: false }),
      ),
    ).toBe(ErrorCode.Forbidden);
    // The owner here needs no reason.
    await engine.call("start", { id: "smp" });
  });

  it("exports the activity log as CSV", async () => {
    engine = new FakeEngine({ speed: 0 });
    const r = (await engine.call("activity_export", { id: "smp", format: "csv" })) as {
      content: string;
      count: number;
    };
    expect(r.content.split("\n")[0]).toBe("time,server,kind,event,text,actor,by,detail,subject");
    expect(r.count).toBeGreaterThan(0);
  });
});

describe("the fake Cloud's teams", () => {
  it("invites, accepts once, and the machines follow", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    const preview = await cloud.request<{ org: { name: string }; role: string }>(
      "GET",
      `/v1/invites/${FAKE_TEAM.invite}`,
    );
    expect(preview).toMatchObject({ org: { name: "Bea's SMP" }, role: "operator" });
    const before = await cloud.request<{ id: string }[]>("GET", "/v1/machines");
    expect(before.map((m) => m.id)).toEqual(["mch_fakefriendsbox"]);
    await cloud.request("POST", `/v1/invites/${FAKE_TEAM.invite}/accept`);
    const after = await cloud.request<{ id: string; role: string }[]>("GET", "/v1/machines");
    expect(after.find((m) => m.id === "mch_fakebeasbox")?.role).toBe("operator");
    await expect(
      cloud.request("POST", `/v1/invites/${FAKE_TEAM.invite}/accept`),
    ).rejects.toMatchObject({ code: "invalid_invite" });
    // An operator can't invite.
    await expect(
      cloud.request("POST", `/v1/orgs/${FAKE_TEAM.org}/invites`, { role: "viewer" }),
    ).rejects.toMatchObject({ code: "forbidden" });
  });

  it("keeps an owner, and makes service account tokens", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    const org = await cloud.request<{ id: string }>("POST", "/v1/orgs", { name: "Staff" });
    await expect(
      cloud.request("PATCH", `/v1/orgs/${org.id}/members/usr_fakeada`, { role: "admin" }),
    ).rejects.toMatchObject({ code: "last_owner" });
    const sa = await cloud.request<{ id: string }>("POST", `/v1/orgs/${org.id}/service-accounts`, {
      name: "CI",
      role: "operator",
    });
    const token = await cloud.request<{ token: string }>(
      "POST",
      `/v1/service-accounts/${sa.id}/tokens`,
      { name: "deploy" },
    );
    expect(token.token).toMatch(/^rat_apt_[a-z0-9]+\.[a-z0-9]+\.[a-z0-9]+$/);
  });
});
