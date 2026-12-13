import { QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { onConsole, onEvent, onServerDeleted } from "./live";
import { queryClient } from "./queries";
import type { ServerDetails, ServerSummary } from "./types";

const summary: ServerSummary = {
  id: "smp",
  name: "Survival",
  game: "Minecraft",
  recipe: "minecraft-paper",
  version: "1.21.4",
  state: "stopped",
  port: 25565,
  players: null,
  group: null,
  protected: false,
  native: true,
};

describe("live events patch the cache", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    queryClient.clear();
    queryClient.setQueryData(["servers"], [summary]);
    queryClient.setQueryData(["server", "smp"], { ...summary } as unknown as ServerDetails);
  });

  afterEach(() => {
    vi.runOnlyPendingTimers();
    vi.useRealTimers();
  });

  it("state changes reach the list and the details", () => {
    onEvent({ type: "state", id: "smp", state: "crashed", error: "exit 1" });
    expect(queryClient.getQueryData<ServerSummary[]>(["servers"])?.[0]?.state).toBe("crashed");
    const details = queryClient.getQueryData<ServerDetails>(["server", "smp"]);
    expect(details?.state).toBe("crashed");
    expect(details?.last_error).toBe("exit 1");
  });

  it("players, busy and stats", () => {
    onEvent({ type: "players", id: "smp", players: { online: 2, max: 20, names: ["a", "b"] } });
    onEvent({ type: "busy", id: "smp", busy: "Backing up" });
    onEvent({ type: "stats", id: "smp", cpu_percent: 12.5, memory_mb: 1024 });
    const d = queryClient.getQueryData<ServerDetails>(["server", "smp"]);
    expect(d?.players?.online).toBe(2);
    expect(d?.busy).toBe("Backing up");
    // Stats go to the stats store, not the server's query (no re-render per tick).
    expect(d?.cpu_percent).not.toBe(12.5);
  });

  it("a deleted server leaves the cache", () => {
    onEvent({ type: "server_deleted", id: "smp" });
    expect(queryClient.getQueryData(["server", "smp"])).toBeUndefined();
  });

  it("a deleted server's open page is told, and keeps its data until it leaves", () => {
    queryClient.setQueryData(["files", "smp", ""], []);
    // Its page is on screen: the query has an observer.
    const page = new QueryObserver(queryClient, {
      queryKey: ["server", "smp"],
      queryFn: () => Promise.reject(new Error("gone")),
      staleTime: Infinity,
    });
    const stop = page.subscribe(() => {});
    const left: string[] = [];
    const unlisten = onServerDeleted((id) => left.push(id));
    onEvent({ type: "server_deleted", id: "smp" });
    expect(left).toEqual(["smp"]);
    // Not yanked from under the screen, nor refetched (it would fail), only stale.
    expect(queryClient.getQueryData(["server", "smp"])).toBeDefined();
    const state = queryClient.getQueryState(["server", "smp"]);
    expect(state?.isInvalidated).toBe(true);
    expect(state?.fetchStatus).toBe("idle");
    // What nothing shows is gone.
    expect(queryClient.getQueryData(["files", "smp", ""])).toBeUndefined();
    stop();
    unlisten();
  });

  it("state changes refetch the server list, once for a burst", () => {
    const spy = vi.spyOn(queryClient, "invalidateQueries");
    onEvent({ type: "state", id: "smp", state: "starting", error: null });
    onEvent({ type: "state", id: "smp", state: "running", error: null });
    onEvent({ type: "state", id: "smp", state: "stopping", error: null });
    const list = () =>
      spy.mock.calls.filter(([f]) => JSON.stringify(f?.queryKey) === '["servers"]').length;
    expect(list()).toBe(0);
    vi.advanceTimersByTime(600);
    expect(list()).toBe(1);
    spy.mockRestore();
  });

  it("console lines go to whoever listens", () => {
    const seen: string[] = [];
    const stop = onConsole("smp", (l) => seen.push(l.text));
    onEvent({ type: "console", id: "smp", line: { seq: 1, source: "server", text: "hi" } });
    onEvent({ type: "console", id: "other", line: { seq: 1, source: "server", text: "no" } });
    stop();
    onEvent({ type: "console", id: "smp", line: { seq: 2, source: "server", text: "gone" } });
    expect(seen).toEqual(["hi"]);
  });

  it("lagged invalidates everything", () => {
    onEvent({ type: "lagged", missed: 10 });
    expect(queryClient.getQueryState(["servers"])?.isInvalidated).toBe(true);
  });

  it("a databases change refreshes the hosts and databases, not the logs", () => {
    queryClient.setQueryData(["db-hosts"], []);
    queryClient.setQueryData(["databases", "list", "smp"], []);
    queryClient.setQueryData(["db-logs", "mariadb"], []);
    onEvent({ type: "databases_changed" });
    expect(queryClient.getQueryState(["db-hosts"])?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(["databases", "list", "smp"])?.isInvalidated).toBe(true);
    expect(queryClient.getQueryState(["db-logs", "mariadb"])?.isInvalidated).toBe(false);
  });

  it("database hosts: state, numbers, jobs", () => {
    queryClient.setQueryData(["db-hosts"], [{ id: "mariadb", state: "running", last_error: null }]);
    onEvent({ type: "db_host_state", id: "mariadb", state: "failed", error: "boom" });
    expect(queryClient.getQueryData<{ state: string }[]>(["db-hosts"])?.[0]).toMatchObject({
      state: "failed",
      last_error: "boom",
    });
    const metrics = {
      id: "mariadb",
      state: "running" as const,
      started_at: null,
      cpu_percent: 1.5,
      memory_mb: 200,
      memory_limit_mb: 512,
      volume_bytes: 1,
      disk_free_bytes: 1,
      disk_total_bytes: 2,
      connections: 3,
      max_connections: 102,
      databases: [],
      at: "2026-12-12T00:00:00Z",
    };
    onEvent({ type: "db_host_stats", id: "mariadb", metrics });
    expect(queryClient.getQueryData(["db-metrics", "mariadb"])).toEqual(metrics);
    const job = {
      job: 7,
      database: "mariadb/a",
      kind: "import" as const,
      file: "/x.sql",
      step: "Importing…",
      done: 10,
      total: 100,
      state: "running" as const,
      error: null,
    };
    // Not fetched yet: left alone.
    onEvent({ type: "database_job", job });
    expect(queryClient.getQueryData(["databases", "jobs", "mariadb/a"])).toBeUndefined();
    queryClient.setQueryData(
      ["databases", "jobs", "mariadb/a"],
      [{ ...job, job: 6, state: "done" }],
    );
    onEvent({ type: "database_job", job });
    onEvent({ type: "database_job", job: { ...job, done: 50 } });
    const jobs = queryClient.getQueryData<{ job: number; done: number }[]>([
      "databases",
      "jobs",
      "mariadb/a",
    ]);
    expect(jobs?.map((j) => [j.job, j.done])).toEqual([
      [7, 50],
      [6, 10],
    ]);
  });
});
