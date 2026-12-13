// The Link crypto (tokens, E2E, engine signatures) against the shared vectors, in workerd.

import {
  b64url,
  clientFinish,
  clientSecrets,
  deriveKeyBytes,
  E2EChannel,
  E2EError,
  engineAccept,
  engineAuthMessage,
  engineSecrets,
  fromB64url,
  generateP256,
  importP256Private,
  importPublicKey,
  importSeed,
  loadSigningKey,
  pairPollMessage,
  pemFromPkcs8,
  pkcs8FromSeed,
  publicKeyOf,
  rawPublic,
  utf8,
  verifyText,
} from "@raptr/protocol/link";
import { describe, expect, it } from "vitest";
import { verifyLinkToken } from "../src/link/token.ts";
import vectors from "./vectors/e2e.json";
import { generateVectors } from "./vectors/generate.ts";

describe("base64url", () => {
  it("round-trips every length and refuses padding and stray characters", () => {
    for (let n = 0; n < 40; n++) {
      const bytes = Uint8Array.from({ length: n }, (_, i) => (i * 37 + n) & 0xff);
      expect(fromB64url(b64url(bytes))).toEqual(bytes);
    }
    expect(b64url(utf8("raptr?>"))).toBe("cmFwdHI_Pg");
    for (const bad of ["cmFwdHI_Pg==", "cmFw+HI", "cmFw/HI", "a", "cmFwdHJ"]) {
      expect(() => fromB64url(bad), bad).toThrow();
    }
  });
});

describe("shared vectors", () => {
  it("e2e.json matches the reference implementation (regenerate with `pnpm vectors`)", async () => {
    expect(await generateVectors()).toEqual(vectors);
  });

  it("derives the same key on both sides", async () => {
    const v = vectors.e2e;
    const engine = await engineSecrets(
      await importP256Private(v.engine_ephemeral),
      v.client_ephemeral.pub,
      v.device.pub,
    );
    const client = await clientSecrets(
      await importP256Private(v.client_ephemeral),
      await importP256Private(v.device),
      v.engine_ephemeral.pub,
    );
    expect(b64url(engine.z1)).toBe(v.z1);
    expect(b64url(client.z2)).toBe(v.z2);
    expect(b64url(await deriveKeyBytes(engine.z1, engine.z2, v.session, v.machine_id))).toBe(v.key);
    expect(await verifyText(v.machine_key.public, v.engine_hello_signed, v.engine_hello.sig)).toBe(
      true,
    );
  });

  it("opens every message in order, and rejects replays, reordering and tampering", async () => {
    const v = vectors.e2e;
    const key = fromB64url(v.key);
    const engine = await E2EChannel.create(key, "engine");
    const client = await E2EChannel.create(key, "client");
    for (const m of v.messages) {
      const rx = m.dir === "client_to_engine" ? engine : client;
      expect(await rx.open(m.body)).toBe(m.plaintext);
    }
    for (const r of v.rejects) {
      const rx = await E2EChannel.create(key, r.receiver as "engine" | "client");
      // Bring the receiver to the expected counter with the real messages first.
      const dir = r.receiver === "engine" ? "client_to_engine" : "engine_to_client";
      for (const m of v.messages.filter((m) => m.dir === dir).slice(0, r.expect_counter))
        await rx.open(m.body);
      await expect(rx.open(r.body as string), r.why).rejects.toMatchObject({ code: r.error });
    }
  });

  it("checks tokens exactly as the cases say", async () => {
    const t = vectors.tokens;
    const publicKey = await importPublicKey(t.cloud_key.public);
    for (const c of t.cases) {
      const r = await verifyLinkToken(c.token, {
        publicKey,
        iss: t.cloud_url,
        aud: t.machine_id,
        now: c.now,
      });
      expect(r.ok ? { ok: true } : { ok: false, error: r.error }, c.name).toEqual(c.expect);
      if (r.ok) expect(r.claims).toEqual(t.claims);
    }
    // Step 3's object form of perms, with a role.
    const o = t.object_perms;
    const r = await verifyLinkToken(o.token, {
      publicKey,
      iss: t.cloud_url,
      aud: t.machine_id,
      now: o.now,
    });
    expect(r.ok && r.claims).toEqual(o.claims);
  });

  it("loads the signing key as PKCS#8 or JWK, and refuses a mismatched JWK", async () => {
    const t = vectors.tokens;
    const fromPem = await loadSigningKey(t.cloud_key.pkcs8_pem);
    expect(fromPem.x).toBe(t.cloud_key.public);
    expect(fromPem.kid).toBe(t.cloud_key.kid);
    const jwk = await crypto.subtle.exportKey(
      "jwk",
      await importSeed(fromB64url(t.cloud_key.seed)),
    );
    expect((await loadSigningKey(JSON.stringify(jwk))).x).toBe(t.cloud_key.public);
    await expect(
      loadSigningKey(JSON.stringify({ ...jwk, x: t.other_key.public })),
    ).rejects.toThrow();
    expect(pemFromPkcs8(pkcs8FromSeed(fromB64url(t.cloud_key.seed)))).toBe(t.cloud_key.pkcs8_pem);
  });

  it("has the engine signatures", async () => {
    const a = vectors.engine_auth;
    expect(engineAuthMessage(a.machine_id, a.ts, a.nonce)).toBe(a.message);
    expect(await verifyText(vectors.e2e.machine_key.public, a.message, a.sig)).toBe(true);
    const p = vectors.pair_poll;
    expect(pairPollMessage(p.pair_id, p.ts)).toBe(p.message);
    expect(await verifyText(vectors.e2e.machine_key.public, p.message, p.sig)).toBe(true);
    expect(await verifyText(vectors.e2e.machine_key.public, `${p.message}x`, p.sig)).toBe(false);
  });
});

