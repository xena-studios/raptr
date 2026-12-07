import type { Event, SubscribeParams } from "./gen/protocol";
import { RpcError, type Transport, type Unsubscribe } from "./transport";

/**
 * JSON-RPC 2.0 over any line-based connection (one JSON object per line): the control
 * socket, and Raptr Cloud's WebSocket later. `send` writes one line; feed every line
 * that arrives to {@link LineTransport.receive}.
 */
export class LineTransport implements Transport {
  private next = 1;
  private readonly pending = new Map<
    number,
    { resolve: (v: unknown) => void; reject: (e: unknown) => void }
  >();
  private readonly listeners = new Set<(event: Event) => void>();

  constructor(private readonly send: (line: string) => void) {}

  call(method: string, params: object): Promise<unknown> {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.send(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
    });
  }

  subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe {
    this.listeners.add(onEvent);
    if (this.listeners.size === 1) void this.call("subscribe", filter);
    return () => {
      this.listeners.delete(onEvent);
    };
  }

  /** One line from the engine: a reply or an event. */
  receive(line: string): void {
    if (!line.trim()) return;
    const message = JSON.parse(line) as {
      id?: number;
      method?: string;
      params?: Event;
      result?: unknown;
      error?: { code: number; message: string };
    };
    if (message.method === "event" && message.params) {
      for (const listener of this.listeners) listener(message.params);
      return;
    }
    if (typeof message.id !== "number") return;
    const waiting = this.pending.get(message.id);
    if (!waiting) return;
    this.pending.delete(message.id);
    if (message.error) waiting.reject(new RpcError(message.error.code, message.error.message));
    else waiting.resolve(message.result);
  }

  /** The connection closed: every waiting call fails. */
  close(reason = "the connection to Raptr closed"): void {
    for (const { reject } of this.pending.values()) reject(new RpcError(-32000, reason));
    this.pending.clear();
  }
}
