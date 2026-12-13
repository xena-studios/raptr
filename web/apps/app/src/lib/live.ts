// The engine's events, kept for the screens. One subscription for the whole app:
// - state, players, busy and diagnosis patch TanStack Query's cache in place;
// - stats (once a second per running server) live in a small store with a short history,
//   so a chart can draw them without a re-render per tick elsewhere;
// - console lines come on a subscription of their own while a console is open, so the
//   window isn't sent every line of every server (xterm writes them itself);
// - database hosts: their state patches the list, their numbers (while their page is
//   open) go to the metrics query and a history like servers', imports, exports and
//   backups patch their jobs, and alerts show as notices.
import type { Event, Methods } from "@raptr/protocol";
import { useSyncExternalStore } from "react";
import { toast } from "@/components/ui/toast";
import { queryClient } from "./queries";
import { raptr } from "./raptr";
import type { ConsoleLine, ServerDetails, ServerSummary } from "./types";

export interface Sample {
  at: number;
  cpu: number | null;
  memory: number | null;
}

/** How many seconds of stats each server keeps (a chart's width). */
export const HISTORY = 300;

const stats = new Map<string, Sample[]>();
const statListeners = new Set<() => void>();
const consoleListeners = new Map<string, Set<(line: ConsoleLine) => void>>();
const lagListeners = new Set<() => void>();

const deletedListeners = new Set<(id: string) => void>();

/** Called when a server is deleted (here or elsewhere: the CLI, an AI tool). */
export function onServerDeleted(listener: (id: string) => void): () => void {
  deletedListeners.add(listener);
  return () => deletedListeners.delete(listener);
}

/** Called when events were dropped (console lines are the first to go). */
export function onLagged(listener: () => void): () => void {
  lagListeners.add(listener);
  return () => lagListeners.delete(listener);
}

function patchServer(id: string, patch: Partial<ServerSummary & ServerDetails>) {
  queryClient.setQueryData<ServerSummary[]>(["servers"], (list) =>
    list?.map((s) => (s.id === id ? { ...s, ...patch } : s)),
  );
  queryClient.setQueryData<ServerDetails>(["server", id], (s) => (s ? { ...s, ...patch } : s));
}

