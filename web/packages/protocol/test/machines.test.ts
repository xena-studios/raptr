import { describe, expect, it } from "vitest";
import { FakeEngine, FakeMachines } from "../src/fake";

describe("the fake machines", () => {
  it("adds box with its own servers, separate from this computer's", async () => {
    const fleet = new FakeMachines(new FakeEngine({ speed: 0 }), { speed: 0 });
    const local = fleet.transport("local");
    const added = (await local.call("machine_add", { host: "box" })) as { status: string };
    expect(added.status).toBe("ready");
    const list = (await local.call("machines_list", {})) as { id: string }[];
    expect(list.map((m) => m.id)).toEqual(["local", "box"]);
    const servers = (await fleet.transport("box").call("list_servers", {})) as { id: string }[];
    expect(servers.map((s) => s.id)).toEqual(["lobby", "creative"]);
    const mine = (await local.call("list_servers", {})) as { id: string }[];
    expect(mine.map((s) => s.id)).toContain("smp");
    fleet.local.dispose();
  });

  it("installs Raptr on pi, telling subscribers each line", async () => {
    const fleet = new FakeMachines(new FakeEngine({ speed: 0 }), { speed: 0 });
    const local = fleet.transport("local");
    const lines: string[] = [];
    local.subscribe({ console: false, stats: true }, (e) => {
      if (e.type === "machine_output") lines.push(`${e.machine}: ${e.line}`);
    });
    const added = (await local.call("machine_add", { host: "pi" })) as {
      status: string;
      machine: { id: string };
    };
    expect(added.status).toBe("not_installed");
    await expect(fleet.transport("pi").call("list_servers", {})).rejects.toThrow(/isn't installed/);
    const run = (await local.call("machine_install", { id: added.machine.id })) as { ok: boolean };
    expect(run.ok).toBe(true);
    expect(lines[0]).toMatch(/^pi: Downloading Raptr/);
    expect(await fleet.transport("pi").call("list_servers", {})).toEqual([]);
  });

  it("an unknown host fails in plain words, and offline machines refuse calls", async () => {
    const fleet = new FakeMachines(new FakeEngine({ speed: 0 }), { speed: 0, added: true });
    await expect(fleet.transport("local").call("machine_add", { host: "nowhere" })).rejects.toThrow(
      /Couldn't reach nowhere/,
    );
    fleet.setOffline("box", true);
    expect(fleet.state("box").state).toBe("reconnecting");
    await expect(fleet.transport("box").call("list_servers", {})).rejects.toThrow(/reconnecting/);
    await fleet.reconnect("box");
    await new Promise((r) => setTimeout(r, 5));
    expect(fleet.state("box").state).toBe("connected");
  });
});
