// The app's clients, one per machine. Inside the desktop app they talk to the engines
// through Tauri (this computer's in the same process, others over the app's SSH
// connections); in a plain browser (`pnpm app`) they run against the fake engines, so
// every screen can be built and tried without Rust. `?fake` forces the fake ones.
import { LOCAL, type Machines, RaptrClient, type Transport } from "@raptr/protocol";

export const inDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Running against the made-up test servers rather than a real engine. */
export const usingFake =
  !inDesktop ||
  (typeof location !== "undefined" && new URLSearchParams(location.search).has("fake"));

async function load(): Promise<Machines> {
  if (!usingFake) {
    const { tauriMachines } = await import("@raptr/protocol/tauri");
    return tauriMachines();
  }
  const { FakeEngine, FakeMachines } = await import("@raptr/protocol/fake");
  // `?machines` starts with the made-up machine "box" already added (dev mode).
  const withBox =
    typeof location !== "undefined" && new URLSearchParams(location.search).has("machines");
  const fleet = new FakeMachines(new FakeEngine(), { added: withBox });
  // For the performance and machine tests (e2e): floods a console, takes a machine
  // offline. `globalThis`, not `window`: the unit tests load this module in Node.
  const g = globalThis as unknown as { __raptrFake?: unknown; __raptrMachines?: unknown };
  g.__raptrFake = fleet.local;
  g.__raptrMachines = fleet;
  return fleet;
}

/** Every machine's connection (loaded lazily, so the fake engine never ships in the
 *  desktop bundle's first chunk). */
export const machines: Promise<Machines> = load();

/** Waits for the machine's transport. */
function lazy(machine: string): Transport {
  const transport = machines.then((m) => m.transport(machine));
  return {
    call: async (method, params) => (await transport).call(method, params),
    subscribe(filter, onEvent) {
      let stop: (() => void) | undefined;
      let stopped = false;
      void transport.then((t) => {
        if (!stopped) stop = t.subscribe(filter, onEvent);
      });
      return () => {
        stopped = true;
        stop?.();
      };
    },
  };
}

/** This computer's engine. */
export const raptr = new RaptrClient(lazy(LOCAL));

const clients = new Map<string, RaptrClient>([[LOCAL, raptr]]);

/** The client for a machine's engine. */
export function clientFor(machine: string): RaptrClient {
  let client = clients.get(machine);
  if (!client) {
    client = new RaptrClient(lazy(machine));
    clients.set(machine, client);
  }
  return client;
}

/** Forgets a removed machine's client and connection. */
export function forgetClient(machine: string): void {
  if (machine === LOCAL) return;
  clients.delete(machine);
  void machines.then((m) => m.forget(machine));
}
