// One Durable Object per machine: it holds the engine's outbound WebSocket and relays
// client sessions to it. Uses WebSocket Hibernation, so an idle machine costs nothing:
// all per-socket state lives in socket attachments, and pings are answered without waking.
// docs/link-protocol.md, "Engine socket" and "Client socket", is the contract.
import { DurableObject } from "cloudflare:workers";
import { b64url, engineAuthMessage, randomBytes, verifyText } from "@raptr/protocol/link";
import type { Env } from "./env.ts";
import { verifyLinkToken } from "./link/token.ts";
import { SIGNATURE_WINDOW } from "./routes/machines.ts";
import { now, signingKey } from "./util.ts";

export const MAX_FRAME = 1024 * 1024;
export const MAX_SESSIONS = 64;
/** An engine must authenticate within this long after connecting (ms). */
const AUTH_TIMEOUT = 10_000;
/** A client must send `open`, and the engine answer it, within this long (ms). */
const OPEN_TIMEOUT = 30_000;
/** Engine connections still authenticating, at most, and from one address. Past either,
 *  the oldest is closed to make room: a real engine authenticates within moments, so
 *  someone holding sockets without the key can't keep it out. */
export const MAX_PENDING_ENGINES = 8;
export const MAX_PENDING_PER_IP = 3;
/** How long the relay remembers a revocation, to replay it to an engine that was away
 *  (seconds). Link tokens live 10 minutes, so an older revocation has nothing left to stop. */
export const REVOCATION_TTL = 600;

/** WebSocket close codes on Link sockets. */
export const Close = {
  normal: 1000,
  protocol: 4002,
  unauthorized: 4001,
  revoked: 4003,
  unlinked: 4004,
  tooManySessions: 4008,
  frameTooLarge: 4009,
  engineOffline: 4010,
  refused: 4011,
  timeout: 4012,
  replaced: 4013,
  /** The user's access changed (removed, new role or grants): reconnect with a fresh token. */
  accessChanged: 4014,
} as const;

interface EngineAttachment {
  role: "engine";
  machineId: string;
  key: string;
  nonce: string;
  authed: boolean;
  unlinked: boolean;
  at: number;
  /** Where it connected from (for the per-address cap). */
  ip?: string;
  /** Closed by the relay (timed out, evicted, failed or replaced); never the engine. */
  dead?: boolean;
}

interface ClientAttachment {
  role: "client";
  machineId: string;
  session: string;
  user: string;
  device: string;
  /** new: waiting for `open`; opening: waiting for the engine; open; closed. */
  state: "new" | "opening" | "open" | "closed";
  at: number;
}

type Attachment = EngineAttachment | ClientAttachment;
type Pending = [WebSocket, EngineAttachment];

const encoder = new TextEncoder();

function byteLength(s: string): number {
  return s.length * 3 <= MAX_FRAME ? s.length : encoder.encode(s).length;
}

function send(ws: WebSocket, frame: Record<string, unknown>): void {
  try {
    ws.send(JSON.stringify(frame));
  } catch {
    // The socket is already closing.
  }
}

/** Cloud's time of a revocation: the one the Worker sent, else now. */
function revocationTime(at: unknown): number {
  return typeof at === "number" && Number.isSafeInteger(at) && at > 0 ? at : now();
}

function close(ws: WebSocket, code: number, reason: string): void {
  try {
    ws.close(code, reason);
  } catch {
    // Already closed.
  }
}