describe("e2e handshake", () => {
  it("only the token's device can finish it, and only against the real machine key", async () => {
    const machineKey = await importSeed(crypto.getRandomValues(new Uint8Array(32)));
    const machinePublic = await publicKeyOf(machineKey);
    const device = await generateP256();
    const eph = await generateP256();
    const hello = { e2e: 1 as const, epk: await rawPublic(eph.publicKey) };
    const { reply, channel } = await engineAccept({
      hello,
      devicePub: await rawPublic(device.publicKey),
      machineId: "mch_x",
      session: "s1",
      machineKey,
    });
    const client = await clientFinish({
      reply,
      ephemeral: eph,
      devicePrivate: device.privateKey,
      machineId: "mch_x",
      machinePublicKey: machinePublic,
      session: "s1",
    });
    expect(await channel.open(await client.seal("hi"))).toBe("hi");
    expect(await client.open(await channel.seal("back"))).toBe("back");

    // Another device's key derives a different session key.
    const intruder = await clientFinish({
      reply,
      ephemeral: eph,
      devicePrivate: (await generateP256()).privateKey,
      machineId: "mch_x",
      machinePublicKey: machinePublic,
      session: "s1",
    });
    await expect(channel.open(await intruder.seal("let me in"))).rejects.toBeInstanceOf(E2EError);

    // A hello signed by some other key is refused.
    const other = await importSeed(crypto.getRandomValues(new Uint8Array(32)));
    await expect(
      clientFinish({
        reply,
        ephemeral: eph,
        devicePrivate: device.privateKey,
        machineId: "mch_x",
        machinePublicKey: await publicKeyOf(other),
        session: "s1",
      }),
    ).rejects.toMatchObject({ code: "bad_engine_signature" });
  });
});

describe("handshakes the vectors refuse", () => {
  const v = vectors.e2e;
  const pair = async (k: { d: string; x: string; y: string }) => ({
    privateKey: await importP256Private(k),
    publicKey: await crypto.subtle.importKey(
      "jwk",
      { kty: "EC", crv: "P-256", x: k.x, y: k.y },
      { name: "ECDH", namedCurve: "P-256" },
      true,
      [],
    ),
  });

  it("refuses engine hellos with a broken signature or another machine's", async () => {
    for (const r of v.hello_rejects) {
      await expect(
        clientFinish({
          reply: r.hello as never,
          ephemeral: await pair(v.client_ephemeral),
          devicePrivate: await importP256Private(v.device),
          machineId: v.machine_id,
          machinePublicKey: v.machine_key.public,
          session: v.session,
        }),
        r.why,
      ).rejects.toMatchObject({ code: r.error });
    }
  });

  it("refuses compressed, off-curve and malformed public keys on both sides", async () => {
    const machineKey = await importSeed(fromB64url(v.machine_key.seed));
    for (const k of v.bad_keys) {
      await expect(
        engineAccept({
          hello: { e2e: 1, epk: k.epk },
          devicePub: v.device.pub,
          machineId: v.machine_id,
          session: v.session,
          machineKey,
        }),
        k.why,
      ).rejects.toThrow();
      await expect(
        engineAccept({
          hello: v.client_hello as never,
          devicePub: k.epk,
          machineId: v.machine_id,
          session: v.session,
          machineKey,
        }),
        `${k.why} (as the device key)`,
      ).rejects.toThrow();
    }
  });
});
