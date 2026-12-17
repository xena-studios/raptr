// Test clients: an HTTP client with a cookie jar, sign-up, pairing, and WebSocket helpers
// for a fake engine and a fake app.
import { exports } from "cloudflare:workers";
import {
  b64url,
  generateP256,
  importSeed,
  pairConfirmMessage,
  pairPollMessage,
  publicKeyOf,
  randomBytes,
  rawPublic,
  signText,
} from "@raptr/protocol/link";
import { vi } from "vitest";
import { lastLink, sent } from "./mailbox.ts";
import { ORIGIN, Passkey } from "./passkey.ts";

export const BASE = "https://cloud.raptr.dev";
const fetchWorker = (input: string, init?: RequestInit) => exports.default.fetch(input, init);

// biome-ignore lint/suspicious/noExplicitAny: test responses are loose JSON
export type Json = any;

export interface Res {
  status: number;
  body: Json;
  headers: Headers;
}

let ipCounter = 0;
/** A fresh client IP in a /24 of its own, so rate limits (per address and per network)
 *  from one test never reach another. */
export const freshIp = () => {
  const n = ipCounter++;
  return `10.${(n >> 8) & 255}.${n & 255}.1`;
};

export class Api {
  cookie: string | undefined;
  /** The OAuth binding cookie (`__Host-raptr_oauth`), while a provider sign-in is going. */
  oauthCookie: string | undefined;
  bearer: string | undefined;
  ip = freshIp();
  origin: string | undefined = ORIGIN;

  async req(
    method: string,
    path: string,
    body?: unknown,
    headers: Record<string, string> = {},
  ): Promise<Res> {
    return this.send(
      method,
      path,
      body === undefined ? undefined : JSON.stringify(body),
      body === undefined ? headers : { "content-type": "application/json", ...headers },
    );
  }

  /** A request with a raw body (a picture upload). */
  async send(
    method: string,
    path: string,
    body?: BodyInit,
    headers: Record<string, string> = {},
  ): Promise<Res> {
    const h = new Headers({ "cf-connecting-ip": this.ip, ...headers });
    if (method !== "GET" && !("x-raptr" in headers)) h.set("x-raptr", "1");
    const cookies = [this.cookie, this.oauthCookie].filter(Boolean).join("; ");
    if (cookies && !("cookie" in headers)) h.set("cookie", cookies);
    if (this.bearer) h.set("authorization", `Bearer ${this.bearer}`);
    if (this.origin) h.set("origin", this.origin);
    const res = await fetchWorker(`${BASE}${path}`, {
      method,
      headers: h,
      body,
      redirect: "manual",
    });
    for (const set of res.headers.getSetCookie()) {
      const value = set.split(";")[0] as string;
      const empty = value.endsWith("=");
      if (value.startsWith("__Host-raptr_session=")) this.cookie = empty ? undefined : value;
      if (value.startsWith("__Host-raptr_oauth=")) this.oauthCookie = empty ? undefined : value;
    }
    const text = await res.text();
    let parsed: Json = text;
    try {
      parsed = JSON.parse(text);
    } catch {
      // not JSON
    }
    return { status: res.status, body: parsed, headers: res.headers };
  }

  get = (path: string) => this.req("GET", path);
  post = (path: string, body: unknown = {}) => this.req("POST", path, body);
  patch = (path: string, body: unknown) => this.req("PATCH", path, body);
  put = (path: string, body: unknown) => this.req("PUT", path, body);
  del = (path: string, body?: unknown) => this.req("DELETE", path, body);
}

export interface User {
  api: Api;
  userId: string;
  deviceId: string;
  email: string;
  /** Its passkey (2FA is on), unless signed up with `{ passkey: false }`. */
  passkey: Passkey;
  /** The recovery codes adding the passkey made. */
  recoveryCodes: string[];
  /** The browser's P-256 device key (E2E). */
  deviceKey: CryptoKeyPair;
}

let people = 0;

