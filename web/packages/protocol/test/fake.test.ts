import { afterEach, describe, expect, it } from "vitest";
import { type Event, RaptrClient, RpcError } from "../src";
import { FakeEngine } from "../src/fake";

let engine: FakeEngine;
afterEach(() => engine.dispose());

const settle = () => new Promise((r) => setTimeout(r, 5));

describe("the fake engine", () => {
  it("answers through the typed client", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const hello = await raptr.call("hello");
    expect(hello.protocol).toBe(1);
    const servers = await raptr.call("list_servers");
    expect(servers.map((s) => s.id)).toEqual(["smp", "valheim", "kuma"]);
    const kuma = await raptr.call("server_status", { id: "kuma" });
    expect(kuma.state).toBe("crashed");
    expect(kuma.diagnosis?.title).toMatch(/port/);
  });

  it("starts a server and streams its state and console", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const events: Event[] = [];
    raptr.subscribe((e) => events.push(e), { servers: ["valheim"] });
    await raptr.call("start", { id: "valheim" });
    for (
      let i = 0;
      i < 20 && !events.some((e) => e.type === "state" && e.state === "running");
      i++
    ) {
      await settle();
    }
    const states = events.flatMap((e) => (e.type === "state" ? [e.state] : []));
    expect(states).toEqual(["starting", "running"]);
    const seqs = events.flatMap((e) => (e.type === "console" ? [e.line.seq] : []));
    expect(seqs.every((s, i) => i === 0 || s === (seqs[i - 1] ?? 0) + 1)).toBe(true);
    expect(events.every((e) => !("id" in e) || e.id === "valheim")).toBe(true);
  });

  it("asks before destructive calls", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const error = await raptr.call("delete_server", { id: "smp", confirm: false }).catch((e) => e);
    expect(error).toBeInstanceOf(RpcError);
    expect((error as RpcError).needsConfirm).toBe(true);
    await raptr.call("delete_server", { id: "smp", confirm: true });
    expect((await raptr.call("list_servers")).map((s) => s.id)).not.toContain("smp");
  });

  it("searches the catalog", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const found = await raptr.call("eggs_search", { query: "paper" });
    expect(found.entries[0]?.egg).toBe("minecraft/paper");
    expect(found.entries[0]?.runs).toEqual(["native", "container"]);
  });
});
