// The engine's events, kept for the screens. One subscription for the whole app:
// - state, players, busy and diagnosis patch TanStack Query's cache in place;
// - stats (once a second per running server) live in a small store with a short history,
//   so a chart can draw them without a re-render per tick elsewhere;
// - console lines go straight to whoever shows that console (xterm writes them itself).
import type { Event } from "@raptr/protocol";
import { useSyncExternalStore } from "react";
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
    case "server_deleted":
      stats.delete(event.id);
      // Everything cached about it: ["server", id], ["files", id, path], …
      queryClient.removeQueries({ predicate: (q) => q.queryKey[1] === event.id });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
      break;
    case "state":
      patchServer(event.id, {
        state: event.state,
        ...(event.error ? { last_error: event.error } : {}),
      });
      // Details (address, memory, the diagnosis) change with the state.
      void queryClient.invalidateQueries({ queryKey: ["server", event.id] });
      // Whether it runs decides what the players and worlds tabs allow.
      void queryClient.invalidateQueries({ queryKey: ["players", event.id] });
      void queryClient.invalidateQueries({ queryKey: ["worlds", event.id] });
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
    case "activity":
      // Schedule runs are recorded here too.
      void queryClient.invalidateQueries({ queryKey: ["activity", event.id] });
      void queryClient.invalidateQueries({ queryKey: ["schedules", event.id] });
      break;
    case "stats":
      patchServer(event.id, { cpu_percent: event.cpu_percent, memory_mb: event.memory_mb });
      pushSample(event.id, { at: Date.now(), cpu: event.cpu_percent, memory: event.memory_mb });
      break;
    case "console":
      for (const listener of consoleListeners.get(event.id) ?? []) listener(event.line);
      break;
    case "lagged":
      // Events were dropped: fetch everything again rather than trust the cache, and
      // let consoles fetch the lines they missed.
      void queryClient.invalidateQueries();
      for (const l of lagListeners) l();
      break;
  }
}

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
  raptr.subscribe(onEvent, { console: true, stats: true });
}

/** Every console line `id` prints from now on. */
export function onConsole(id: string, listener: (line: ConsoleLine) => void): () => void {
  let set = consoleListeners.get(id);
  if (!set) {
    set = new Set();
    consoleListeners.set(id, set);
  }
  set.add(listener);
  return () => set.delete(listener);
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
