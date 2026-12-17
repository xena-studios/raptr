// The app's clients, one per machine. Inside the desktop app they talk to the engines
// through Tauri (this computer's in the same process, others over the app's SSH or Raptr
// Cloud connections, both run in Rust). The web app (cloud.raptr.dev) has no engine of its
// own: its machines are Raptr Cloud's, each a `websocket` session run in the page. In a
// plain browser (`pnpm app`) they run against the fake engines and the fake Cloud, so
// every screen can be built and tried without Rust. `?fake` forces the fake ones.
import {
  CloudMachines,
  type ConnectionState,
  isCloudMachine,
  LOCAL,
  type Machines,
  RaptrClient,
  type Transport,
} from "@raptr/protocol";
import { cloudBackend } from "./cloud-api";
import { appVersion, inDesktop, usingFake, webBuild } from "./mode";
import { webLocal } from "./web-local";

export { inDesktop, usingFake, webBuild };

/**
 * One Machines from two: Raptr Cloud's machines (ids with an underscore, `mch_…`) go to
 * `cloud`, every other one (this computer, SSH machines) to `primary`.
 */
function route(primary: Machines, cloud: Machines): Machines {
  const pick = (machine: string) => (isCloudMachine(machine) ? cloud : primary);
  return {
    transport: (machine) => pick(machine).transport(machine),
    state: (machine): ConnectionState => pick(machine).state(machine),
    onState: (machine, listener) => pick(machine).onState(machine, listener),
    reconnect: (machine) => pick(machine).reconnect(machine),
    forget: (machine) => pick(machine).forget(machine),
  };
}

/** The web app's "this computer": no engine, only app settings (lib/web-local.ts). */
function webPrimary(local: Transport): Machines {
  const connected: ConnectionState = { state: "connected" };
  return {
    transport: () => local,
    state: () => connected,
    onState: () => () => {},
    reconnect: async () => {},
    forget: () => {},
  };
}

// The web app's build has no fake engine: this is spelled out here (not imported) so the
// bundler sees a constant and drops loadFake and its chunk.
const fakeShips = !(import.meta.env.VITE_RAPTR_WEB === "1" && import.meta.env.PROD);

async function load(): Promise<Machines> {
  if (fakeShips && usingFake) return loadFake();
  if (inDesktop) {
    // Rust runs every connection, Raptr Cloud's too.
    const { tauriMachines } = await import("@raptr/protocol/tauri");
    return tauriMachines();
  }
  const backend = await cloudBackend;
  const cloud = new CloudMachines(backend.source as NonNullable<typeof backend.source>, {
    appVersion,
  });
  return route(webPrimary(webLocal(appVersion)), cloud);
}

/** The made-up engines and Cloud (dev mode and e2e; never in the web app's build). */
async function loadFake(): Promise<Machines> {
  const { FakeEngine, FakeMachines } = await import("@raptr/protocol/fake");
  const params = typeof location === "undefined" ? null : new URLSearchParams(location.search);
  // `?machines` starts with the made-up machine "box" already added (dev mode).
  const withBox = params?.has("machines") ?? false;
  const fleet = new FakeMachines(new FakeEngine(), { added: withBox });
  const backend = await cloudBackend;
  fleet.cloud = backend.fake;
  const cloud = new CloudMachines(backend.source as NonNullable<typeof backend.source>, {
    appVersion: fleet.local.version,
  });
  // For the performance, machine and Cloud tests (e2e): floods a console, takes a machine
  // offline. `globalThis`, not `window`: the unit tests load this module in Node.
  const g = globalThis as unknown as {
    __raptrFake?: unknown;
    __raptrMachines?: unknown;
    __raptrCloud?: unknown;
  };
  g.__raptrFake = fleet.local;
  g.__raptrMachines = fleet;
  g.__raptrCloud = backend.fake;
  // `?web` (dev mode): the web app, with no engine on this computer.
  const primary = webBuild ? webPrimary(webLocal(fleet.local.version)) : fleet;
  return route(primary, cloud);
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
