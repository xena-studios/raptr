// An engine's events, kept for the screens. One subscription per machine (one `Live`):
// - state, players, busy and diagnosis patch TanStack Query's cache in place;
// - stats (once a second per running server) live in a small store with a short history,
//   so a chart can draw them without a re-render per tick elsewhere;
// - console lines come on a subscription of their own while a console is open, so the
//   window isn't sent every line of every server (xterm writes them itself);
// - database hosts: their state patches the list, their numbers (while their page is
//   open) go to the metrics query and a history like servers', imports, exports and
//   backups patch their jobs, and alerts show as notices.
import type { Event, Methods, RaptrClient } from "@raptr/protocol";
import type { QueryClient } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { queryClient as localQueryClient } from "./queries";
import { raptr as localRaptr } from "./raptr";
import type { ConsoleLine, ServerDetails, ServerSummary } from "./types";

export interface Sample {
  at: number;
  cpu: number | null;
  memory: number | null;
}

/** A database host's numbers at one moment. */
export interface DbSample {
  at: number;
  cpu: number | null;
  memory: number | null;
  connections: number | null;
}

/** How many seconds of stats each server keeps (a chart's width). */
export const HISTORY = 300;

type DbHost = Methods["db_hosts_list"]["result"][number];
type Job = Methods["database_jobs"]["result"][number];
type DbMetrics = Methods["db_host_metrics"]["result"];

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

/** One machine's events, its cache patches and its stores. */
export class Live {
  private readonly stats = new Map<string, Sample[]>();
  private readonly dbStats = new Map<string, DbSample[]>();
  private readonly statListeners = new Set<() => void>();
  private readonly consoleListeners = new Map<string, Set<(line: ConsoleLine) => void>>();
  private readonly consoleSubscriptions = new Map<string, () => void>();
  private readonly lagListeners = new Set<() => void>();
  private readonly deletedListeners = new Set<(id: string) => void>();
  private readonly outputListeners = new Set<(machine: string, line: string) => void>();
  private serversTimer: ReturnType<typeof setTimeout> | undefined;
  private lastLagRefetch = 0;
  private stop: (() => void) | undefined;

  constructor(
    private readonly raptr: RaptrClient,
    private readonly queryClient: QueryClient,
    /** Said before a database alert's title, for another machine's ("box: "). */
    private readonly prefix = "",
  ) {}

  /** Starts listening (once). The subscription lasts until {@link Live.close}. */
  start(): void {
    if (this.stop) return;
    this.stop = this.raptr.subscribe((e) => this.onEvent(e), { console: false, stats: true });
  }

  /** Stops listening (the machine was removed). */
  close(): void {
    this.stop?.();
    this.stop = undefined;
    for (const stop of this.consoleSubscriptions.values()) stop();
    this.consoleSubscriptions.clear();
    clearTimeout(this.serversTimer);
  }

  /** Called when a server is deleted (here or elsewhere: the CLI, an AI tool). */
  onServerDeleted = (listener: (id: string) => void): (() => void) => {
    this.deletedListeners.add(listener);
    return () => this.deletedListeners.delete(listener);
  };

  /** Lines from a command run on a machine over SSH (machine_install, machine_update). */
  onMachineOutput = (listener: (machine: string, line: string) => void): (() => void) => {
    this.outputListeners.add(listener);
    return () => this.outputListeners.delete(listener);
  };

  /** Called when events were dropped (console lines are the first to go). */
  onLagged = (listener: () => void): (() => void) => {
    this.lagListeners.add(listener);
    return () => this.lagListeners.delete(listener);
  };

  private patchServer(id: string, patch: Partial<ServerSummary & ServerDetails>) {
    this.queryClient.setQueryData<ServerSummary[]>(["servers"], (list) =>
      list?.map((s) => (s.id === id ? { ...s, ...patch } : s)),
    );
    this.queryClient.setQueryData<ServerDetails>(["server", id], (s) =>
      s ? { ...s, ...patch } : s,
    );
  }

