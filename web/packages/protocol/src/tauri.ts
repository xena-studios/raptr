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
      const id = invoke<number>("subscribe", { filter, channel });
      return () => {
        void id.then((sub) => invoke("unsubscribe", { id: sub }));
      };
    },
  };
}
