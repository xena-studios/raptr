import type { Event, SubscribeParams } from "./gen/protocol";
import { RpcError, type Transport, type Unsubscribe } from "./transport";

interface Subscriber {
  filter: SubscribeParams;
  onEvent: (event: Event) => void;
}

/**
 * JSON-RPC 2.0 over any line-based connection (one JSON object per line): the control
 * socket, and Raptr Cloud's WebSocket later. `send` writes one line; feed every line
 * that arrives to {@link LineTransport.receive}.
 *
 * The engine keeps one subscription per connection, so the transport asks it for what
 * all its subscribers want together (and nothing once none are left), and gives each
 * subscriber only the events its own filter asks for.
 */
export class LineTransport implements Transport {
  private next = 1;
  private readonly pending = new Map<
    number,
    { resolve: (v: unknown) => void; reject: (e: unknown) => void }
  >();
  private readonly subscribers = new Set<Subscriber>();
  /** What the engine was last asked for (`null`: nothing). */
  private asked: string | null = null;

  /** `connected` says whether lines can go out now; while they can't, subscriptions wait
   *  for {@link LineTransport.reconnected}. */
  constructor(
    private readonly send: (line: string) => void,
    private readonly connected: () => boolean = () => true,
  ) {}

  call(method: string, params: object): Promise<unknown> {
    const id = this.next++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      try {
        this.send(`${JSON.stringify({ jsonrpc: "2.0", id, method, params })}\n`);
      } catch (error) {
        // Not connected: the call fails now rather than waiting for a reply.
        this.pending.delete(id);
        reject(error);
      }
    });
  }

  subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe {
    const subscriber = { filter, onEvent };
    this.subscribers.add(subscriber);
    this.sync();
    return () => {
      if (this.subscribers.delete(subscriber)) this.sync();
    };
  }

  /** Tells the engine what the subscribers want now, if that changed. */
  private sync(): void {
    const filter = union([...this.subscribers].map((s) => s.filter));
    const key = filter && JSON.stringify(filter);
    if (key === this.asked || !this.connected()) return;
    this.asked = key;
    // The engine replaces the connection's subscription with each one; lines go out in
    // order, so the last one asked for is what it keeps.
    const done = filter ? this.call("subscribe", filter) : this.call("unsubscribe", {});
    done.catch((error: unknown) => {
      // Asked again at the next change (or after a reconnect).
      if (this.asked === key) this.asked = null;
      // The connection went meanwhile: nothing to say.
      if (!this.connected()) return;
      console.warn(`couldn't ${filter ? "subscribe to" : "unsubscribe from"} events`, error);
    });
  }

  /** One line from the engine: a reply or an event. Lines that aren't JSON are ignored. */
  receive(line: string): void {
    if (!line.trim()) return;
    let message: {
      id?: unknown;
      method?: unknown;
      params?: Event;
      result?: unknown;
      error?: { code?: unknown; message?: unknown };
    };
    try {
      message = JSON.parse(line);
    } catch {
      console.warn("ignored a line from the engine that isn't JSON", line.slice(0, 200));
      return;
    }
    if (!message || typeof message !== "object") return;
    if (message.method === "event" && message.params && typeof message.params === "object") {
      const event = message.params;
      for (const s of [...this.subscribers]) if (wants(s.filter, event)) s.onEvent(event);
      return;
    }
    if (typeof message.id !== "number") return;
    const waiting = this.pending.get(message.id);
    if (!waiting) return;
    this.pending.delete(message.id);
    if (message.error)
      waiting.reject(
        new RpcError(Number(message.error.code ?? -32000), String(message.error.message ?? "")),
      );
    else waiting.resolve(message.result);
  }

  /** The connection closed: every waiting call fails, and a new connection is asked
   *  for the events again at the next subscribe. */
  close(reason = "the connection to Raptr closed"): void {
    for (const { reject } of this.pending.values()) reject(new RpcError(-32000, reason));
    this.pending.clear();
    this.asked = null;
  }

  /** A new connection is up: ask it for the subscribers' events again. */
  reconnected(): void {
    this.asked = null;
    this.sync();
  }
}

/** One filter wanting everything the given ones want (`null` for none). */
function union(filters: SubscribeParams[]): SubscribeParams | null {
  if (filters.length === 0) return null;
  const all = filters.some((f) => !f.servers);
  const servers = all ? null : [...new Set(filters.flatMap((f) => f.servers ?? []))].sort();
  return {
    servers,
    console: filters.some((f) => f.console !== false),
    stats: filters.some((f) => f.stats !== false),
  };
}

/** Whether an event is one `filter` asks for (as the engine decides, Subscribe::wants). */
function wants(filter: SubscribeParams, event: Event): boolean {
  const kind =
    event.type === "console"
      ? filter.console !== false
      : event.type === "stats" || event.type === "players" || event.type === "db_host_stats"
        ? filter.stats !== false
        : true;
  if (!kind) return false;
  const server = serverOf(event);
  return !filter.servers || server === null || filter.servers.includes(server);
}

/** The server an event is about (`null` for the rest: lists, database hosts, lag). */
function serverOf(event: Event): string | null {
  switch (event.type) {
    case "server_deleted":
    case "state":
    case "console":
    case "stats":
    case "players":
    case "busy":
    case "backups_changed":
    case "java_hint":
    case "diagnosis":
    case "activity":
      return event.id;
    default:
      return null;
  }
}