  /** Applies one engine event to the cache and the stores. */
  onEvent = (event: Event): void => {
    const queryClient = this.queryClient;
    switch (event.type) {
      case "link_changed":
        // Linked to Raptr Cloud, connected or unlinked: hello says which Cloud machine
        // this engine is, and the account's machines list changes with it.
        for (const key of [["link-status"], ["hello"], ["cloud", "machines"]])
          void queryClient.invalidateQueries({ queryKey: key });
        break;
      case "machines_changed":
        void queryClient.invalidateQueries({ queryKey: ["machines"] });
        break;
      case "machine_output":
        for (const l of this.outputListeners) l(event.machine, event.line);
        break;
      case "servers_changed":
        // A server's config changed (settings, schedules, a rename) or one came or went.
        for (const key of ["servers", "server", "server-settings", "schedules", "network"]) {
          void queryClient.invalidateQueries({ queryKey: [key] });
        }
        break;
      case "server_deleted": {
        this.stats.delete(event.id);
        // Everything cached about it: ["server", id], ["files", id, path], … What no screen
        // shows goes; what one shows (its page, open when it was deleted elsewhere) is only
        // marked stale, without a refetch that would fail, while the page leaves.
        const about = (q: { queryKey: readonly unknown[] }) => q.queryKey[1] === event.id;
        queryClient.removeQueries({ predicate: about, type: "inactive" });
        void queryClient.invalidateQueries({ predicate: about, refetchType: "none" });
        void queryClient.invalidateQueries({ queryKey: ["servers"] });
        for (const l of this.deletedListeners) l(event.id);
        break;
      }
      case "state":
        this.patchServer(event.id, {
          state: event.state,
          ...(event.error ? { last_error: event.error } : {}),
        });
        // A list fetched while the state changed can land after the patch with the old
        // state: fetch it again, once for a burst of changes (a network starting).
        this.refreshServersSoon();
        // Details (address, memory, the diagnosis) change with the state.
        void queryClient.invalidateQueries({ queryKey: ["server", event.id] });
        // Whether it runs decides what the players and worlds tabs allow.
        void queryClient.invalidateQueries({ queryKey: ["players", event.id] });
        void queryClient.invalidateQueries({ queryKey: ["worlds", event.id] });
        // A sync waiting for its next start happens then (only the link, not the preview).
        void queryClient.invalidateQueries({ queryKey: ["blueprint", event.id], exact: true });
        if (event.state !== "running") {
          this.pushSample(event.id, { at: Date.now(), cpu: null, memory: null });
        }
        break;
      case "players":
        this.patchServer(event.id, { players: event.players });
        void queryClient.invalidateQueries({ queryKey: ["players", event.id] });
        break;
      case "busy":
        this.patchServer(event.id, { busy: event.busy });
        break;
      case "diagnosis":
        this.patchServer(event.id, { diagnosis: event.diagnosis });
        break;
      case "java_hint":
        this.patchServer(event.id, { java_needed: event.major });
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
        this.pushSample(event.id, {
          at: Date.now(),
          cpu: event.cpu_percent,
          memory: event.memory_mb,
        });
        break;
      case "console":
        for (const listener of this.consoleListeners.get(event.id) ?? []) listener(event.line);
        break;
      case "db_host_state":
        queryClient.setQueryData<DbHost[]>(["db-hosts"], (list) =>
          list?.map((h) =>
            h.id === event.id ? { ...h, state: event.state, last_error: event.error } : h,
          ),
        );
        void queryClient.invalidateQueries({ queryKey: ["db-activity", event.id] });
        void queryClient.invalidateQueries({ queryKey: ["db-metrics", event.id] });
        if (event.state !== "running") this.pushDbSample(event.id, null);
        break;
      case "db_host_stats":
        queryClient.setQueryData(["db-metrics", event.id], event.metrics);
        this.pushDbSample(event.id, event.metrics);
        break;
      case "database_job": {
        const { job } = event;
        // The database's imports and exports (a host's backups are under its id).
        const key =
          job.kind === "backup" ? ["db-jobs", job.database] : ["databases", "jobs", job.database];
        // Only lists already fetched: a list made from one event would hide the others.
        queryClient.setQueryData<Job[]>(key, (list) =>
          list
            ? [job, ...list.filter((j) => j.job !== job.job)].sort((a, b) => b.job - a.job)
            : list,
        );
        if (job.state !== "running" && job.kind === "backup")
          void queryClient.invalidateQueries({ queryKey: ["db-activity", job.database] });
        break;
      }
      case "db_alert": {
        const name =
          queryClient.getQueryData<DbHost[]>(["db-hosts"])?.find((h) => h.id === event.id)?.name ??
          event.id;
        if (event.ok) toast.success(`${this.prefix}${name} is fine again`, event.text);
        else toast.error(`${this.prefix}${name} needs a look`, event.text);
        void queryClient.invalidateQueries({ queryKey: ["db-activity", event.id] });
        break;
      }
      case "lagged": {
        // Events were dropped: fetch the engine's state again rather than trust the cache
        // (not what comes from the internet, like add-on searches, and at most every few
        // seconds, since a console flood lags again and again), and let consoles fetch the
        // lines they missed.
        const now = Date.now();
        if (now - this.lastLagRefetch > 3000) {
          this.lastLagRefetch = now;
          void queryClient.invalidateQueries({
            predicate: (q) => ENGINE_STATE.has(String(q.queryKey[0])),
          });
        }
        for (const l of this.lagListeners) l();
        break;
      }
    }
  };

