// The desktop app's transport: Tauri commands into the engine in the same process.
// `rpc` runs one method; `subscribe` streams events over a Channel until `unsubscribe`.
import { Channel, invoke } from "@tauri-apps/api/core";
import type { Event, SubscribeParams } from "./gen/protocol";
import { type Transport, toRpcError, type Unsubscribe } from "./transport";

export function tauriTransport(): Transport {
  return {
    async call(method, params) {
      try {
        return await invoke("rpc", { method, params });
      } catch (error) {
        throw toRpcError(error);
      }
    },
    subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe {
      const channel = new Channel<Event>();
      channel.onmessage = onEvent;
      let stopped = false;
      // If subscribing fails (the engine still starting), try again rather than run the
      // whole session without events.
      const attempt = (wait: number): Promise<number | null> =>
        invoke<number>("subscribe", { filter, channel }).catch(async (error: unknown) => {
          if (stopped) return null;
          console.warn("couldn't subscribe to the engine's events; trying again", error);
          await new Promise((r) => setTimeout(r, wait));
          return stopped ? null : attempt(Math.min(wait * 2, 10_000));
        });
      const id = attempt(500);
      return () => {
        stopped = true;
        void id.then((sub) => sub != null && invoke("unsubscribe", { id: sub }));
      };
    },
  };
}
