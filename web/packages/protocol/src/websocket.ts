// The `websocket` transport: an engine reached through Raptr Cloud's relay
// (docs/link-protocol.md, "Client socket" and "End-to-end encryption"). One session per
// machine: a WebSocket to `/v1/machines/<id>/session?ticket=…`, the `open` frame with a
// link token, the end-to-end handshake (the engine's hello must carry the machine key's
// signature), then JSON-RPC lines sealed with AES-GCM, with LineTransport's semantics.
// It renews its token before it runs out, pings, reconnects with a jittered backoff, and
// reports the same connection states as SSH machines.
//
// The browser build uses this directly (WebCrypto); the desktop app runs the same protocol
// in Rust so the device key stays out of the web view (crates/raptr-desktop/src/cloud.rs).

import { CloudError, toCloudError } from "./cloud";
import { compatible } from "./compat";
import type { Event, HelloResult, SubscribeParams } from "./gen/protocol";
import { LineTransport } from "./jsonrpc";
import {
  clientFinish,
  type E2EChannel,
  E2EError,
  type EngineHello,
  generateP256,
  rawPublic,
} from "./link/e2e";
import { type ConnectionState, MachineStates, type Machines } from "./machines";
import { ErrorCode, RpcError, type Transport, type Unsubscribe } from "./transport";

/** What the transport needs of a WebSocket (the browser's, or a test's). */
export interface WebSocketLike {
  send(data: string): void;
  close(code?: number, reason?: string): void;
  onopen: ((ev: unknown) => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: ((ev: { code: number; reason: string }) => void) | null;
  onerror: ((ev: unknown) => void) | null;
}

/** Where a session's pieces come from: Cloud (tickets, tokens), the device key, the pin. */
export interface CloudSessionSource {
  /** The session socket's URL, with a fresh single-use ticket. */
  sessionUrl(machine: string): Promise<string>;
  /** A fresh link token for the machine. */
  token(machine: string): Promise<{ token: string; expires_in: number }>;
  /** The device's P-256 private key (it may be non-extractable). */
  deviceKey(): Promise<CryptoKey>;
  /** The machine's Ed25519 public key (base64url), pinned the first time it was seen. */
  machineKey(machine: string): Promise<string>;
  /** Opens a WebSocket; the global one by default. */
  socket?: (url: string) => WebSocketLike;
}

export interface CloudSessionOptions {
  /** This app's version, to check the engine's against. */
  appVersion: string;
  /** The first pause before reconnecting, and the longest (ms). */
  backoff?: { first: number; max: number };
  /** Keepalive: a ping this often, and a dead socket after this long without a frame (ms). */
  keepalive?: { ping: number; dead: number };
}

/** WebSocket close codes on Link sockets (docs/link-protocol.md, "Close codes"). */
export const CloseCode = {
  unauthorized: 4001,
  protocol: 4002,
  revoked: 4003,
  unlinked: 4004,
  tooManySessions: 4008,
  frameTooLarge: 4009,
  engineOffline: 4010,
  refused: 4011,
  timeout: 4012,
} as const;

/** How long a call waits for a connection that's on its way. */
const CONNECT_WAIT = 20_000;
/** A session that stayed up this long starts the backoff over when it drops. */
const STABLE = 30_000;
/** Plaintext messages are kept under this (a sealed one must fit the relay's 1 MiB). */
export const MAX_PLAINTEXT = 768 * 1024;

/** A failure that won't fix itself by trying again (signed out, unlinked, a machine key
 *  that changed). A {@link CloudSessionSource} throws one to stop the session for good;
 *  its message is shown. */
export class SessionStop extends Error {}
const Stop = SessionStop;

/**
 * One machine's session through Raptr Cloud, as a {@link Transport}. It connects on first
 * use and stays connected (the engine closes a session that's idle with no subscription;
 * the next use opens a new one).
 */
export class CloudSession implements Transport {
  private readonly line: LineTransport;
  private readonly first: number;
  private readonly max: number;
  private readonly ping: number;
  private readonly dead: number;
  private ws: WebSocketLike | null = null;
  private channel: E2EChannel | null = null;
  /** Bumped by each new socket, so a stale one's events are ignored. */
  private gen = 0;
  private up = false;
  private started = false;
  private stopped = false;
  /** Waiting to try again (a timer), or `null`. */
  private retry: ReturnType<typeof setTimeout> | null = null;
  private renewTimer: ReturnType<typeof setTimeout> | null = null;
  private pingTimer: ReturnType<typeof setInterval> | null = null;
  private lastFrame = 0;
  private nextWait: number;
  private openedAt = 0;
  private everUp = false;
  /** Outgoing sealed messages, in counter order. */
  private outq: Promise<void> = Promise.resolve();
  /** Incoming frames, opened in order. */
  private inq: Promise<void> = Promise.resolve();
  private state_: ConnectionState = { state: "connecting" };
  private readonly waiters = new Set<() => void>();