export class MachineRelay extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // Keepalives from both sides are answered without waking the object.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('{"t":"ping"}', '{"t":"pong"}'));
  }

  override async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    switch (url.pathname) {
      case "/engine":
        return this.acceptEngine(request);
      case "/client":
        return this.acceptClient(request);
      case "/revoke": {
        const { device, at } = (await request.json()) as { device: string; at?: number };
        await this.revoke(device, revocationTime(at));
        return Response.json({ ok: true });
      }
      case "/revoke-user": {
        const { users, at } = (await request.json()) as { users: string[]; at?: number };
        await this.revokeUsers(users, revocationTime(at));
        return Response.json({ ok: true });
      }
      case "/unlink":
        this.unlink();
        return Response.json({ ok: true });
      default:
        return new Response("not found", { status: 404 });
    }
  }

  // --- Accepting sockets -----------------------------------------------------------------

  private async acceptEngine(request: Request): Promise<Response> {
    const { 0: client, 1: server } = new WebSocketPair();
    const ip = request.headers.get("x-raptr-ip") ?? "";
    const att: EngineAttachment = {
      role: "engine",
      machineId: request.headers.get("x-raptr-machine") ?? "",
      key: request.headers.get("x-raptr-machine-key") ?? "",
      nonce: b64url(randomBytes(32)),
      authed: false,
      unlinked: request.headers.get("x-raptr-unlinked") === "1",
      at: Date.now(),
      ip,
    };
    // Make room: the oldest waiting connection from this address, then the oldest at all.
    const pending = this.pendingEngines();
    const mine = pending.filter(([, a]) => a.ip === ip);
    if (mine.length >= MAX_PENDING_PER_IP) this.dropEngine(...(mine[0] as Pending));
    else if (pending.length >= MAX_PENDING_ENGINES) this.dropEngine(...(pending[0] as Pending));
    this.ctx.acceptWebSocket(server, ["engine"]);
    server.serializeAttachment(att);
    send(server, { t: "nonce", nonce: att.nonce });
    await this.scheduleSweep(att.at + AUTH_TIMEOUT);
    return new Response(null, { status: 101, webSocket: client });
  }

  /** Engine connections still authenticating, oldest first. */
  private pendingEngines(): Pending[] {
    return this.ctx
      .getWebSockets("engine")
      .map((ws): Pending => [ws, ws.deserializeAttachment() as EngineAttachment])
      .filter(([, a]) => !a.authed && !a.dead)
      .sort(([, a], [, b]) => a.at - b.at);
  }

  /** Closes an engine connection the relay is done with; it never counts again. */
  private dropEngine(
    ws: WebSocket,
    att: EngineAttachment,
    code: number = Close.tooManySessions,
    reason = "too many connections",
  ): void {
    ws.serializeAttachment({ ...att, authed: false, dead: true } satisfies EngineAttachment);
    close(ws, code, reason);
  }

  private async acceptClient(request: Request): Promise<Response> {
    const ticket = request.headers.get("x-raptr-ticket");
    if (ticket) {
      // Tickets are single use: remember each one until it expires.
      const key = `ticket:${ticket}`;
      if (await this.ctx.storage.get(key))
        return Response.json(
          { error: "unauthorized", message: "That ticket was already used." },
          { status: 401 },
        );
      const exp = Number(request.headers.get("x-raptr-ticket-exp") ?? "0");
      await this.ctx.storage.put(key, exp);
      await this.pruneTickets();
    }
    const { 0: client, 1: server } = new WebSocketPair();
    const session = b64url(randomBytes(16));
    const device = request.headers.get("x-raptr-device") ?? "";
    const att: ClientAttachment = {
      role: "client",
      machineId: request.headers.get("x-raptr-machine") ?? "",
      session,
      user: request.headers.get("x-raptr-user") ?? "",
      device,
      state: "new",
      at: Date.now(),
    };
    const full = this.liveClients().length >= MAX_SESSIONS;
    this.ctx.acceptWebSocket(server, ["client", `s:${session}`, `d:${device}`]);
    server.serializeAttachment(att);
    if (full) {
      this.endClient(
        server,
        Close.tooManySessions,
        "too many sessions",
        false,
        "too_many_sessions",
      );
    } else {
      await this.scheduleSweep(att.at + OPEN_TIMEOUT);
    }
    return new Response(null, { status: 101, webSocket: client });
  }

  private async pruneTickets(): Promise<void> {
    const t = now();
    const all = await this.ctx.storage.list<number>({ prefix: "ticket:" });
    const old = [...all].filter(([, exp]) => exp < t).map(([k]) => k);
    if (old.length) await this.ctx.storage.delete(old);
  }

  // --- Lookups -----------------------------------------------------------------------------

  private engine(): WebSocket | undefined {
    return this.ctx.getWebSockets("engine").find((ws) => {
      const a = ws.deserializeAttachment() as EngineAttachment;
      return a.authed && !a.dead;
    });
  }

  private client(session: string): WebSocket | undefined {
    return this.ctx.getWebSockets(`s:${session}`)[0];
  }

  private liveClients(): WebSocket[] {
    return this.ctx
      .getWebSockets("client")
      .filter((ws) => (ws.deserializeAttachment() as ClientAttachment).state !== "closed");
  }

  /** Ends a client session; tells the engine unless it's the engine that ended it. */
  private endClient(
    ws: WebSocket,
    code: number,
    reason: string,
    tellEngine: boolean,
    refused?: string,
  ): void {
    const att = ws.deserializeAttachment() as ClientAttachment;
    if (att.state === "closed") return;
    if (tellEngine && att.state !== "new") {
      const engine = this.engine();
      if (engine) send(engine, { t: "close", session: att.session, ...(reason ? { reason } : {}) });
    }
    ws.serializeAttachment({ ...att, state: "closed" } satisfies ClientAttachment);
    if (refused) send(ws, { t: "refused", reason: refused });
    close(ws, code, reason);
  }

  // --- Messages ----------------------------------------------------------------------------

  override async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const att = ws.deserializeAttachment() as Attachment;
    if (typeof message !== "string") return this.reject(ws, att, "frames are JSON text");
    const tooLarge = byteLength(message) > MAX_FRAME;
    let frame: Record<string, unknown>;
    try {
      const parsed = JSON.parse(message);
      if (typeof parsed !== "object" || parsed === null || typeof parsed.t !== "string")
        throw new Error();
      frame = parsed;
    } catch {
      return this.reject(ws, att, "bad frame");
    }
    if (att.role === "engine") return this.fromEngine(ws, att, frame, tooLarge);
    return this.fromClient(ws, att, frame, tooLarge);
  }

  /** A frame that breaks the protocol closes the socket that sent it. */
  private async reject(ws: WebSocket, att: Attachment, reason: string): Promise<void> {
    if (att.role === "client") return this.endClient(ws, Close.protocol, reason, true);
    close(ws, Close.protocol, reason);
    await this.closed(ws, att);
  }

  private async fromEngine(
    ws: WebSocket,
    att: EngineAttachment,
    f: Record<string, unknown>,
    tooLarge: boolean,
  ) {
    if (att.dead) return;
    if (!att.authed) return this.authEngine(ws, att, f);
    if (f.t === "unlink") return this.engineUnlinked(att);
    const session = typeof f.session === "string" ? f.session : "";
    const client = session ? this.client(session) : undefined;
    const catt = client?.deserializeAttachment() as ClientAttachment | undefined;
    if (!client || !catt || catt.state === "closed") {
      // A session the relay no longer has: tell the engine to drop it.
      if (session && f.t !== "close") send(ws, { t: "close", session, reason: "gone" });
      return;
    }
    if (tooLarge) {
      this.endClient(client, Close.frameTooLarge, "frame_too_large", true);
      return;
    }
    switch (f.t) {
      case "opened":
        if (catt.state === "opening") {
          client.serializeAttachment({ ...catt, state: "open" } satisfies ClientAttachment);
          send(client, { t: "opened", session });
        }
        break;
      case "refused": {
        const reason = typeof f.reason === "string" ? f.reason.slice(0, 100) : "refused";
        this.endClient(client, Close.refused, reason, false, reason);
        break;
      }
      case "data":
        if (catt.state === "open" && typeof f.body === "string")
          send(client, { t: "data", body: f.body });
        break;
      case "close": {
        const reason = typeof f.reason === "string" ? f.reason.slice(0, 100) : "";
        this.endClient(client, Close.normal, reason, false);
        break;
      }
      default:
        // Unknown frames are ignored, so newer engines can add some.
        break;
    }
  }

  private async authEngine(ws: WebSocket, att: EngineAttachment, f: Record<string, unknown>) {
    const ts = f.ts;
    const ok =
      f.t === "auth" &&
      f.machine_id === att.machineId &&
      typeof ts === "number" &&
      Number.isSafeInteger(ts) &&
      Math.abs(now() - ts) <= SIGNATURE_WINDOW &&
      typeof f.sig === "string" &&
      (await verifyText(att.key, engineAuthMessage(att.machineId, ts, att.nonce), f.sig));
    if (!ok) {
      this.dropEngine(ws, att, Close.unauthorized, "auth failed");
      return;
    }
    if (att.unlinked) {
      // The machine was unlinked while the engine was away: it forgets its link.
      send(ws, { t: "unlink" });
      this.dropEngine(ws, att, Close.unlinked, "unlinked");
      return;
    }
    // One engine per machine: a new connection replaces the old one and its sessions.
    // The old one is marked dead first, so nothing is ever routed to it again.
    for (const other of this.ctx.getWebSockets("engine")) {
      const o = other.deserializeAttachment() as EngineAttachment;
      if (other !== ws && o.authed)
        this.dropEngine(other, o, Close.replaced, "replaced by a new connection");
    }
    for (const client of this.liveClients()) {
      this.endClient(client, Close.engineOffline, "engine reconnected", false);
    }
    ws.serializeAttachment({ ...att, authed: true } satisfies EngineAttachment);
    send(ws, { t: "ready" });
    await this.replayRevocations(ws);
    const version = typeof f.version === "string" ? f.version.slice(0, 32) : null;
    await this.env.DB.prepare(
      "UPDATE machines SET online = 1, last_seen = ?, version = COALESCE(?, version) WHERE id = ?",
    )
      .bind(now(), version, att.machineId)
      .run();
  }

  private async fromClient(
    ws: WebSocket,
    att: ClientAttachment,
    f: Record<string, unknown>,
    tooLarge: boolean,
  ) {
    const engine = this.engine();
    if (att.state === "closed") return;
    if (tooLarge) {
      this.endClient(ws, Close.frameTooLarge, "frame_too_large", true);
      return;
    }
    if (att.state === "new") {
      if (f.t !== "open" || typeof f.token !== "string") {
        this.endClient(ws, Close.protocol, "send open first", false);
        return;
      }
      const key = await signingKey(this.env);
      const v = await verifyLinkToken(f.token, {
        publicKey: key.publicKey,
        iss: this.env.CLOUD_URL,
        aud: att.machineId,
        now: now(),
      });
      if (!v.ok || v.claims.sub !== att.user || v.claims.dev !== att.device) {
        this.endClient(ws, Close.unauthorized, "bad token", false, "bad_token");
        return;
      }
      if (!engine) {
        this.endClient(ws, Close.engineOffline, "the machine is offline", false, "offline");
        return;
      }
      ws.serializeAttachment({
        ...att,
        state: "opening",
        at: Date.now(),
      } satisfies ClientAttachment);
      send(engine, { t: "open", session: att.session, token: f.token });
      await this.scheduleSweep(Date.now() + OPEN_TIMEOUT);
      return;
    }
    if (!engine) {
      this.endClient(ws, Close.engineOffline, "the machine is offline", false);
      return;
    }
    if (att.state === "opening") {
      this.endClient(ws, Close.protocol, "wait for opened", true);
      return;
    }
    switch (f.t) {
      case "data":
        if (typeof f.body === "string")
          send(engine, { t: "data", session: att.session, body: f.body });
        break;
      case "close":
        this.endClient(ws, Close.normal, "", true);
        break;
      default:
        break;
    }
  }

  // --- Closing -----------------------------------------------------------------------------

  override async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    close(ws, code === 1005 || code === 1006 ? Close.normal : code, reason);
    await this.closed(ws, ws.deserializeAttachment() as Attachment);
  }

  override async webSocketError(ws: WebSocket): Promise<void> {
    await this.closed(ws, ws.deserializeAttachment() as Attachment);
  }

  /** Cleans up after a socket goes away, telling the other side. */
  private async closed(ws: WebSocket, att: Attachment): Promise<void> {
    if (att.role === "client") {
      this.endClient(ws, Close.normal, "", true);
      return;
    }
    if (!att.authed) return;
    ws.serializeAttachment({ ...att, authed: false } satisfies EngineAttachment);
    if (this.engine()) return; // replaced by a newer connection
    for (const client of this.liveClients()) {
      this.endClient(client, Close.engineOffline, "the machine went offline", false);
    }
    await this.env.DB.prepare("UPDATE machines SET online = 0, last_seen = ? WHERE id = ?")
      .bind(now(), att.machineId)
      .run();
  }

  private async revoke(device: string, at: number): Promise<void> {
    for (const ws of this.ctx.getWebSockets(`d:${device}`)) {
      this.endClient(ws, Close.revoked, "device revoked", false);
    }
    await this.remember([[`revoke:d:${device}`, at]]);
    const engine = this.engine();
    if (engine) send(engine, { t: "revoke", device, at });
  }

  /** A member was removed or their role, grants or org changed: their sessions end now,
   *  and the engine refuses their tokens made at or before `at`. */
  private async revokeUsers(users: string[], at: number): Promise<void> {
    const set = new Set(users);
    for (const ws of this.ctx.getWebSockets("client")) {
      const att = ws.deserializeAttachment() as ClientAttachment;
      if (set.has(att.user)) this.endClient(ws, Close.accessChanged, "access_changed", false);
    }
    await this.remember([...set].map((user): [string, number] => [`revoke:u:${user}`, at]));
    const engine = this.engine();
    if (engine) for (const user of set) send(engine, { t: "revoke", user, at });
  }

  /** Keeps revocations for REVOCATION_TTL, so an engine that was away hears them when it
   *  connects again (it forgets its own list when it restarts). */
  private async remember(entries: [string, number][]): Promise<void> {
    const old = await this.revocations();
    // Storage takes at most 128 keys per call.
    for (let i = 0; i < entries.length; i += 128) {
      const put: Record<string, number> = {};
      for (const [key, at] of entries.slice(i, i + 128)) put[key] = Math.max(at, old.get(key) ?? 0);
      await this.ctx.storage.put(put);
    }
  }

  /** The fresh revocations, after deleting the stale ones. */
  private async revocations(): Promise<Map<string, number>> {
    const all = await this.ctx.storage.list<number>({ prefix: "revoke:" });
    const cutoff = now() - REVOCATION_TTL;
    const stale = [...all].filter(([, at]) => at < cutoff).map(([k]) => k);
    for (let i = 0; i < stale.length; i += 128)
      await this.ctx.storage.delete(stale.slice(i, i + 128));
    return new Map([...all].filter(([, at]) => at >= cutoff));
  }

  private async replayRevocations(engine: WebSocket): Promise<void> {
    for (const [key, at] of await this.revocations()) {
      const [, kind, id] = /^revoke:([du]):(.*)$/s.exec(key) ?? [];
      if (kind === "d") send(engine, { t: "revoke", device: id, at });
      else if (kind === "u") send(engine, { t: "revoke", user: id, at });
    }
  }

  /** The engine unlinked itself (`raptr unlink`): the machine leaves its org's list. */
  private async engineUnlinked(att: EngineAttachment): Promise<void> {
    await this.env.DB.prepare(
      "UPDATE machines SET unlinked_at = COALESCE(unlinked_at, ?), online = 0, last_seen = ? WHERE id = ?",
    )
      .bind(now(), now(), att.machineId)
      .run();
    await this.env.DB.prepare(
      "INSERT INTO audit (at, org_id, machine_id, action) SELECT ?, org_id, id, 'machine_unlinked' FROM machines WHERE id = ?",
    )
      .bind(now(), att.machineId)
      .run();
    this.unlink();
  }

  private unlink(): void {
    for (const ws of this.ctx.getWebSockets("engine")) {
      const att = ws.deserializeAttachment() as EngineAttachment;
      if (att.authed) send(ws, { t: "unlink" });
      ws.serializeAttachment({
        ...att,
        authed: false,
        unlinked: true,
        dead: true,
      } satisfies EngineAttachment);
      close(ws, Close.unlinked, "unlinked");
    }
    for (const ws of this.liveClients()) this.endClient(ws, Close.unlinked, "unlinked", false);
  }

  // --- Timeouts ----------------------------------------------------------------------------

  private async scheduleSweep(at: number): Promise<void> {
    const current = await this.ctx.storage.getAlarm();
    if (current === null || current > at) await this.ctx.storage.setAlarm(at);
  }

  /** Drops engines that never authenticated and sessions that never opened. */
  override async alarm(): Promise<void> {
    const t = Date.now();
    let next = Number.POSITIVE_INFINITY;
    for (const ws of this.ctx.getWebSockets()) {
      const att = ws.deserializeAttachment() as Attachment;
      if (att.role === "engine" && !att.authed && !att.dead) {
        // Unlinked machines too: an engine that never proves its key doesn't linger.
        if (t >= att.at + AUTH_TIMEOUT)
          this.dropEngine(ws, att, Close.unauthorized, "auth timeout");
        else next = Math.min(next, att.at + AUTH_TIMEOUT);
      } else if (att.role === "client" && (att.state === "new" || att.state === "opening")) {
        if (t >= att.at + OPEN_TIMEOUT)
          this.endClient(ws, Close.timeout, "timeout", true, "timeout");
        else next = Math.min(next, att.at + OPEN_TIMEOUT);
      }
    }
    if (next !== Number.POSITIVE_INFINITY) await this.ctx.storage.setAlarm(next);
  }
}
