// Pairing, the machine list, link tokens and tickets.
import { env } from "cloudflare:workers";
import { importPublicKey, importSeed, publicKeyOf } from "@raptr/protocol/link";
import { describe, expect, it } from "vitest";
import { verifyLinkToken, verifyTicket } from "../src/link/token.ts";
import { Api, confirmPair, nowSec, pair, pollPair, signUp } from "./helpers/api.ts";
import vectors from "./vectors/e2e.json";

const cloudKey = () => importPublicKey(vectors.tokens.cloud_key.public);

async function startPair(name = "box") {
  const engine = new Api();
  engine.origin = undefined;
  const key = await importSeed(crypto.getRandomValues(new Uint8Array(32)));
  const res = await engine.post("/v1/pair/start", {
    machine_public_key: await publicKeyOf(key),
    name,
    os: "linux",
    arch: "aarch64",
    version: "0.1.0",
  });
  return { engine, key, res };
}

describe("pairing", () => {
  it("start → claim → poll links the machine to the user's org", async () => {
    const ada = await signUp();
    const { engine, key, res } = await startPair();
    expect(res.status).toBe(200);
    expect(res.body.code).toMatch(/^[A-HJKMNP-Z2-9]{4}-[A-HJKMNP-Z2-9]{4}$/);
    expect(res.body).toMatchObject({ expires_in: 600, interval: 3 });
    expect(res.body.verification_uri_complete).toBe(
      `https://cloud.raptr.dev/pair?code=${res.body.code}`,
    );

    const pending = await pollPair(engine, res.body.pair_id, key);
    expect(pending.body.error).toBe("authorization_pending");

    const claim = await ada.api.post("/v1/pair/claim", {
      code: res.body.code.replace("-", " ").toLowerCase(),
    });
    expect(claim.status).toBe(200);
    expect(claim.body).toMatchObject({
      name: "box",
      os: "linux",
      arch: "aarch64",
      online: false,
      role: "owner",
    });

    await env.DB.prepare("UPDATE pair_codes SET last_polled_at = 0 WHERE pair_id = ?")
      .bind(res.body.pair_id)
      .run();
    const done = await pollPair(engine, res.body.pair_id, key);
    expect(done.status).toBe(200);
    expect(done.body).toEqual({
      machine_id: claim.body.id,
      org_id: claim.body.org_id,
      cloud_public_key: vectors.tokens.cloud_key.public,
      cloud_url: "https://cloud.raptr.dev",
      // Who claimed it, for the machine's owner to confirm.
      account: { id: ada.userId, name: "Ada", email: ada.email },
    });
    // The code is spent.
    expect((await ada.api.post("/v1/pair/claim", { code: res.body.code })).body.error).toBe(
      "invalid_code",
    );
    // Only the machine key confirms.
    const other = await importSeed(crypto.getRandomValues(new Uint8Array(32)));
    expect((await confirmPair(engine, res.body.pair_id, other, true)).status).toBe(401);
    expect((await confirmPair(engine, res.body.pair_id, key, true)).body).toEqual({
      ok: true,
      accepted: true,
    });
    // Single use.
    expect((await pollPair(engine, res.body.pair_id, key)).body.error).toBe("expired_token");
    expect((await ada.api.get("/v1/machines")).body).toHaveLength(1);

    const me = await ada.api.get("/v1/me");
    expect(claim.body.org_id).toBe(me.body.org.id);
  });

  it("a claim the machine's owner declines leaves the account", async () => {
    const ada = await signUp();
    const { engine, key, res } = await startPair();
    await ada.api.post("/v1/pair/claim", { code: res.body.code });
    expect((await confirmPair(engine, res.body.pair_id, key, false)).body.accepted).toBe(false);
    expect((await ada.api.get("/v1/machines")).body).toEqual([]);
    expect((await pollPair(engine, res.body.pair_id, key)).body.error).toBe("expired_token");
  });

  it("a claim nobody confirms in time leaves the account", async () => {
    const ada = await signUp();
    const { engine, key, res } = await startPair();
    await ada.api.post("/v1/pair/claim", { code: res.body.code });
    await env.DB.prepare("UPDATE pair_codes SET expires_at = 1 WHERE pair_id = ?")
      .bind(res.body.pair_id)
      .run();
    expect((await confirmPair(engine, res.body.pair_id, key, true)).body.error).toBe(
      "expired_token",
    );
    expect((await ada.api.get("/v1/machines")).body).toEqual([]);
  });

  it("polls only with the key that started pairing, and a fresh timestamp", async () => {
    const { engine, res } = await startPair();
    const other = await importSeed(crypto.getRandomValues(new Uint8Array(32)));
    expect((await pollPair(engine, res.body.pair_id, other)).status).toBe(401);
    const mine = await startPair();
    const stale = await pollPair(mine.engine, mine.res.body.pair_id, mine.key, nowSec() - 301);
    expect(stale.body.error).toBe("bad_signature");
  });

  it("slows down fast pollers", async () => {
    const { engine, key, res } = await startPair();
    await pollPair(engine, res.body.pair_id, key);
    expect((await pollPair(engine, res.body.pair_id, key)).body.error).toBe("slow_down");
  });

  it("refuses expired and malformed codes, and bad machine keys", async () => {
    const ada = await signUp();
    const { res } = await startPair();
    await env.DB.prepare("UPDATE pair_codes SET expires_at = 0 WHERE pair_id = ?")
      .bind(res.body.pair_id)
      .run();
    expect((await ada.api.post("/v1/pair/claim", { code: res.body.code })).body.error).toBe(
      "invalid_code",
    );
    expect((await ada.api.post("/v1/pair/claim", { code: "nope" })).body.error).toBe(
      "invalid_code",
    );
    const bad = await new Api().post("/v1/pair/start", {
      machine_public_key: "AAAA",
      name: "x",
      os: "linux",
      arch: "x86_64",
      version: "0.1.0",
    });
    expect(bad.status).toBe(400);
  });

  it("needs a session to claim", async () => {
    const { res } = await startPair();
    expect((await new Api().post("/v1/pair/claim", { code: res.body.code })).status).toBe(401);
  });

  it("rate-limits starting and claiming per IP", async () => {
    const engine = new Api();
    let status = 0;
    for (let i = 0; i < 11; i++) {
      status = (
        await engine.post("/v1/pair/start", {
          machine_public_key: vectors.e2e.machine_key.public,
          name: "x",
          os: "linux",
          arch: "x86_64",
          version: "0.1.0",
        })
      ).status;
    }
    expect(status).toBe(429);

    const ada = await signUp();
    for (let i = 0; i < 10; i++) await ada.api.post("/v1/pair/claim", { code: "AAAA-AAAA" });
    const limited = await ada.api.post("/v1/pair/claim", { code: "AAAA-AAAA" });
    expect(limited.status).toBe(429);
  });

  it("limits claims per account from any address, and wrong codes from everyone", async () => {
    const ada = await signUp();
    let status = 0;
    for (let i = 0; i < 21; i++) {
      ada.api.ip = `203.0.113.${i}`;
      status = (await ada.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status;
    }
    expect(status).toBe(429);

    // Thousands of accounts guessing together hit the shared breaker.
    const window = Math.floor(nowSec() / 600) * 600;
    await env.DB.prepare(
      "INSERT INTO rate_limits (key, window, count) VALUES ('pair-claim-failed:all', ?, 20000) ON CONFLICT (key, window) DO UPDATE SET count = 20000",
    )
      .bind(window)
      .run();
    const bob = await signUp();
    expect((await bob.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status).toBe(429);
    await env.DB.prepare("DELETE FROM rate_limits WHERE key = 'pair-claim-failed:all'").run();
  });
});

describe("wrong pairing codes (CL-6)", () => {
  it("stop one account after 10, wherever it guesses from, and others can still pair", async () => {
    const eve = await signUp("Eve");
    for (let i = 0; i < 10; i++) {
      eve.api.ip = `198.51.${100 + i}.7`;
      expect((await eve.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status).toBe(404);
    }
    eve.api.ip = "198.51.120.7";
    expect((await eve.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status).toBe(429);
    // Nobody else is held back by Eve's guessing.
    const ada = await signUp();
    expect((await pair(ada, "box")).id).toMatch(/^mch_/);
  });

  it("stop one network (IPv6 /48) across accounts and addresses in it", async () => {
    let last = 0;
    for (let a = 0; a < 4; a++) {
      const who = await signUp(`Net${a}`);
      for (let i = 0; i < 9; i++) {
        // A different /64 each time, all in 2001:db8:77::/48.
        who.api.ip = `2001:db8:77:${a * 16 + i}::1`;
        last = (await who.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status;
      }
    }
    // 36 tries, 30 allowed per /48 in 10 minutes.
    expect(last).toBe(429);
    const other = await signUp("Elsewhere");
    other.api.ip = "2001:db8:78::1";
    expect((await other.api.post("/v1/pair/claim", { code: "AAAA-AAAA" })).status).toBe(404);
  });
});

describe("machines", () => {
  it("lists, renames and unlinks, only for members", async () => {
    const ada = await signUp();
    const bob = await signUp("Bob");
    const m = await pair(ada, "box");
    const list = await ada.api.get("/v1/machines");
    expect(list.body).toEqual([
      expect.objectContaining({
        id: m.id,
        name: "box",
        os: "linux",
        arch: "x86_64",
        version: "0.1.0",
        online: false,
        last_seen: null,
        public_key: m.publicKey,
      }),
    ]);
    expect((await bob.api.get("/v1/machines")).body).toEqual([]);
    expect((await bob.api.patch(`/v1/machines/${m.id}`, { name: "mine" })).status).toBe(404);

    const renamed = await ada.api.patch(`/v1/machines/${m.id}`, { name: "Big box" });
    expect(renamed.body.name).toBe("Big box");

    expect((await bob.api.del(`/v1/machines/${m.id}`)).status).toBe(404);
    expect((await ada.api.del(`/v1/machines/${m.id}`)).status).toBe(200);
    expect((await ada.api.get("/v1/machines")).body).toEqual([]);
    expect((await ada.api.post(`/v1/machines/${m.id}/token`)).status).toBe(404);
  });

  it("mints link tokens the engine accepts, naming the user, device and its key", async () => {
    const ada = await signUp("Ada");
    const m = await pair(ada);
    const res = await ada.api.post(`/v1/machines/${m.id}/token`);
    expect(res.status).toBe(200);
    expect(res.body.expires_in).toBe(600);
    const v = await verifyLinkToken(res.body.token, {
      publicKey: await cloudKey(),
      iss: "https://cloud.raptr.dev",
      aud: m.id,
      now: nowSec(),
    });
    if (!v.ok) throw new Error(v.error);
    const device = await env.DB.prepare("SELECT public_key, key_id FROM devices WHERE id = ?")
      .bind(ada.deviceId)
      .first();
    expect(v.claims).toMatchObject({
      sub: ada.userId,
      org: m.orgId,
      dev: ada.deviceId,
      dk: { kid: device?.key_id, pub: device?.public_key },
      perms: { machine: ["*"], protected: true },
      role: "owner",
      name: "Ada",
      dn: "Ada's browser",
    });
    expect(v.claims.exp - v.claims.iat).toBe(600);
    expect(res.body.expires_at).toBe(v.claims.exp);
    const [header] = res.body.token.split(".");
    expect(JSON.parse(atob(header.replace(/-/g, "+").replace(/_/g, "/")))).toEqual({
      alg: "EdDSA",
      typ: "raptr-link",
    });
  });

  it("won't mint a token for a device without an E2E key", async () => {
    const ada = await signUp();
    const m = await pair(ada);
    await env.DB.prepare("UPDATE devices SET public_key = NULL, key_id = NULL WHERE id = ?")
      .bind(ada.deviceId)
      .run();
    const res = await ada.api.post(`/v1/machines/${m.id}/token`);
    expect(res.status).toBe(409);
    expect(res.body.error).toBe("device_key_missing");
  });

  it("issues 60-second tickets bound to the machine", async () => {
    const ada = await signUp();
    const m = await pair(ada);
    const res = await ada.api.post(`/v1/machines/${m.id}/ticket`);
    expect(res.body.expires_in).toBe(60);
    const v = await verifyTicket(res.body.ticket, {
      publicKey: await cloudKey(),
      iss: "https://cloud.raptr.dev",
      aud: m.id,
      now: nowSec(),
    });
    expect(v.ok && v.claims.dev).toBe(ada.deviceId);
    // A ticket is never a link token.
    const asToken = await verifyLinkToken(res.body.ticket, {
      publicKey: await cloudKey(),
      iss: "https://cloud.raptr.dev",
      aud: m.id,
      now: nowSec(),
    });
    expect(asToken).toEqual({ ok: false, error: "bad_typ" });
  });
});
