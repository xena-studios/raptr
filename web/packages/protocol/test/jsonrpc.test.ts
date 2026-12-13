// LineTransport without an engine: the lines it sends, and replies and events fed back.
import { afterEach, describe, expect, it, vi } from "vitest";
import { type Event, LineTransport, RpcError } from "../src";

/** A transport whose sent lines are kept, with a way to answer them. */
function setup() {
  const sent: { id: number; method: string; params: Record<string, unknown> }[] = [];
  const t = new LineTransport((line) => sent.push(JSON.parse(line)));
  const reply = (id: number, result: unknown = { subscribed: true, method: "event" }) =>
    t.receive(JSON.stringify({ jsonrpc: "2.0", id, result }));
  const event = (params: Event) =>
    t.receive(JSON.stringify({ jsonrpc: "2.0", method: "event", params }));
  return { t, sent, reply, event };
}

const state = (id: string): Event => ({ type: "state", id, state: "running", error: null });
const line = (id: string): Event => ({
  type: "console",
  id,
  line: { seq: 1, source: "server", text: "hi" },
});

afterEach(() => vi.restoreAllMocks());

describe("LineTransport", () => {
  it("calls and replies, errors as RpcError", async () => {
    const { t, sent, reply } = setup();
    const ok = t.call("list_servers", {});
    reply(sent[0]?.id ?? 0, []);
    await expect(ok).resolves.toEqual([]);
    const bad = t.call("start", { id: "x" });
    t.receive(
      JSON.stringify({ jsonrpc: "2.0", id: sent[1]?.id, error: { code: -32000, message: "no" } }),
    );
    await expect(bad).rejects.toBeInstanceOf(RpcError);
  });

  it("gives each subscriber only what its filter asks for", () => {
    const { t, event } = setup();
    const all: Event[] = [];
    const smp: Event[] = [];
    t.subscribe({ console: false }, (e) => all.push(e));
    t.subscribe({ servers: ["smp"], stats: false }, (e) => smp.push(e));
    event(state("smp"));
    event(state("other"));
    event(line("smp"));
    event(line("other"));
    event({ type: "servers_changed" });
    expect(all.map((e) => [e.type, "id" in e ? e.id : null])).toEqual([
      ["state", "smp"],
      ["state", "other"],
      ["servers_changed", null],
    ]);
    expect(smp.map((e) => [e.type, "id" in e ? e.id : null])).toEqual([
      ["state", "smp"],
      ["console", "smp"],
      ["servers_changed", null],
    ]);
  });

  it("asks the engine for what all subscribers want, and tells it when they leave", () => {
    const { t, sent } = setup();
    const a = t.subscribe({ servers: ["smp"], console: false, stats: false }, () => {});
    const b = t.subscribe({ servers: ["vikings"], console: true, stats: false }, () => {});
    // Asking for the same again sends nothing.
    const c = t.subscribe({ servers: ["smp"], console: false, stats: false }, () => {});
    expect(sent.map((m) => [m.method, m.params])).toEqual([
      ["subscribe", { servers: ["smp"], console: false, stats: false }],
      ["subscribe", { servers: ["smp", "vikings"], console: true, stats: false }],
    ]);
    b();
    b(); // twice is once
    c();
    a();
    expect(sent.slice(2).map((m) => [m.method, m.params])).toEqual([
      ["subscribe", { servers: ["smp"], console: false, stats: false }],
      ["unsubscribe", {}],
    ]);
  });

  it("subscribes again after everyone left, and after the connection closed", () => {
    const { t, sent } = setup();
    const stop = t.subscribe({}, () => {});
    stop();
    t.subscribe({}, () => {});
    expect(sent.map((m) => m.method)).toEqual(["subscribe", "unsubscribe", "subscribe"]);
    t.close();
    t.subscribe({}, () => {});
    expect(sent.map((m) => m.method)).toEqual([
      "subscribe",
      "unsubscribe",
      "subscribe",
      "subscribe",
    ]);
  });

  it("a refused subscribe doesn't reject unhandled, and is asked again", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    try {
      const { t, sent } = setup();
      t.subscribe({}, () => {});
      t.receive(
        JSON.stringify({ jsonrpc: "2.0", id: sent[0]?.id, error: { code: -32002, message: "no" } }),
      );
      t.close(); // nothing pending, nothing thrown
      await new Promise((r) => setTimeout(r, 10));
      expect(unhandled).not.toHaveBeenCalled();
      expect(warn).toHaveBeenCalled();
      // The next change asks again.
      t.subscribe({ servers: ["smp"] }, () => {});
      expect(sent.at(-1)?.method).toBe("subscribe");
    } finally {
      process.off("unhandledRejection", unhandled);
    }
  });

  it("ignores lines that aren't JSON or aren't messages", () => {
    vi.spyOn(console, "warn").mockImplementation(() => {});
    const { t } = setup();
    const seen: Event[] = [];
    t.subscribe({}, (e) => seen.push(e));
    expect(() => t.receive("not json {")).not.toThrow();
    expect(() => t.receive("null")).not.toThrow();
    expect(() => t.receive("42")).not.toThrow();
    expect(() => t.receive('{"method": "event"}')).not.toThrow();
    expect(() => t.receive("   ")).not.toThrow();
    expect(seen).toEqual([]);
  });
});
