// The per-machine relay, end to end through the Worker: a fake engine and a fake app over
// real WebSockets, with E2E, revocation, unlinking, limits and timeouts.
import { runDurableObjectAlarm, runInDurableObject } from "cloudflare:test";
import { env } from "cloudflare:workers";
import { engineAuthMessage, importPublicKey, importSeed, signText } from "@raptr/protocol/link";
import { describe, expect, it } from "vitest";
import { MAX_SESSIONS, REVOCATION_TTL } from "../src/relay.ts";
import { Api, mustOpen, nowSec, openSocket, pair, proof, signUp } from "./helpers/api.ts";
import {
  connectEngine,
  engineAcceptOpen,
  linkToken,
  openClient,
  openE2ESession,
} from "./helpers/engine.ts";
import vectors from "./vectors/e2e.json";

const cloudKey = () => importPublicKey(vectors.tokens.cloud_key.public);

async function setup() {
  const ada = await signUp();
  const machine = await pair(ada);
  const engine = await connectEngine(machine, { version: "0.1.1" });
  return { ada, machine, engine };
}

describe("engine socket", () => {
  it("authenticates with the machine key over the server's nonce, and shows online", async () => {
    const { ada, machine } = await setup();
    const list = await ada.api.get("/v1/machines");
    expect(list.body[0]).toMatchObject({ id: machine.id, online: true, version: "0.1.1" });
    expect(list.body[0].last_seen).toBeGreaterThan(0);
  });

  it("closes with 4001 on a bad signature, a stale timestamp, or a frame before auth", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    const wrongKey = await importSeed(crypto.getRandomValues(new Uint8Array(32)));

    const e1 = await mustOpen(`/v1/machines/${machine.id}/engine`);
    const { nonce } = await e1.next("nonce");
    const ts = nowSec();
    e1.send({
      t: "auth",
      machine_id: machine.id,
      ts,
      sig: await signText(wrongKey, engineAuthMessage(machine.id, ts, nonce)),
    });
    expect((await e1.waitClose()).code).toBe(4001);

    const e2 = await mustOpen(`/v1/machines/${machine.id}/engine`);
    const n2 = (await e2.next("nonce")).nonce;
    const old = nowSec() - 301;
    e2.send({
      t: "auth",
      machine_id: machine.id,
      ts: old,
      sig: await signText(machine.key, engineAuthMessage(machine.id, old, n2)),
    });
    expect((await e2.waitClose()).code).toBe(4001);

    // Signing another connection's nonce doesn't work either.
    const e3 = await mustOpen(`/v1/machines/${machine.id}/engine`);
    await e3.next("nonce");
    e3.send({
      t: "auth",
      machine_id: machine.id,
      ts,
      sig: await signText(machine.key, engineAuthMessage(machine.id, ts, nonce)),
    });
    expect((await e3.waitClose()).code).toBe(4001);

    const e4 = await mustOpen(`/v1/machines/${machine.id}/engine`);
    e4.send({ t: "opened", session: "x" });
    expect((await e4.waitClose()).code).toBe(4001);

    expect((await ada.api.get("/v1/machines")).body[0].online).toBe(false);
  });

  it("drops an engine that never authenticates", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    const e = await mustOpen(`/v1/machines/${machine.id}/engine`);
    await e.next("nonce");
    const stub = env.MACHINE.get(env.MACHINE.idFromName(machine.id));
    // The sweep runs 10 s after connecting; pretend that time has passed.
    await new Promise((r) => setTimeout(r, 50));
    const { runInDurableObject } = await import("cloudflare:test");
    await runInDurableObject(stub, (_obj, state) => {
      for (const ws of state.getWebSockets("engine")) {
        ws.serializeAttachment({ ...ws.deserializeAttachment(), at: 0 });
      }
    });
    expect(await runDurableObjectAlarm(stub)).toBe(true);
    expect((await e.waitClose()).code).toBe(4001);
  });

  it("makes room for a real engine when sockets without the key pile up", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    // Someone knocking from many addresses fills the waiting room…
    const knocking = [];
    for (let i = 0; i < 8; i++) {
      const s = await mustOpen(`/v1/machines/${machine.id}/engine`, {
        "cf-connecting-ip": `198.51.100.${i}`,
      });
      await s.next("nonce");
      knocking.push(s);
    }
    // …but the real engine still gets in: the oldest knocker goes instead.
    const real = await connectEngine(machine);
    expect((await knocking[0]?.waitClose())?.code).toBe(4008);
    real.send({ t: "ping" });
    expect(await real.next("pong")).toEqual({ t: "pong" });
    expect((await ada.api.get("/v1/machines")).body[0].online).toBe(true);
    for (const s of knocking) s.close();
  });

  it("caps waiting sockets per address (IPv6 by /64)", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    const open = async (ip: string) => {
      const s = await mustOpen(`/v1/machines/${machine.id}/engine`, { "cf-connecting-ip": ip });
      await s.next("nonce");
      return s;
    };
    const first = await open("2001:db8:1:2::1");
    await open("2001:db8:1:2::2");
    await open("2001:db8:1:2:aaaa::3");
    // A fourth from the same /64 pushes out that /64's oldest.
    const fourth = await open("2001:db8:1:2:ffff:ffff:ffff:ffff");
    expect((await first.waitClose()).code).toBe(4008);
    fourth.close();
  });

  it("times out waiting sockets on an unlinked machine too", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    await ada.api.del(`/v1/machines/${machine.id}`);
    const e = await mustOpen(`/v1/machines/${machine.id}/engine`);
    await e.next("nonce");
    const stub = env.MACHINE.get(env.MACHINE.idFromName(machine.id));
    const { runInDurableObject } = await import("cloudflare:test");
    await runInDurableObject(stub, (_obj, state) => {
      for (const ws of state.getWebSockets("engine")) {
        ws.serializeAttachment({ ...ws.deserializeAttachment(), at: 0 });
      }
    });
    expect(await runDurableObjectAlarm(stub)).toBe(true);
    expect((await e.waitClose()).code).toBe(4001);
  });

  it("is refused for unknown machines, and needs an upgrade", async () => {
    const r = await openSocket("/v1/machines/mch_nope/engine");
    expect(r).toBeInstanceOf(Response);
    expect((r as Response).status).toBe(404);
    const plain = await new Api().get("/v1/machines/mch_nope/engine");
    expect(plain.status).toBe(426);
  });

  it("answers pings without waking the object", async () => {
    const { engine } = await setup();
    engine.send({ t: "ping" });
    expect(await engine.next("pong")).toEqual({ t: "pong" });
  });

  it("replaces an older connection, closing it with 4013", async () => {
    const { machine, engine } = await setup();
    const second = await connectEngine(machine);
    expect((await engine.waitClose()).code).toBe(4013);
    // The replaced socket is never routed to again, even before it finishes closing.
    const stub = env.MACHINE.get(env.MACHINE.idFromName(machine.id));
    const { runInDurableObject } = await import("cloudflare:test");
    await runInDurableObject(stub, (_obj, state) => {
      const live = state
        .getWebSockets("engine")
        .map((ws) => ws.deserializeAttachment() as { authed: boolean; dead?: boolean })
        .filter((a) => a.authed && !a.dead);
      expect(live).toHaveLength(1);
    });
    second.send({ t: "ping" });
    await second.next("pong");
  });

  it("goes offline when the engine disconnects, closing its sessions with 4010", async () => {
    const { ada, machine, engine } = await setup();
    const { client } = await openE2ESession(ada, machine, engine, await cloudKey());
    engine.close();
    expect((await client.waitClose()).code).toBe(4010);
    await expect.poll(async () => (await ada.api.get("/v1/machines")).body[0].online).toBe(false);
  });
});