/** Applies one engine event to the cache and the stores (exported for tests). */
export function onEvent(event: Event) {
  switch (event.type) {
    case "servers_changed":
      // A server's config changed (settings, schedules, a rename) or one came or went.
      for (const key of ["servers", "server", "server-settings", "schedules", "network"]) {
        void queryClient.invalidateQueries({ queryKey: [key] });
      }
      break;
    case "server_deleted": {
      stats.delete(event.id);
      // Everything cached about it: ["server", id], ["files", id, path], … What no screen
      // shows goes; what one shows (its page, open when it was deleted elsewhere) is only
      // marked stale, without a refetch that would fail, while the page leaves.
      const about = (q: { queryKey: readonly unknown[] }) => q.queryKey[1] === event.id;
      queryClient.removeQueries({ predicate: about, type: "inactive" });
      void queryClient.invalidateQueries({ predicate: about, refetchType: "none" });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
      for (const l of deletedListeners) l(event.id);
      break;
    }
    case "state":
      patchServer(event.id, {
        state: event.state,
        ...(event.error ? { last_error: event.error } : {}),
      });
      // A list fetched while the state changed can land after the patch with the old
      // state: fetch it again, once for a burst of changes (a network starting).
      refreshServersSoon();
      // Details (address, memory, the diagnosis) change with the state.
      void queryClient.invalidateQueries({ queryKey: ["server", event.id] });
      // Whether it runs decides what the players and worlds tabs allow.
      void queryClient.invalidateQueries({ queryKey: ["players", event.id] });
      void queryClient.invalidateQueries({ queryKey: ["worlds", event.id] });
      // A sync waiting for its next start happens then (only the link, not the preview).
      void queryClient.invalidateQueries({ queryKey: ["blueprint", event.id], exact: true });
      if (event.state !== "running") {
        pushSample(event.id, { at: Date.now(), cpu: null, memory: null });
      }
      break;
    case "players":
      patchServer(event.id, { players: event.players });
      void queryClient.invalidateQueries({ queryKey: ["players", event.id] });
      break;
    case "busy":
      patchServer(event.id, { busy: event.busy });
      break;
    case "diagnosis":
      patchServer(event.id, { diagnosis: event.diagnosis });
      break;
    case "java_hint":
      patchServer(event.id, { java_needed: event.major });
      break;
    case "backups_changed":
      void queryClient.invalidateQueries({ queryKey: ["backups", event.id] });
      break;
    case "databases_changed":
      // A host or database came, went or changed (its state, links, password).
      void queryClient.invalidateQueries({ queryKey: ["db-hosts"] });
      void queryClient.invalidateQueries({ queryKey: ["databases"] });
      // A blueprint's shared databases show on its servers' links (not their previews,
      // which fetch the repo).
      void queryClient.invalidateQueries({
        predicate: (q) => q.queryKey[0] === "blueprint" && q.queryKey.length === 2,
      });
      break;
    case "activity":
      // Schedule runs are recorded here too.
      void queryClient.invalidateQueries({ queryKey: ["activity", event.id] });
      void queryClient.invalidateQueries({ queryKey: ["schedules", event.id] });
      break;
    case "stats":
      // Only the stats store: patching the server queries every second would re-render
      // every screen showing a server. The console tab reads the latest sample.
      pushSample(event.id, { at: Date.now(), cpu: event.cpu_percent, memory: event.memory_mb });
      break;
    case "console":
      for (const listener of consoleListeners.get(event.id) ?? []) listener(event.line);
      break;
    case "db_host_state":
      queryClient.setQueryData<DbHost[]>(["db-hosts"], (list) =>
        list?.map((h) =>
          h.id === event.id ? { ...h, state: event.state, last_error: event.error } : h,
        ),
      );
      void queryClient.invalidateQueries({ queryKey: ["db-activity", event.id] });
      void queryClient.invalidateQueries({ queryKey: ["db-metrics", event.id] });
      if (event.state !== "running") pushDbSample(event.id, null);
      break;
    case "db_host_stats":
      queryClient.setQueryData(["db-metrics", event.id], event.metrics);
      pushDbSample(event.id, event.metrics);
      break;
    case "database_job": {
      const { job } = event;
      // The database's imports and exports (a host's backups are under its id).
      const key =
        job.kind === "backup" ? ["db-jobs", job.database] : ["databases", "jobs", job.database];
      // Only lists already fetched: a list made from one event would hide the others.
      queryClient.setQueryData<Job[]>(key, (list) =>
        list ? [job, ...list.filter((j) => j.job !== job.job)].sort((a, b) => b.job - a.job) : list,
      );
      if (job.state !== "running" && job.kind === "backup")
        void queryClient.invalidateQueries({ queryKey: ["db-activity", job.database] });
      break;
    }
    case "db_alert": {
      const name =
        queryClient.getQueryData<DbHost[]>(["db-hosts"])?.find((h) => h.id === event.id)?.name ??
        event.id;
      if (event.ok) toast.success(`${name} is fine again`, event.text);
      else toast.error(`${name} needs a look`, event.text);
      void queryClient.invalidateQueries({ queryKey: ["db-activity", event.id] });
      break;
    }
    case "lagged": {
      // Events were dropped: fetch the engine's state again rather than trust the cache
      // (not what comes from the internet, like add-on searches, and at most every few
      // seconds, since a console flood lags again and again), and let consoles fetch the
      // lines they missed.
      const now = Date.now();
      if (now - lastLagRefetch > 3000) {
        lastLagRefetch = now;
        void queryClient.invalidateQueries({
          predicate: (q) => ENGINE_STATE.has(String(q.queryKey[0])),
        });
      }
      for (const l of lagListeners) l();
      break;
    }
  }
}

