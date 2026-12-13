// Machines: the engines one app talks to. "local" is the engine on this computer (in the
// desktop app's own process); others are computers reached over SSH (`ssh box raptr
// proxy`), each with its own connection, kept by the desktop app.
import type { Transport, Unsubscribe } from "./transport";

/** The machine id of the engine on this computer. */
export const LOCAL = "local";

/** How the connection to a machine is doing. */
export type ConnectionState =
  | { state: "connecting" }
  | { state: "connected" }
  | { state: "reconnecting"; reason?: string }
  | { state: "offline"; reason: string }
  /** SSH works, but `raptr` isn't installed there. */
  | { state: "not_installed" }
  /** Raptr is installed there, but `raptr serve` isn't running. */
  | { state: "not_running" }
  /** Connected, but one side is too old for the other (see `compatible`). */
  | { state: "update_needed" };

export type ConnectionStateName = ConnectionState["state"];

/** Whether calls can go through in this state. */
export function isUsable(state: ConnectionState): boolean {
  return state.state === "connected" || state.state === "update_needed";
}

/** A connection per machine, and how each one is doing. */
export interface Machines {
  /** The machine's transport: calls and events go to its engine. */
  transport(machine: string): Transport;
  /** How the machine's connection is doing now. */
  state(machine: string): ConnectionState;
  /** Called with each change of the machine's connection. */
  onState(machine: string, listener: (state: ConnectionState) => void): Unsubscribe;
  /** Drops the machine's connection and connects again now. */
  reconnect(machine: string): Promise<void>;
  /** Forgets the machine's connection (it was removed). */
  forget(machine: string): void;
}

/**
 * Keeps each machine's last state and tells listeners, for {@link Machines}
 * implementations.
 */
export class MachineStates {
  private readonly states = new Map<string, ConnectionState>();
  private readonly listeners = new Map<string, Set<(state: ConnectionState) => void>>();

  get(machine: string): ConnectionState {
    if (machine === LOCAL) return { state: "connected" };
    return this.states.get(machine) ?? { state: "connecting" };
  }

  set(machine: string, state: ConnectionState): void {
    const before = this.states.get(machine);
    if (before && JSON.stringify(before) === JSON.stringify(state)) return;
    this.states.set(machine, state);
    for (const l of [...(this.listeners.get(machine) ?? [])]) l(state);
  }

  delete(machine: string): void {
    this.states.delete(machine);
  }

  on(machine: string, listener: (state: ConnectionState) => void): Unsubscribe {
    let set = this.listeners.get(machine);
    if (!set) {
      set = new Set();
      this.listeners.set(machine, set);
    }
    set.add(listener);
    return () => {
      set.delete(listener);
    };
  }
}