/** Makes an account the way people do: an email link (named `name`), then by default a
 *  passkey added from the signed-in browser. */
export async function signUp(name = "Ada", opts: { passkey?: boolean } = {}): Promise<User> {
  const api = new Api();
  const deviceKey = await generateP256();
  const email = `${name.toLowerCase().replace(/\W/g, "")}${++people}@example.com`;
  const device = { name: `${name}'s browser`, public_key: await rawPublic(deviceKey.publicKey) };
  const start = await api.post("/v1/auth/email/start", { email, name });
  if (start.status !== 200) throw new Error(`email/start: ${JSON.stringify(start.body)}`);
  // The browser opening the link says what it is (and its key).
  const verify = await api.post("/v1/auth/email/verify", { token: lastLink(email).token, device });
  if (verify.status !== 200) throw new Error(`email/verify: ${JSON.stringify(verify.body)}`);
  const passkey = await Passkey.create();
  let recoveryCodes: string[] = [];
  if (opts.passkey !== false) {
    recoveryCodes = await addPasskey(api, passkey);
    // Its security notice goes after the answer: wait for it, so it can't land in a test's
    // own count of emails later.
    await vi.waitFor(() => {
      if (!sent.some((m) => m.to === email && m.type === "security_notice"))
        throw new Error("no notice yet");
    });
  }
  return {
    api,
    userId: verify.body.user_id,
    deviceId: verify.body.device_id,
    email,
    passkey,
    recoveryCodes,
    deviceKey,
  };
}

/** A fresh check with `passkey` (`user`'s): the body part a sensitive change takes. */
export async function withPasskey(api: Api, passkey: Passkey, userId: string) {
  const re = await api.post("/v1/auth/reauth/options");
  if (re.status !== 200) throw new Error(`reauth/options: ${JSON.stringify(re.body)}`);
  return {
    passkey: {
      flow_id: re.body.flow_id,
      response: await passkey.authenticate(re.body.options, userId),
    },
  };
}

/** A fresh check with `user`'s own passkey. */
export const proof = (user: User) => withPasskey(user.api, user.passkey, user.userId);

/** Adds `passkey` to the signed-in account; the recovery codes if it was the first factor.
 *  With 2FA on, `check` is the fresh check (`proof(user)`, or `{ code }`). */
export async function addPasskey(
  api: Api,
  passkey: Passkey,
  name = "Passkey",
  check: object = {},
): Promise<string[]> {
  const opts = await api.post("/v1/auth/passkeys/options", check);
  if (opts.status !== 200) throw new Error(`passkeys/options: ${JSON.stringify(opts.body)}`);
  const added = await api.post("/v1/auth/passkeys", {
    flow_id: opts.body.flow_id,
    response: await passkey.register(opts.body.options),
    name,
  });
  if (added.status !== 200) throw new Error(`passkeys: ${JSON.stringify(added.body)}`);
  return added.body.recovery_codes ?? [];
}

export interface Machine {
  id: string;
  orgId: string;
  key: CryptoKey;
  publicKey: string;
}

/** Pairs a fake engine with the user's account (or `orgId`): start, claim, poll. */
export async function pair(user: User, name = "box", orgId?: string): Promise<Machine> {
  const engine = new Api();
  engine.origin = undefined;
  const key = await importSeed(randomBytes(32));
  const publicKey = await publicKeyOf(key);
  const start = await engine.post("/v1/pair/start", {
    machine_public_key: publicKey,
    name,
    os: "linux",
    arch: "x86_64",
    version: "0.1.0",
  });
  if (start.status !== 200) throw new Error(`pair/start: ${JSON.stringify(start.body)}`);
  const claim = await user.api.post("/v1/pair/claim", {
    code: start.body.code,
    ...(orgId ? { org_id: orgId } : {}),
  });
  if (claim.status !== 200) throw new Error(`pair/claim: ${JSON.stringify(claim.body)}`);
  const poll = await pollPair(engine, start.body.pair_id, key);
  if (poll.status !== 200) throw new Error(`pair/poll: ${JSON.stringify(poll.body)}`);
  const confirm = await confirmPair(engine, start.body.pair_id, key, true);
  if (confirm.status !== 200) throw new Error(`pair/confirm: ${JSON.stringify(confirm.body)}`);
  return { id: poll.body.machine_id, orgId: poll.body.org_id, key, publicKey };
}