let serversTimer: ReturnType<typeof setTimeout> | undefined;

/** Refetches the server list a moment from now (once, however many ask meanwhile). */
function refreshServersSoon() {
  if (serversTimer !== undefined) return;
  serversTimer = setTimeout(() => {
    serversTimer = undefined;
    void queryClient.invalidateQueries({ queryKey: ["servers"], exact: true });
  }, 500);
}

/** The queries that mirror the engine's own state, refetched after a lag. */
const ENGINE_STATE = new Set([
  "servers",
  "server",
  "server-settings",
  "players",
  "worlds",
  "backups",
  "activity",
  "schedules",
  "files",
  "trash",
  "config",
  "network",
  "addons",
  "db-hosts",
  "databases",
  "db-metrics",
  "db-activity",
  "db-jobs",
]);
let lastLagRefetch = 0;

function pushSample(id: string, sample: Sample) {
  const list = stats.get(id) ?? [];
  const next = [...list, sample];
  if (next.length > HISTORY) next.splice(0, next.length - HISTORY);
  stats.set(id, next);
  for (const l of statListeners) l();
}

let started = false;

/** Starts listening (once). The subscription lasts as long as the window. */
export function startLive(): void {
  if (started) return;
  started = true;
  raptr.subscribe(onEvent, { console: false, stats: true });
}

const consoleSubscriptions = new Map<string, () => void>();

/** Every console line `id` prints from now on. The first listener for a server opens a
 * subscription to its console lines; the last one to leave closes it. */
export function onConsole(id: string, listener: (line: ConsoleLine) => void): () => void {
  let set = consoleListeners.get(id);
  if (!set) {
    set = new Set();
    consoleListeners.set(id, set);
  }
  set.add(listener);
  if (!consoleSubscriptions.has(id)) {
    const stop = raptr.subscribe(
      (event) => {
        if (event.type === "console" && event.id === id) onEvent(event);
        else if (event.type === "lagged") for (const l of lagListeners) l();
      },
      { servers: [id], console: true, stats: false },
    );
    consoleSubscriptions.set(id, stop);
  }
  return () => {
    set.delete(listener);
    if (set.size === 0) {
      consoleListeners.delete(id);
      consoleSubscriptions.get(id)?.();
      consoleSubscriptions.delete(id);
    }
  };
}

type DbHost = Methods["db_hosts_list"]["result"][number];
type Job = Methods["database_jobs"]["result"][number];
type DbMetrics = Methods["db_host_metrics"]["result"];

/** A database host's numbers at one moment. */
export interface DbSample {
  at: number;
  cpu: number | null;
  memory: number | null;
  connections: number | null;
}

const dbStats = new Map<string, DbSample[]>();

function pushDbSample(id: string, m: DbMetrics | null) {
  const list = dbStats.get(id) ?? [];
  const next = [
    ...list,
    {
      at: Date.now(),
      cpu: m?.cpu_percent ?? null,
      memory: m?.memory_mb ?? null,
      connections: m?.connections ?? null,
    },
  ];
  if (next.length > HISTORY) next.splice(0, next.length - HISTORY);
  dbStats.set(id, next);
  for (const l of statListeners) l();
}

const noDb: DbSample[] = [];

/** A database host's recent numbers (while its page is open); re-renders on each. */
export function useDbStats(id: string): DbSample[] {
  return useSyncExternalStore(
    (l) => {
      statListeners.add(l);
      return () => statListeners.delete(l);
    },
    () => dbStats.get(id) ?? noDb,
  );
}

const none: Sample[] = [];

/** A server's recent stats; re-renders on each new sample. */
export function useStats(id: string): Sample[] {
  return useSyncExternalStore(
    (l) => {
      statListeners.add(l);
      return () => statListeners.delete(l);
    },
    () => stats.get(id) ?? none,
  );
}
