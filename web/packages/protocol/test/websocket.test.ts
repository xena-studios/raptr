// The `websocket` transport: the client side of the end-to-end encryption against the
// shared vectors (web/apps/cloud/test/vectors/e2e.json, which the engine and Cloud also
// check), and sessions through the fake relay (the real handshake and sealing, the engine
// side from @raptr/protocol/link): calls, events, renewal, reconnects and the states.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { CloudSession, type ConnectionState, type Event, RpcError } from "../src";
import { FakeCloud } from "../src/fake";
import {
  clientFinish,
  E2EChannel,
  type E2EError,
  fromB64url,
  generateP256,
  importP256Private,
  rawPublic,
} from "../src/link";

const vectors = JSON.parse(
  readFileSync(new URL("../../../apps/cloud/test/vectors/e2e.json", import.meta.url), "utf8"),
);
const v = vectors.e2e;

/** A P-256 key pair from the vectors' JWK parts. */
async function pair(k: { d: string; x: string; y: string }): Promise<CryptoKeyPair> {
  const privateKey = await importP256Private(k);
  const publicKey = await crypto.subtle.importKey(
    "jwk",
    { kty: "EC", crv: "P-256", x: k.x, y: k.y },
    { name: "ECDH", namedCurve: "P-256" },
    true,
    [],
  );
  return { privateKey, publicKey };
}

async function clientChannel(): Promise<E2EChannel> {
  return clientFinish({
    reply: v.engine_hello,
    ephemeral: await pair(v.client_ephemeral),
    devicePrivate: await importP256Private(v.device),
    machineId: v.machine_id,
    machinePublicKey: v.machine_key.public,
    session: v.session,
  });
}

describe("end-to-end encryption, client side (shared vectors)", () => {
  it("finishes the handshake from the engine's signed hello and derives the key", async () => {
    expect(await rawPublic((await pair(v.client_ephemeral)).publicKey)).toBe(v.client_hello.epk);
    const channel = await clientChannel();
    // The derived key seals the client's messages to exactly the vectors' bodies.
    const keyed = await E2EChannel.create(fromB64url(v.key), "client");
    for (const m of v.messages.filter((x: { dir: string }) => x.dir === "client_to_engine")) {
      const body = await channel.seal(m.plaintext);
      expect(body).toBe(m.body);
      expect(await keyed.seal(m.plaintext)).toBe(m.body);
    }
  });

  it("opens the engine's messages in order", async () => {
    const channel = await clientChannel();
    for (const m of v.messages.filter((x: { dir: string }) => x.dir === "engine_to_client"))
      expect(await channel.open(m.body)).toBe(m.plaintext);
  });

  it("refuses a hello the machine key didn't sign", async () => {
    await expect(
      clientFinish({
        reply: {
          ...v.engine_hello,
          sig: v.engine_hello.sig.replace(/^./, (c: string) => (c === "A" ? "B" : "A")),
        },
        ephemeral: await pair(v.client_ephemeral),
        devicePrivate: await importP256Private(v.device),
        machineId: v.machine_id,
        machinePublicKey: v.machine_key.public,
        session: v.session,
      }),
    ).rejects.toMatchObject({ code: "bad_engine_signature" });
  });

  it("refuses the vectors' bad engine hellos and bad keys", async () => {
    for (const r of v.hello_rejects) {
      await expect(
        clientFinish({
          reply: r.hello,
          ephemeral: await pair(v.client_ephemeral),
          devicePrivate: await importP256Private(v.device),
          machineId: v.machine_id,
          machinePublicKey: v.machine_key.public,
          session: v.session,
        }),
        r.why,
      ).rejects.toMatchObject({ code: r.error });
    }
    for (const k of v.bad_keys) {
      await expect(
        clientFinish({
          reply: { ...v.engine_hello, epk: k.epk },
          ephemeral: await pair(v.client_ephemeral),
          devicePrivate: await importP256Private(v.device),
          machineId: v.machine_id,
          machinePublicKey: v.machine_key.public,
          session: v.session,
        }),
        k.why,
      ).rejects.toThrow();
    }
  });

  it("rejects replays, reordering, the wrong direction and tampering", async () => {
    const fromEngine = v.messages.filter((x: { dir: string }) => x.dir === "engine_to_client");
    for (const r of v.rejects.filter((x: { receiver: string }) => x.receiver === "client")) {
      const channel = await clientChannel();
      for (const m of fromEngine.slice(0, r.expect_counter)) await channel.open(m.body);
      await expect(channel.open(r.body)).rejects.toMatchObject({
        code: r.error,
      } as Partial<E2EError>);
    }
  });
});

// Sessions through the fake relay -------------------------------------------------------

const fast = { backoff: { first: 20, max: 80 }, keepalive: { ping: 1000, dead: 5000 } };

async function setup(options: { online?: boolean } = {}) {
  const cloud = new FakeCloud({ signedIn: true, speed: 0 });
  const device = await generateP256();
  // Signing in registers the device's key, which link tokens then carry.
  await cloud.request("POST", "/v1/auth/login/verify", {
    flow_id: "f",
    response: {},
    device: { public_key: await rawPublic(device.publicKey) },
  });
  if (options.online === false) cloud.setOnline("mch_fakefriendsbox", false);
  const states: ConnectionState["state"][] = [];
  let source = cloud.sessionSource(async () => device.privateKey);
  const sockets: string[] = [];
  const opened = source.socket;
  source = {
    ...source,
    socket: (url) => {
      sockets.push(url);
      return opened?.(url) as never;
    },
  };
  const session = new CloudSession(
    "mch_fakefriendsbox",
    source,
    { appVersion: "1.0.0", ...fast },
    (s) => states.push(s.state),
  );
  return { cloud, session, states, sockets, device };
}