  /** Refetches the server list a moment from now (once, however many ask meanwhile). */
  private refreshServersSoon() {
    if (this.serversTimer !== undefined) return;
    this.serversTimer = setTimeout(() => {
      this.serversTimer = undefined;
      void this.queryClient.invalidateQueries({ queryKey: ["servers"], exact: true });
    }, 500);
  }

  private pushSample(id: string, sample: Sample) {
    const list = this.stats.get(id) ?? [];
    const next = [...list, sample];
    if (next.length > HISTORY) next.splice(0, next.length - HISTORY);
    this.stats.set(id, next);
    for (const l of this.statListeners) l();
  }

  private pushDbSample(id: string, m: DbMetrics | null) {
    const list = this.dbStats.get(id) ?? [];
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
    this.dbStats.set(id, next);
    for (const l of this.statListeners) l();
  }

  /** Every console line `id` prints from now on. The first listener for a server opens a
   * subscription to its console lines; the last one to leave closes it. */
  onConsole = (id: string, listener: (line: ConsoleLine) => void): (() => void) => {
    let set = this.consoleListeners.get(id);
    if (!set) {
      set = new Set();
      this.consoleListeners.set(id, set);
    }
    set.add(listener);
    if (!this.consoleSubscriptions.has(id)) {
      const stop = this.raptr.subscribe(
        (event) => {
          if (event.type === "console" && event.id === id) this.onEvent(event);
          else if (event.type === "lagged") for (const l of this.lagListeners) l();
        },
        { servers: [id], console: true, stats: false },
      );
      this.consoleSubscriptions.set(id, stop);
    }
    return () => {
      set.delete(listener);
      if (set.size === 0) {
        this.consoleListeners.delete(id);
        this.consoleSubscriptions.get(id)?.();
        this.consoleSubscriptions.delete(id);
      }
    };
  };

  /** For useSyncExternalStore: re-renders on each new sample. */
  subscribeStats = (listener: () => void): (() => void) => {
    this.statListeners.add(listener);
    return () => this.statListeners.delete(listener);
  };

  /** A server's recent stats. */
  statsOf(id: string): Sample[] {
    return this.stats.get(id) ?? none;
  }

  /** A database host's recent numbers (while its page is open). */
  dbStatsOf(id: string): DbSample[] {
    return this.dbStats.get(id) ?? noDb;
  }
}

const none: Sample[] = [];
const noDb: DbSample[] = [];

/** This computer's engine's events. */
export const localLive = new Live(localRaptr, localQueryClient);

// This computer's, by name (the tests use these).
export const onEvent = localLive.onEvent;
export const onConsole = localLive.onConsole;
export const onServerDeleted = localLive.onServerDeleted;
export const onLagged = localLive.onLagged;

/** Starts listening to this computer's engine (once). */
export function startLive(): void {
  localLive.start();
}