export async function pollPair(
  engine: Api,
  pairId: string,
  key: CryptoKey,
  ts = Math.floor(Date.now() / 1000),
) {
  return engine.post("/v1/pair/poll", {
    pair_id: pairId,
    ts,
    sig: await signText(key, pairPollMessage(pairId, ts)),
  });
}

/** The machine's owner answers the claim (signed with the machine key). */
export async function confirmPair(
  engine: Api,
  pairId: string,
  key: CryptoKey,
  accept: boolean,
  ts = Math.floor(Date.now() / 1000),
) {
  return engine.post("/v1/pair/confirm", {
    pair_id: pairId,
    ts,
    accept,
    sig: await signText(key, pairConfirmMessage(pairId, ts, accept)),
  });
}

// --- WebSockets ------------------------------------------------------------------------------

export class Socket {
  readonly frames: Json[] = [];
  closed: { code: number; reason: string } | null = null;
  private waiters: (() => void)[] = [];

  constructor(public ws: WebSocket) {
    ws.addEventListener("message", (e) => {
      this.frames.push(JSON.parse(e.data as string));
      this.wake();
    });
    ws.addEventListener("close", (e) => {
      this.closed = { code: e.code, reason: e.reason };
      this.wake();
    });
  }

  private wake() {
    for (const w of this.waiters.splice(0)) w();
  }

  private async waitFor<T>(check: () => T | undefined, what: string, timeout = 3000): Promise<T> {
    const deadline = Date.now() + timeout;
    for (;;) {
      const v = check();
      if (v !== undefined) return v;
      const left = deadline - Date.now();
      if (left <= 0)
        throw new Error(`timed out waiting for ${what}; frames: ${JSON.stringify(this.frames)}`);
      await new Promise<void>((resolve) => {
        const t = setTimeout(resolve, left);
        this.waiters.push(() => {
          clearTimeout(t);
          resolve();
        });
      });
    }
  }

  /** The next frame (optionally of type `t`), removing it and anything before it. */
  next(t?: string, timeout?: number): Promise<Json> {
    return this.waitFor(
      () => {
        const i = this.frames.findIndex((f) => t === undefined || f.t === t);
        if (i < 0) return undefined;
        return this.frames.splice(0, i + 1)[i];
      },
      t ?? "a frame",
      timeout,
    );
  }

  waitClose(timeout?: number): Promise<{ code: number; reason: string }> {
    return this.waitFor(() => this.closed ?? undefined, "close", timeout);
  }

  send(frame: Json): void {
    this.ws.send(typeof frame === "string" ? frame : JSON.stringify(frame));
  }

  close(code = 1000): void {
    try {
      this.ws.close(code);
    } catch {
      // already closed
    }
  }
}

/** Opens a WebSocket on the Worker; returns the HTTP response when it wasn't upgraded. */
export async function openSocket(
  path: string,
  headers: Record<string, string> = {},
): Promise<Socket | Response> {
  const res = await fetchWorker(`${BASE}${path}`, {
    headers: { Upgrade: "websocket", ...headers },
  });
  if (!res.webSocket) return res;
  res.webSocket.accept();
  return new Socket(res.webSocket);
}

export async function mustOpen(
  path: string,
  headers: Record<string, string> = {},
): Promise<Socket> {
  const s = await openSocket(path, headers);
  if (s instanceof Response) throw new Error(`no upgrade: ${s.status} ${await s.text()}`);
  return s;
}

export const nowSec = () => Math.floor(Date.now() / 1000);
export const randomId = () => b64url(randomBytes(8));