const until = async (check: () => boolean, ms = 3000) => {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) throw new Error("timed out");
    await new Promise((r) => setTimeout(r, 5));
  }
};

describe("CloudSession", () => {
  it("connects on first use, sealed, and calls go through", async () => {
    const { session, states, sockets } = await setup();
    const servers = (await session.call("list_servers", {})) as { id: string }[];
    expect(servers.map((s) => s.id)).toEqual(["friends", "crew"]);
    expect(sockets[0]).toMatch(/\/v1\/machines\/mch_fakefriendsbox\/session\?ticket=tkt_/);
    await until(() => session.state.state === "connected");
    expect(states).not.toContain("offline");
    session.close();
  });

  it("streams the engine's events to subscribers", async () => {
    const { session, cloud } = await setup();
    const got: Event[] = [];
    const stop = session.subscribe({ servers: null, console: true, stats: false }, (e) =>
      got.push(e),
    );
    await until(() => session.state.state === "connected");
    // The subscription reaches the engine once the session is up.
    await new Promise((r) => setTimeout(r, 50));
    cloud.engineOf("mch_fakefriendsbox")?.emitEvent({ type: "servers_changed" } as Event);
    await until(() => got.some((e) => e.type === "servers_changed"));
    stop();
    session.close();
  });

  it("refuses local-only methods for Link callers", async () => {
    const { session } = await setup();
    await expect(session.call("open_path", { path: "/" })).rejects.toBeInstanceOf(RpcError);
    session.close();
  });

  it("reconnects after the relay drops it, and asks for events again", async () => {
    const { session, cloud, sockets } = await setup();
    const got: Event[] = [];
    session.subscribe({ servers: null, console: false, stats: false }, (e) => got.push(e));
    await until(() => session.state.state === "connected");
    cloud.setOnline("mch_fakefriendsbox", false);
    await until(() => session.state.state !== "connected");
    cloud.setOnline("mch_fakefriendsbox", true);
    await until(() => session.state.state === "connected", 5000);
    expect(sockets.length).toBeGreaterThanOrEqual(2);
    await new Promise((r) => setTimeout(r, 50));
    cloud.engineOf("mch_fakefriendsbox")?.emitEvent({ type: "servers_changed" } as Event);
    await until(() => got.length > 0);
    session.close();
  });

  it("reports an offline machine and keeps trying", async () => {
    const { session, sockets } = await setup({ online: false });
    session.subscribe({ servers: null, console: false, stats: false }, () => {});
    await until(() => sockets.length >= 3, 5000);
    expect(["reconnecting", "offline"]).toContain(session.state.state);
    expect((session.state as { reason?: string }).reason).toMatch(/isn't connected/);
    await expect(session.call("list_servers", {})).rejects.toBeInstanceOf(RpcError);
    session.close();
  });

  it("stops for good when Cloud says the device is signed out", async () => {
    const { session, cloud } = await setup();
    cloud.signedIn = false;
    session.subscribe({ servers: null, console: false, stats: false }, () => {});
    await until(() => session.state.state === "offline");
    expect((session.state as { reason: string }).reason).toMatch(/Sign in to Raptr Cloud again/);
  });

  it("reconnects with a fresh token when the user's access changes (4014)", async () => {
    const { session, cloud, sockets } = await setup();
    session.subscribe({ servers: null, console: false, stats: false }, () => {});
    await until(() => session.state.state === "connected");
    const before = sockets.length;
    // A new role closes the session as the relay does (4014, access_changed).
    cloud.actAs("viewer");
    await until(() => sockets.length > before && session.state.state === "connected", 5000);
    const hello = (await session.call("hello", {})) as { caller: { role: string | null } };
    expect(hello.caller.role).toBe("viewer");
    session.close();
  });

  it("stops for good when the machine's hello isn't signed by its key", async () => {
    const { session } = await setup();
    // A relay that swapped the machine's key (a hostile Cloud) can't pass the pin: here
    // the pin is another machine's key.
    const s = session as unknown as { source: { machineKey: () => Promise<string> } };
    s.source.machineKey = async () => vectors.tokens.other_key.public;
    session.subscribe({ servers: null, console: false, stats: false }, () => {});
    await until(() => session.state.state === "offline");
    expect((session.state as { reason: string }).reason).toMatch(/identity didn't check out/);
  });

  it("renews its token inside the session before it runs out", async () => {
    const cloud = new FakeCloud({ signedIn: true, speed: 0 });
    const device = await generateP256();
    await cloud.request("POST", "/v1/auth/login/verify", {
      device: { public_key: await rawPublic(device.publicKey) },
    });
    const base = cloud.sessionSource(async () => device.privateKey);
    let tokens = 0;
    const session = new CloudSession(
      "mch_fakefriendsbox",
      {
        ...base,
        // A short-lived token: renewed at 80% (the floor is 5 s, so ask for that).
        token: async (m) => {
          tokens++;
          const t = await base.token(m);
          return { ...t, expires_in: 0.01 };
        },
      },
      { appVersion: "1.0.0", ...fast },
    );
    await session.call("hello", {});
    expect(tokens).toBe(1);
    await until(() => tokens >= 2, 7000);
    // Still usable after the renewal.
    await expect(session.call("list_servers", {})).resolves.toBeTruthy();
    session.close();
  }, 10_000);
});
