// The optimizer's last answers for each server, kept in this browser so the next run
// starts from them and the Config tab can say what the server is tuned for.
import { useSyncExternalStore } from "react";
import type { Answers, Machine } from "./plan";

const key = (id: string) => `raptr.tuning.${id}`;
const listeners = new Set<() => void>();
const cache = new Map<string, Answers | null>();

function read(id: string): Answers | null {
  if (cache.has(id)) return cache.get(id) ?? null;
  let a: Answers | null = null;
  try {
    const raw = localStorage.getItem(key(id));
    a = raw ? (JSON.parse(raw) as Answers) : null;
  } catch {
    a = null;
  }
  cache.set(id, a);
  return a;
}

export function saveAnswers(id: string, a: Answers): void {
  cache.set(id, a);
  try {
    localStorage.setItem(key(id), JSON.stringify(a));
  } catch {
    // Remembering is a convenience.
  }
  for (const l of listeners) l();
}

export function useAnswers(id: string): Answers | null {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => read(id),
  );
}

/** Raptr runs servers on this computer: a first guess from its cores. */
export function guessMachine(): Machine {
  const cores = typeof navigator !== "undefined" ? navigator.hardwareConcurrency || 4 : 4;
  return cores <= 4 ? "small" : cores <= 10 ? "medium" : "large";
}
