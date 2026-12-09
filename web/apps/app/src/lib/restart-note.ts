// Servers whose config changed while they ran: the change waits for a restart, and the
// server's header says so (with Restart) until the server stops or restarts.
import { useSyncExternalStore } from "react";

const waiting = new Set<string>();
const listeners = new Set<() => void>();

function emit() {
  for (const l of listeners) l();
}

export function noteRestart(id: string): void {
  if (waiting.has(id)) return;
  waiting.add(id);
  emit();
}

export function clearRestart(id: string): void {
  if (waiting.delete(id)) emit();
}

export function useRestartNeeded(id: string): boolean {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => waiting.has(id),
  );
}
