// The app's one client. Inside the desktop app it talks to the engine through Tauri;
// in a plain browser (`pnpm app`) it runs against the fake engine, so every screen can be
// built and tried without Rust. `?fake` forces the fake one.
import { RaptrClient, type Transport } from "@raptr/protocol";

export const inDesktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Running against the made-up test servers rather than a real engine. */
export const usingFake =
  !inDesktop ||
  (typeof location !== "undefined" && new URLSearchParams(location.search).has("fake"));

async function load(): Promise<Transport> {
  if (!usingFake) {
    const { tauriTransport } = await import("@raptr/protocol/tauri");
    return tauriTransport();
  }
  const { FakeEngine } = await import("@raptr/protocol/fake");
  const engine = new FakeEngine();
  // For the performance tests (e2e/perf.spec.ts): floods the console on demand.
  // `globalThis`, not `window`: the unit tests load this module in Node.
  (globalThis as unknown as { __raptrFake?: unknown }).__raptrFake = engine;
  return engine;
}

const transport = load();

/** Waits for the transport (it's loaded lazily, so the fake engine never ships in the
 *  desktop bundle's first chunk). */
const lazy: Transport = {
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

export const raptr = new RaptrClient(lazy);
