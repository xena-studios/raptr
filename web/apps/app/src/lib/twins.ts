// Machines reachable both ways: an SSH machine whose engine is linked to Raptr Cloud is
// the same engine as one of the account's Cloud machines (its `hello` says which, in
// `link_machine_id`). The sidebar shows it once, the preferred way (SSH unless set
// otherwise in Settings → Raptr Cloud) while that works, else the other way.
import { useSyncExternalStore } from "react";

/** SSH machine id → the Cloud machine id of the same engine. */
let links = new Map<string, string>();
const listeners = new Set<() => void>();

/** What an SSH machine's `hello` said. */
export function noteHello(machine: string, hello: unknown): void {
  const linked = (hello as { link_machine_id?: unknown } | undefined)?.link_machine_id;
  const id = typeof linked === "string" && linked ? linked : null;
  if ((links.get(machine) ?? null) === id) return;
  links = new Map(links);
  if (id) links.set(machine, id);
  else links.delete(machine);
  for (const l of listeners) l();
}

export function useTwins(): Map<string, string> {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => links,
  );
}

export type Prefer = "ssh" | "cloud";
const PREFER_KEY = "raptr.machines.prefer";
let prefer: Prefer = (() => {
  try {
    return localStorage.getItem(PREFER_KEY) === "cloud" ? "cloud" : "ssh";
  } catch {
    return "ssh";
  }
})();
const preferListeners = new Set<() => void>();

export function setPrefer(next: Prefer): void {
  prefer = next;
  try {
    localStorage.setItem(PREFER_KEY, next);
  } catch {
    // Not remembered.
  }
  for (const l of preferListeners) l();
}

/** Which way to reach a machine reachable both ways. */
export function usePrefer(): Prefer {
  return useSyncExternalStore(
    (l) => {
      preferListeners.add(l);
      return () => preferListeners.delete(l);
    },
    () => prefer,
  );
}

/** Whether to show a machine whose twin is `twin`: the preferred way unless only the
 *  other way works now. */
export function shown(
  kind: "ssh" | "cloud",
  usable: boolean,
  twinUsable: boolean,
  preferred: Prefer,
): boolean {
  const isPreferred = kind === preferred;
  return isPreferred ? usable || !twinUsable : !twinUsable && usable;
}
