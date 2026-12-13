// The desktop app's transport: Tauri commands into the engine in the same process, or,
// for another machine, into the desktop app's SSH connection to it (`ssh box raptr
// proxy`; the web view never runs `ssh` itself). `rpc` runs one method; `subscribe`
// streams events over a Channel until `unsubscribe`.
import { Channel, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Event, SubscribeParams } from "./gen/protocol";
import { type ConnectionState, LOCAL, MachineStates, type Machines } from "./machines";
import { type Transport, toRpcError, type Unsubscribe } from "./transport";

export function tauriTransport(machine: string = LOCAL): Transport {
  return {
    async call(method, params) {
      try {
        return await invoke("rpc", { machine, method, params });
      } catch (error) {
        throw toRpcError(error);
      }
    },
    subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe {
      const channel = new Channel<Event>();
      channel.onmessage = onEvent;
      let stopped = false;
      // If subscribing fails (the engine still starting, the machine offline), try again
      // rather than run the whole session without events.
      const attempt = (wait: number): Promise<number | null> =>
        invoke<number>("subscribe", { machine, filter, channel }).catch(async (error: unknown) => {
          if (stopped) return null;
          if (machine === LOCAL)
            console.warn("couldn't subscribe to the engine's events; trying again", error);
          await new Promise((r) => setTimeout(r, wait));
          return stopped ? null : attempt(Math.min(wait * 2, 10_000));
        });
      const id = attempt(500);
      return () => {
        stopped = true;
        void id.then((sub) => sub != null && invoke("unsubscribe", { machine, id: sub }));
      };
    },
  };
}

interface StatePayload {
  machine: string;
  state: ConnectionState;
}

/** Every machine's transport, and their connection states (the `machine-state` event). */
export function tauriMachines(): Machines {
  const states = new MachineStates();
  const transports = new Map<string, Transport>();
  void listen<StatePayload>("machine-state", (e) => states.set(e.payload.machine, e.payload.state));
  return {
    transport(machine) {
      let t = transports.get(machine);
      if (!t) {
        t = tauriTransport(machine);
        transports.set(machine, t);
      }
      return t;
    },
    state: (machine) => states.get(machine),
    onState(machine, listener) {
      if (machine !== LOCAL)
        void invoke<ConnectionState>("machine_state", { machine })
          .then((s) => states.set(machine, s))
          .catch(() => {});
      return states.on(machine, listener);
    },
    async reconnect(machine) {
      await invoke("machine_reconnect", { machine });
    },
    forget(machine) {
      transports.delete(machine);
      states.delete(machine);
      void invoke("machine_forget", { machine }).catch(() => {});
    },
  };
}