describe("client sessions", () => {
  it("relays an E2E session: the relay sees only ciphertext", async () => {
    const { ada, machine, engine } = await setup();
    const { client, session, clientChannel, engineChannel } = await openE2ESession(
      ada,
      machine,
      engine,
      await cloudKey(),
    );

    const request = '{"jsonrpc":"2.0","id":1,"method":"list_servers","params":{}}';
    client.send({ t: "data", body: await clientChannel.seal(request) });
    const atEngine = await engine.next("data");
    expect(atEngine.session).toBe(session);
    expect(atEngine.body).not.toContain("list_servers");
    expect(await engineChannel.open(atEngine.body)).toBe(request);

    const reply = '{"jsonrpc":"2.0","id":1,"result":[{"id":"smp","name":"SMP"}]}';
    engine.send({ t: "data", session, body: await engineChannel.seal(reply) });
    const atClient = await client.next("data");
    expect(atClient).toEqual({ t: "data", body: atClient.body });
    expect(await clientChannel.open(atClient.body)).toBe(reply);

    // A renewal rides inside E2E like any message.
    client.send({
      t: "data",
      body: await clientChannel.seal(
        JSON.stringify({ t: "renew", token: await linkToken(ada, machine) }),
      ),
    });
    const renew = JSON.parse(await engineChannel.open((await engine.next("data")).body));
    expect(renew.t).toBe("renew");

    // Closing from the client tells the engine.
    client.send({ t: "close" });
    expect(await engine.next("close")).toEqual({ t: "close", session });
    expect((await client.waitClose()).code).toBe(1000);
  });

  it("closes the client when the engine closes the session", async () => {
    const { ada, machine, engine } = await setup();
    const { client, session } = await openE2ESession(ada, machine, engine, await cloudKey());
    engine.send({ t: "close", session, reason: "idle" });
    const closed = await client.waitClose();
    expect(closed).toEqual({ code: 1000, reason: "idle" });
  });

  it("tells the engine when a client socket just goes away", async () => {
    const { ada, machine, engine } = await setup();
    const { client, session } = await openE2ESession(ada, machine, engine, await cloudKey());
    client.close();
    expect(await engine.next("close")).toMatchObject({ t: "close", session });
  });

  it("passes on the engine's refusal", async () => {
    const { ada, machine, engine } = await setup();
    const client = await openClient(ada, machine);
    client.send({ t: "open", token: await linkToken(ada, machine) });
    const open = await engine.next("open");
    engine.send({ t: "refused", session: open.session, reason: "e2e_required" });
    expect(await client.next("refused")).toEqual({ t: "refused", reason: "e2e_required" });
    expect((await client.waitClose()).code).toBe(4011);
  });

  it("refuses a bad token, another device's token, and another machine's token before the engine sees them", async () => {
    const { ada, machine, engine } = await setup();
    const c1 = await openClient(ada, machine);
    c1.send({ t: "open", token: "nope" });
    expect(await c1.next("refused")).toEqual({ t: "refused", reason: "bad_token" });
    expect((await c1.waitClose()).code).toBe(4001);

    // Same user, another device (a second browser).
    const api2 = new Api();
    const opts = await api2.post("/v1/auth/login/options");
    await api2.post("/v1/auth/login/verify", {
      flow_id: opts.body.flow_id,
      response: await ada.passkey.authenticate(opts.body.options, ada.userId),
    });
    const c2 = await openClient(ada, machine);
    const other = { ...ada, api: api2 };
    await api2.post(`/v1/devices/${(await api2.get("/v1/me")).body.device_id}/key`, {
      public_key: vectors.e2e.device.pub,
    });
    c2.send({ t: "open", token: await linkToken(other, machine) });
    expect((await c2.next("refused")).reason).toBe("bad_token");

    const second = await pair(ada, "second");
    const c3 = await openClient(ada, machine);
    c3.send({ t: "open", token: await linkToken(ada, second) });
    expect((await c3.next("refused")).reason).toBe("bad_token");

    engine.send({ t: "ping" });
    await engine.next("pong");
    expect(engine.frames.filter((f) => f.t === "open")).toEqual([]);
  });

  it("refuses with offline when the engine isn't connected", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    const client = await openClient(ada, machine);
    client.send({ t: "open", token: await linkToken(ada, machine) });
    expect(await client.next("refused")).toEqual({ t: "refused", reason: "offline" });
    expect((await client.waitClose()).code).toBe(4010);
  });

  it("needs open first, and waits for opened before data", async () => {
    const { ada, machine, engine } = await setup();
    const c1 = await openClient(ada, machine);
    c1.send({ t: "data", body: "x" });
    expect((await c1.waitClose()).code).toBe(4002);

    const c2 = await openClient(ada, machine);
    c2.send({ t: "open", token: await linkToken(ada, machine) });
    const open = await engine.next("open");
    c2.send({ t: "data", body: "too soon" });
    expect((await c2.waitClose()).code).toBe(4002);
    expect(await engine.next("close")).toMatchObject({ session: open.session });
  });

  it("times out a session that never opens", async () => {
    const { ada, machine, engine } = await setup();
    const client = await openClient(ada, machine);
    client.send({ t: "open", token: await linkToken(ada, machine) });
    const open = await engine.next("open");
    const stub = env.MACHINE.get(env.MACHINE.idFromName(machine.id));
    const { runInDurableObject } = await import("cloudflare:test");
    await runInDurableObject(stub, (_obj, state) => {
      for (const ws of state.getWebSockets("client"))
        ws.serializeAttachment({ ...ws.deserializeAttachment(), at: 0 });
    });
    await runDurableObjectAlarm(stub);
    expect(await client.next("refused")).toEqual({ t: "refused", reason: "timeout" });
    expect((await client.waitClose()).code).toBe(4012);
    expect(await engine.next("close")).toMatchObject({ session: open.session, reason: "timeout" });
  });

  it("tells the engine to drop sessions the relay doesn't have", async () => {
    const { engine } = await setup();
    engine.send({ t: "data", session: "ghost", body: "x" });
    expect(await engine.next("close")).toEqual({ t: "close", session: "ghost", reason: "gone" });
  });

  it("closes a session whose frame is over 1 MiB", async () => {
    const { ada, machine, engine } = await setup();
    const { client, session } = await openE2ESession(ada, machine, engine, await cloudKey());
    client.send({ t: "data", body: "a".repeat(1024 * 1024) });
    expect((await client.waitClose()).code).toBe(4009);
    expect(await engine.next("close")).toMatchObject({ session, reason: "frame_too_large" });

    const second = await openE2ESession(ada, machine, engine, await cloudKey());
    engine.send({ t: "data", session: second.session, body: "b".repeat(1024 * 1024) });
    expect((await second.client.waitClose()).code).toBe(4009);
    expect(await engine.next("close")).toMatchObject({
      session: second.session,
      reason: "frame_too_large",
    });
  });

  it(`allows ${MAX_SESSIONS} sessions per machine`, async () => {
    const { ada, machine } = await setup();
    const sockets = [];
    for (let i = 0; i < MAX_SESSIONS; i++) sockets.push(await openClient(ada, machine));
    const extra = await openClient(ada, machine);
    expect(await extra.next("refused")).toEqual({ t: "refused", reason: "too_many_sessions" });
    expect((await extra.waitClose()).code).toBe(4008);
    // Closing one frees a slot.
    sockets[0]?.close();
    await sockets[0]?.waitClose();
    await expect
      .poll(async () => {
        const s = await openClient(ada, machine);
        await new Promise((r) => setTimeout(r, 20));
        s.close();
        return s.frames.some((f) => f.reason === "too_many_sessions");
      })
      .toBe(false);
    for (const s of sockets) s.close();
  });
});