  constructor(
    readonly machine: string,
    private readonly source: CloudSessionSource,
    private readonly options: CloudSessionOptions,
    private readonly onState: (state: ConnectionState) => void = () => {},
  ) {
    this.first = options.backoff?.first ?? 1000;
    this.max = options.backoff?.max ?? 60_000;
    this.ping = options.keepalive?.ping ?? 30_000;
    this.dead = options.keepalive?.dead ?? 75_000;
    this.nextWait = this.first;
    this.line = new LineTransport(
      (line) => this.send(line),
      () => this.up,
    );
  }

  get state(): ConnectionState {
    return this.state_;
  }

  // Transport -------------------------------------------------------------------------

  async call(method: string, params: object): Promise<unknown> {
    this.start();
    await this.usable();
    return this.line.call(method, params);
  }

  subscribe(filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe {
    this.start();
    return this.line.subscribe(filter, onEvent);
  }

  // Control ---------------------------------------------------------------------------

  /** Drops the session and connects again now. */
  reconnect(): void {
    this.stopped = false;
    this.started = true;
    this.nextWait = this.first;
    this.drop("it was asked to reconnect");
    this.setState(this.everUp ? { state: "reconnecting" } : { state: "connecting" });
    void this.connect();
  }

  /** Ends the session for good (the machine was removed, or the app signed out). */
  close(): void {
    this.stopped = true;
    this.drop("the machine was removed");
    this.line.close("the machine was removed");
  }

  // The connection ----------------------------------------------------------------------

  private start(): void {
    if (this.started || this.stopped) return;
    this.started = true;
    void this.connect();
  }

  private setState(state: ConnectionState): void {
    if (JSON.stringify(state) === JSON.stringify(this.state_)) return;
    this.state_ = state;
    this.onState(state);
    for (const w of [...this.waiters]) w();
  }

  /** Waits a while for a connection on its way; fails at once when it's down. */
  private async usable(): Promise<void> {
    const until = Date.now() + CONNECT_WAIT;
    for (;;) {
      if (this.up) return;
      const s = this.state_.state;
      if (s !== "connecting" && s !== "reconnecting")
        throw new RpcError(ErrorCode.Failed, this.why());
      const left = until - Date.now();
      if (left <= 0) throw new RpcError(ErrorCode.Failed, this.why());
      await new Promise<void>((resolve) => {
        const done = () => {
          clearTimeout(timer);
          this.waiters.delete(done);
          resolve();
        };
        const timer = setTimeout(done, left);
        this.waiters.add(done);
      });
    }
  }

  private why(): string {
    const s = this.state_;
    if (s.state === "offline") return s.reason;
    return "Can't reach this machine through Raptr Cloud right now; reconnecting.";
  }

  private send(line: string): void {
    const channel = this.channel;
    const ws = this.ws;
    if (!this.up || !channel || !ws) throw new RpcError(ErrorCode.Failed, this.why());
    const text = line.endsWith("\n") ? line.slice(0, -1) : line;
    if (text.length > MAX_PLAINTEXT)
      throw new RpcError(ErrorCode.Failed, "That's too big to send through Raptr Cloud at once.");
    this.sealAndSend(channel, ws, text);
  }

  private sealAndSend(channel: E2EChannel, ws: WebSocketLike, text: string): void {
    // Sealing is async; the chain keeps the counters and the socket in the same order.
    this.outq = this.outq
      .then(async () => {
        const body = await channel.seal(text);
        if (this.channel === channel) ws.send(JSON.stringify({ t: "data", body }));
      })
      .catch(() => {});
  }

  private async connect(): Promise<void> {
    if (this.retry) clearTimeout(this.retry);
    this.retry = null;
    const gen = ++this.gen;
    // Between tries, the last reason stays on show ("isn't connected right now").
    const s = this.state_.state;
    if (s !== "reconnecting" && s !== "offline")
      this.setState(this.everUp ? { state: "reconnecting" } : { state: "connecting" });
    let url: string;
    let token: { token: string; expires_in: number };
    try {
      [url, token] = await Promise.all([
        this.source.sessionUrl(this.machine),
        this.source.token(this.machine),
      ]);
    } catch (error) {
      if (gen === this.gen) this.failed(cloudFailure(error));
      return;
    }
    if (gen !== this.gen || this.stopped) return;
    const open = this.source.socket ?? ((u: string) => new WebSocket(u) as WebSocketLike);
    let ws: WebSocketLike;
    try {
      ws = open(url);
    } catch (error) {
      this.failed(error instanceof Error ? error.message : String(error));
      return;
    }
    this.ws = ws;
    let refused: string | null = null;
    let session: string | null = null;
    let ephemeral: CryptoKeyPair | null = null;
    const frame = (f: object) => {
      try {
        ws.send(JSON.stringify(f));
      } catch {
        // Closing.
      }
    };
    ws.onopen = () => frame({ t: "open", token: token.token });
    ws.onerror = () => {};
    ws.onmessage = (ev) => {
      if (gen !== this.gen) return;
      this.lastFrame = Date.now();
      const data = typeof ev.data === "string" ? ev.data : "";
      this.inq = this.inq
        .then(async () => {
          if (gen !== this.gen) return;
          let f: { t?: unknown; session?: unknown; reason?: unknown; body?: unknown };
          try {
            f = JSON.parse(data);
          } catch {
            return;
          }
          switch (f.t) {
            case "opened": {
              session = String(f.session ?? "");
              ephemeral = await generateP256();
              const epk = await rawPublic(ephemeral.publicKey);
              frame({ t: "data", body: JSON.stringify({ e2e: 1, epk }) });
              return;
            }
            case "refused":
              refused = String(f.reason ?? "refused");
              return;
            case "close":
              if (typeof f.reason === "string") refused = f.reason;
              return;
            case "data": {
              if (typeof f.body !== "string" || session === null || !ephemeral) return;
              if (!this.channel) {
                await this.handshake(gen, f.body, session, ephemeral, token.expires_in);
                return;
              }
              const text = await this.channel.open(f.body);
              this.receive(text);
              return;
            }
            default:
              // pong, and frames a newer Cloud adds.
              return;
          }
        })
        .catch((error: unknown) => {
          if (gen !== this.gen) return;
          // A bad seal or a hello that doesn't check out ends the session.
          if (error instanceof Stop && error.message !== "e2e_failed") {
            this.failed(error);
            return;
          }
          const why =
            error instanceof E2EError && error.code === "bad_engine_signature"
              ? "bad_engine_signature"
              : "e2e_failed";
          refused = why;
          try {
            ws.close(1000, why);
          } catch {
            // Already closing.
          }
          this.closed(gen, CloseCode.protocol, why);
        });
    };
    ws.onclose = (ev) => {
      if (gen !== this.gen) return;
      // Messages already received are handled before the close.
      void this.inq.then(() => {
        if (gen === this.gen) this.closed(gen, ev.code, refused ?? ev.reason);
      });
    };
  }

  private async handshake(
    gen: number,
    body: string,
    session: string,
    ephemeral: CryptoKeyPair,
    lifetime: number,
  ): Promise<void> {
    let hello: Partial<EngineHello> & { e2e?: unknown };
    try {
      hello = JSON.parse(body);
    } catch {
      throw new Stop("e2e_failed");
    }
    if (hello.e2e !== 1 || typeof hello.epk !== "string" || typeof hello.sig !== "string")
      throw new Stop("e2e_failed");
    const [devicePrivate, machinePublicKey] = await Promise.all([
      this.source.deviceKey(),
      this.source.machineKey(this.machine),
    ]);
    const channel = await clientFinish({
      reply: hello as EngineHello,
      ephemeral,
      devicePrivate,
      machineId: this.machine,
      machinePublicKey,
      session,
    });
    if (gen !== this.gen) return;
    this.channel = channel;
    this.up = true;
    this.everUp = true;
    this.openedAt = Date.now();
    this.lastFrame = Date.now();
    this.keepAlive(gen);
    this.scheduleRenew(gen, lifetime);
    this.line.reconnected();
    // The engine's version decides between connected and "needs an update".
    void this.line
      .call("hello", {})
      .then((h) => {
        if (gen !== this.gen) return;
        const version = (h as HelloResult).version ?? "";
        this.setState(
          compatible(this.options.appVersion, version) === "ok"
            ? { state: "connected" }
            : { state: "update_needed" },
        );
      })
      .catch(() => {
        if (gen === this.gen) this.setState({ state: "connected" });
      });
  }

  /** One opened message: a JSON-RPC line, or a control message from the engine. */
  private receive(text: string): void {
    if (text.startsWith('{"t":')) return; // `renewed`, and control messages added later.
    this.line.receive(text);
  }

  private keepAlive(gen: number): void {
    if (this.pingTimer) clearInterval(this.pingTimer);
    this.pingTimer = setInterval(() => {
      if (gen !== this.gen || !this.ws) return;
      if (Date.now() - this.lastFrame > this.dead) {
        const ws = this.ws;
        this.closed(gen, 1006, "the connection went quiet");
        try {
          ws.close();
        } catch {
          // Already closed.
        }
        return;
      }
      try {
        this.ws.send('{"t":"ping"}');
      } catch {
        // Closing.
      }
    }, this.ping);
  }

  /** Renews the link token at 80% of its life; the engine closes the session if it runs out. */
  private scheduleRenew(gen: number, lifetime: number): void {
    if (this.renewTimer) clearTimeout(this.renewTimer);
    const at = Math.max(5, lifetime * 0.8) * 1000;
    this.renewTimer = setTimeout(async () => {
      if (gen !== this.gen || !this.up) return;
      try {
        const next = await this.source.token(this.machine);
        const channel = this.channel;
        const ws = this.ws;
        if (gen !== this.gen || !channel || !ws) return;
        this.sealAndSend(channel, ws, JSON.stringify({ t: "renew", token: next.token }));
        this.scheduleRenew(gen, next.expires_in);
      } catch {
        // Try again in a while; if the token runs out first, the session reconnects.
        if (gen === this.gen) this.scheduleRenew(gen, 37.5);
      }
    }, at);
  }

  /** Forgets the live socket (without waiting for its close). */
  private drop(why: string): void {
    this.gen++;
    const ws = this.ws;
    this.ws = null;
    this.channel = null;
    this.up = false;
    this.outq = Promise.resolve();
    this.inq = Promise.resolve();
    if (this.retry) clearTimeout(this.retry);
    if (this.renewTimer) clearTimeout(this.renewTimer);
    if (this.pingTimer) clearInterval(this.pingTimer);
    this.retry = this.renewTimer = this.pingTimer = null;
    this.line.close(why);
    if (ws) {
      ws.onmessage = ws.onclose = ws.onopen = null;
      try {
        ws.close(1000, "bye");
      } catch {
        // Already closed.
      }
    }
  }

  /** The socket closed (or a handshake failed): decide whether and when to try again. */
  private closed(gen: number, code: number, reason: string): void {
    if (gen !== this.gen) return;
    const wasUp = this.up;
    const uptime = wasUp ? Date.now() - this.openedAt : 0;
    this.drop(describe(code, reason));
    if (this.stopped) return;
    const terminal = terminalReason(code, reason);
    if (terminal) {
      this.setState({ state: "offline", reason: terminal });
      return;
    }
    // The engine closed an idle session: open a new one when something needs it.
    if (wasUp && reason === "idle") {
      this.started = false;
      return;
    }
    if (wasUp && uptime >= STABLE) this.nextWait = this.first;
    // Cloud knows the engine isn't there: say offline now (calls fail at once rather than
    // wait), and keep trying in the background.
    const away = reason === "offline" || code === CloseCode.engineOffline;
    this.later(describe(code, reason), away);
  }

  /** Getting a ticket or token failed. */
  private failed(why: string | SessionStop): void {
    this.drop(typeof why === "string" ? why : why.message);
    if (why instanceof Stop) {
      this.setState({ state: "offline", reason: why.message });
      return;
    }
    this.later(why);
  }

  /** Tries again after the backoff, saying so. */
  private later(why: string, away = false): void {
    const wait = this.nextWait;
    this.nextWait = Math.min(this.nextWait * 2, this.max);
    // Short pauses read as reconnecting; long ones as offline (it's been a while).
    this.setState(
      wait <= 8 * this.first && !away
        ? { state: "reconnecting", reason: why }
        : { state: "offline", reason: why },
    );
    const jittered = wait * (0.8 + Math.random() * 0.4);
    this.retry = setTimeout(() => {
      this.retry = null;
      if (!this.stopped) void this.connect();
    }, jittered);
  }
}

/** What a failed Cloud call means for the session: a reason to show, or a Stop. */
function cloudFailure(error: unknown): string | SessionStop {
  if (error instanceof Stop) return error;
  const e = error instanceof CloudError ? error : toCloudError(error);
  if (e.status === 401) return new Stop("Sign in to Raptr Cloud again to reach this machine.");
  if (e.status === 404) return new Stop("This machine isn't in your Raptr Cloud account any more.");
  if (e.status === 403) return new Stop("Your account isn't allowed to use this machine.");
  if (e.code === "device_key_missing")
    return new Stop("This device has no encryption key yet. Sign in to Raptr Cloud again.");
  return e.code === "network" ? "Couldn't reach Raptr Cloud." : e.message;
}

/** A close that won't fix itself, in words; `null` when trying again may work. */
function terminalReason(code: number, reason: string): string | null {
  if (code === CloseCode.revoked || reason === "revoked")
    return "This device was signed out of Raptr Cloud.";
  if (code === CloseCode.unlinked) return "This machine was unlinked from Raptr Cloud.";
  if (reason === "bad_engine_signature")
    return "The machine's identity didn't check out, so Raptr didn't connect. If you linked it again, remove it and add it back.";
  if (reason === "e2e_required")
    return "The machine refused the session because it wasn't encrypted.";
  if (reason === "forbidden") return "Your account isn't allowed to use this machine.";
  if (reason.startsWith("Sign in") || reason.startsWith("This ")) return reason;
  return null;
}

/** Why a session ended, in words. */
function describe(code: number, reason: string): string {
  if (reason === "offline" || code === CloseCode.engineOffline)
    return "The machine isn't connected to Raptr Cloud right now.";
  if (reason === "too_many_sessions" || code === CloseCode.tooManySessions)
    return "Too many sessions are open to this machine.";
  if (reason === "token_expired") return "The session ran out.";
  if (reason === "access_changed") return "Your access to this machine changed.";
  if (reason === "timeout" || code === CloseCode.timeout) return "The machine didn't answer.";
  if (reason === "e2e_failed") return "The encrypted session didn't start.";
  return reason && !/^[a-z_]+$/.test(reason) ? reason : "The connection dropped.";
}

/** Every Cloud machine's session, and how each is doing. */
export class CloudMachines implements Machines {
  private readonly sessions = new Map<string, CloudSession>();
  private readonly states = new MachineStates();

  constructor(
    private readonly source: CloudSessionSource,
    private readonly options: CloudSessionOptions,
  ) {}

  private session(machine: string): CloudSession {
    let s = this.sessions.get(machine);
    if (!s) {
      s = new CloudSession(machine, this.source, this.options, (state) =>
        this.states.set(machine, state),
      );
      this.sessions.set(machine, s);
    }
    return s;
  }

  transport(machine: string): Transport {
    return this.session(machine);
  }

  state(machine: string): ConnectionState {
    return this.sessions.get(machine)?.state ?? this.states.get(machine);
  }

  onState(machine: string, listener: (state: ConnectionState) => void): Unsubscribe {
    return this.states.on(machine, listener);
  }

  async reconnect(machine: string): Promise<void> {
    this.session(machine).reconnect();
  }

  forget(machine: string): void {
    this.sessions.get(machine)?.close();
    this.sessions.delete(machine);
    this.states.delete(machine);
  }

  /** Ends every session (signing out). */
  closeAll(): void {
    for (const id of [...this.sessions.keys()]) this.forget(id);
  }
}