describe("authorising client sockets", () => {
  it("needs a session, and an allowed Origin with a cookie", async () => {
    const { ada, machine } = await setup();
    const none = await openSocket(`/v1/machines/${machine.id}/session`);
    expect((none as Response).status).toBe(401);
    const evil = await openSocket(`/v1/machines/${machine.id}/session`, {
      cookie: ada.api.cookie ?? "",
      origin: "https://evil.example",
    });
    expect((evil as Response).status).toBe(403);
    const bob = await signUp("Bob");
    const notYours = await openSocket(`/v1/machines/${machine.id}/session`, {
      cookie: bob.api.cookie ?? "",
      origin: "https://cloud.raptr.dev",
    });
    expect((notYours as Response).status).toBe(404);
  });

  it("takes a single-use ticket instead of a cookie", async () => {
    const { ada, machine, engine } = await setup();
    const { ticket } = (await ada.api.post(`/v1/machines/${machine.id}/ticket`)).body;
    const client = await mustOpen(`/v1/machines/${machine.id}/session?ticket=${ticket}`);
    client.send({ t: "open", token: await linkToken(ada, machine) });
    await engineAcceptOpen(engine, machine, await cloudKey());
    await client.next("opened");
    const again = await openSocket(`/v1/machines/${machine.id}/session?ticket=${ticket}`);
    expect((again as Response).status).toBe(401);
    const other = await pair(ada, "other");
    const wrongMachine = await openSocket(`/v1/machines/${other.id}/session?ticket=${ticket}`);
    expect((wrongMachine as Response).status).toBe(401);
  });

  it("takes a desktop device token as Bearer", async () => {
    const { ada, machine, engine } = await setup();
    const desktop = new Api();
    desktop.origin = undefined;
    const code = await desktop.post("/v1/device/code", {
      name: "Mac",
      public_key: vectors.e2e.device.pub,
    });
    await ada.api.post("/v1/device/approve", {
      user_code: code.body.user_code,
      ...(await proof(ada)),
    });
    const tok = await desktop.post("/v1/device/token", { device_code: code.body.device_code });
    desktop.bearer = tok.body.token;
    const client = await mustOpen(`/v1/machines/${machine.id}/session`, {
      authorization: `Bearer ${tok.body.token}`,
    });
    client.send({
      t: "open",
      token: (await desktop.post(`/v1/machines/${machine.id}/token`)).body.token,
    });
    const { claims } = await engineAcceptOpen(engine, machine, await cloudKey());
    expect(claims).toMatchObject({
      dev: tok.body.device_id,
      dn: "Mac",
      dk: { pub: vectors.e2e.device.pub },
    });
    await client.next("opened");
  });
});

describe("revocation and unlinking", () => {
  it("revoking a device closes its sessions with 4003 and tells the engine", async () => {
    const { ada, machine, engine } = await setup();
    const { client } = await openE2ESession(ada, machine, engine, await cloudKey());
    // Revoke from another session of the same user.
    const api2 = new Api();
    const opts = await api2.post("/v1/auth/login/options");
    await api2.post("/v1/auth/login/verify", {
      flow_id: opts.body.flow_id,
      response: await ada.passkey.authenticate(opts.body.options, ada.userId),
    });
    expect((await api2.del(`/v1/devices/${ada.deviceId}`)).status).toBe(200);
    expect((await client.waitClose()).code).toBe(4003);
    // With Cloud's time, so the engine compares token ages against Cloud's clock.
    const frame = await engine.next("revoke");
    expect(frame).toEqual({ t: "revoke", device: ada.deviceId, at: expect.any(Number) });
    expect(Math.abs(frame.at - nowSec())).toBeLessThanOrEqual(5);
    // The revoked browser can't mint tokens or open sessions any more.
    expect((await ada.api.post(`/v1/machines/${machine.id}/token`)).status).toBe(401);
    expect(
      (
        (await openSocket(`/v1/machines/${machine.id}/session`, {
          cookie: ada.api.cookie ?? "",
          origin: "https://cloud.raptr.dev",
        })) as Response
      ).status,
    ).toBe(401);
  });

  it("signing out revokes too", async () => {
    const { ada, machine, engine } = await setup();
    const { client } = await openE2ESession(ada, machine, engine, await cloudKey());
    await ada.api.post("/v1/auth/logout");
    expect((await client.waitClose()).code).toBe(4003);
    expect(await engine.next("revoke")).toEqual({
      t: "revoke",
      device: ada.deviceId,
      at: expect.any(Number),
    });
  });

  it("replays recent revocations to an engine that was offline, and forgets old ones", async () => {
    const { ada, machine, engine } = await setup();
    engine.close();
    await engine.waitClose();
    const relay = env.MACHINE.get(env.MACHINE.idFromName(machine.id));
    // One from before the window: never replayed, and dropped.
    await runInDurableObject(relay, async (_, state) => {
      await state.storage.put("revoke:u:usr_long_ago", nowSec() - REVOCATION_TTL - 1);
    });
    const t = nowSec();
    await ada.api.post("/v1/auth/logout");

    const back = await connectEngine(machine);
    const frame = await back.next("revoke");
    expect(frame).toEqual({ t: "revoke", device: ada.deviceId, at: expect.any(Number) });
    expect(frame.at).toBeGreaterThanOrEqual(t);
    // Nothing else is replayed (the stale entry is gone).
    back.send({ t: "ping" });
    await back.next("pong");
    expect(back.frames.filter((f) => f.t === "revoke")).toEqual([]);
    const kept = await runInDurableObject(relay, (_, state) =>
      state.storage.list({ prefix: "revoke:" }),
    );
    expect([...kept.keys()]).toEqual([`revoke:d:${ada.deviceId}`]);
  });

  it("unlinking tells the engine (now, or when it next connects) to forget its link", async () => {
    const { ada, machine, engine } = await setup();
    const { client } = await openE2ESession(ada, machine, engine, await cloudKey());
    expect((await ada.api.del(`/v1/machines/${machine.id}`)).status).toBe(200);
    expect(await engine.next("unlink")).toEqual({ t: "unlink" });
    expect((await engine.waitClose()).code).toBe(4004);
    expect((await client.waitClose()).code).toBe(4004);

    // Coming back later, after proving its key, it hears the same.
    const back = await mustOpen(`/v1/machines/${machine.id}/engine`);
    const { nonce } = await back.next("nonce");
    const ts = nowSec();
    back.send({
      t: "auth",
      machine_id: machine.id,
      ts,
      sig: await signText(machine.key, engineAuthMessage(machine.id, ts, nonce)),
    });
    expect(await back.next("unlink")).toEqual({ t: "unlink" });
    expect((await back.waitClose()).code).toBe(4004);
  });

  it("an engine that unlinks itself leaves the list, and its sessions close", async () => {
    const { ada, machine, engine } = await setup();
    const { client } = await openE2ESession(ada, machine, engine, await cloudKey());
    engine.send({ t: "unlink" });
    expect((await engine.waitClose()).code).toBe(4004);
    expect((await client.waitClose()).code).toBe(4004);
    expect((await ada.api.get("/v1/machines")).body).toEqual([]);
    expect((await ada.api.post(`/v1/machines/${machine.id}/token`)).status).toBe(404);
  });

  it("an unlink frame before auth is refused like any other", async () => {
    const ada = await signUp();
    const machine = await pair(ada);
    const e = await mustOpen(`/v1/machines/${machine.id}/engine`);
    await e.next("nonce");
    e.send({ t: "unlink" });
    expect((await e.waitClose()).code).toBe(4001);
    expect((await ada.api.get("/v1/machines")).body).toHaveLength(1);
  });
});
