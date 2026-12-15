// Builds test/vectors/e2e.json from the reference implementation (src/link). Run by
// `pnpm --filter @raptr/cloud vectors` (Node) and checked by test/vectors.test.ts (workerd),
// so the file and the code can't drift. Every input is fixed, so the output is too.
import {
  b64url,
  clientSecrets,
  deriveKeyBytes,
  E2E_INFO,
  E2EChannel,
  engineAuthMessage,
  engineHelloMessage,
  engineSecrets,
  importP256Private,
  importSeed,
  okpThumbprint,
  p256Thumbprint,
  pairPollMessage,
  pemFromPkcs8,
  pkcs8FromSeed,
  publicKeyOf,
  signText,
  utf8,
} from "@raptr/protocol/link";
import { LINK_TYP, type LinkClaims, signJws } from "../../src/link/token.ts";

const seed = (start: number) => Uint8Array.from({ length: 32 }, (_, i) => (start + i) & 0xff);

const DEVICE = {
  d: "vhn88KIsXnV0ekqNLRPYXB_fpHoOBBR6NP2b3Us1gXo",
  x: "zA-awu3eGRy46PcOAXqPNVIrWGpkz3qx1gQJZb8lHQ4",
  y: "nUFjVJbjzHzYWkhX_lHQ0Upff4fXZLN0-A3d7NoYx_Q",
};
const CLIENT_EPHEMERAL = {
  d: "R4k1RPDAv4Ke9E26I3ITh5_7P7qdXWdJNIDld69aDZQ",
  x: "M5pcUKbrLLDFhEv3zJDSsr6i27DYyd21_dpnjVsEfbo",
  y: "FekZcbEJeNUSacugX_ne1r0C0kY3wKErWzeaNv2RF6s",
};
const ENGINE_EPHEMERAL = {
  d: "_bvzK3fd6_m6kqSP9oJWqE_VCwT3l-g6oFGFQrhdYdg",
  x: "TqE7-bXGYpszv5VmpMOytf_x6dwxdwWM9KSRZiWPaWo",
  y: "zB_MPKcdxRKVa6p_Ri0fA0OACNuBDMBZtkEpCJ5cQPY",
};

/** The raw uncompressed point (0x04 || x || y), base64url. */
function rawPoint(k: { x: string; y: string }): string {
  const dec = (s: string) =>
    Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
  const out = new Uint8Array(65);
  out[0] = 4;
  out.set(dec(k.x), 1);
  out.set(dec(k.y), 33);
  return b64url(out);
}

const MACHINE_ID = "mch_vectorsvectorsvectors";
const SESSION = "c2Vzc2lvbi12ZWN0b3JzMQ";
const CLOUD_URL = "https://cloud.raptr.dev";
const IAT = 1_797_120_000;

/** A P-256 JWK's x and y, from its d (WebCrypto derives them on import of a PKCS#8). */
async function completeJwk(d: string): Promise<{ d: string; x: string; y: string }> {
  const raw = Uint8Array.from(atob(d.replace(/-/g, "+").replace(/_/g, "/")), (c) =>
    c.charCodeAt(0),
  );
  // PKCS#8 for P-256 without the public key: SEQUENCE { 0, algId, OCTET STRING { ECPrivateKey } }.
  const der = new Uint8Array([
    0x30,
    0x41,
    0x02,
    0x01,
    0x00,
    0x30,
    0x13,
    0x06,
    0x07,
    0x2a,
    0x86,
    0x48,
    0xce,
    0x3d,
    0x02,
    0x01,
    0x06,
    0x08,
    0x2a,
    0x86,
    0x48,
    0xce,
    0x3d,
    0x03,
    0x01,
    0x07,
    0x04,
    0x27,
    0x30,
    0x25,
    0x02,
    0x01,
    0x01,
    0x04,
    0x20,
    ...raw,
  ]);
  const key = await crypto.subtle.importKey(
    "pkcs8",
    der,
    { name: "ECDH", namedCurve: "P-256" },
    true,
    ["deriveBits"],
  );
  const jwk = (await crypto.subtle.exportKey("jwk", key)) as JsonWebKey;
  return { d, x: jwk.x as string, y: jwk.y as string };
}

/** The 33-byte compressed form of a raw point. */
function compressed(raw: string): string {
  const bytes = Uint8Array.from(atob(raw.replace(/-/g, "+").replace(/_/g, "/")), (c) =>
    c.charCodeAt(0),
  );
  const out = new Uint8Array(33);
  out[0] = ((bytes[64] as number) & 1) === 1 ? 3 : 2;
  out.set(bytes.subarray(1, 33), 1);
  return b64url(out);
}

/** The point with y changed by one: no longer on the curve. */
function offCurve(raw: string): string {
  const bytes = Uint8Array.from(atob(raw.replace(/-/g, "+").replace(/_/g, "/")), (c) =>
    c.charCodeAt(0),
  );
  bytes[64] = (bytes[64] as number) ^ 1;
  return b64url(bytes);
}

export async function generateVectors() {
  const otherSeed = seed(0x81);
  const otherKey = await importSeed(otherSeed);
  // --- E2E ---------------------------------------------------------------------------------
  const machineSeed = seed(0x41);
  const machineKey = await importSeed(machineSeed);
  const machinePublic = await publicKeyOf(machineKey);
  const devicePub = rawPoint(DEVICE);
  const clientEpk = rawPoint(CLIENT_EPHEMERAL);
  const engineEpk = rawPoint(ENGINE_EPHEMERAL);

  const engineSide = await engineSecrets(
    await importP256Private(ENGINE_EPHEMERAL),
    clientEpk,
    devicePub,
  );
  const clientSide = await clientSecrets(
    await importP256Private(CLIENT_EPHEMERAL),
    await importP256Private(DEVICE),
    engineEpk,
  );
  if (
    b64url(engineSide.z1) !== b64url(clientSide.z1) ||
    b64url(engineSide.z2) !== b64url(clientSide.z2)
  ) {
    throw new Error("the two sides disagree");
  }
  const key = await deriveKeyBytes(engineSide.z1, engineSide.z2, SESSION, MACHINE_ID);
  const helloSigned = engineHelloMessage(MACHINE_ID, SESSION, clientEpk, engineEpk);

  const client = await E2EChannel.create(key, "client");
  const engine = await E2EChannel.create(key, "engine");
  const script: { dir: "client_to_engine" | "engine_to_client"; plaintext: string }[] = [
    { dir: "client_to_engine", plaintext: '{"jsonrpc":"2.0","id":1,"method":"hello","params":{}}' },
    { dir: "engine_to_client", plaintext: '{"jsonrpc":"2.0","id":1,"result":{"version":"0.1.0"}}' },
    {
      dir: "client_to_engine",
      plaintext: '{"jsonrpc":"2.0","id":2,"method":"list_servers","params":{}}',
    },
    { dir: "client_to_engine", plaintext: '{"t":"renew","token":"eyJ.example.token"}' },
    {
      dir: "engine_to_client",
      plaintext:
        '{"jsonrpc":"2.0","method":"event","params":{"kind":"console","line":"Done (1.2s)! ✓"}}',
    },
  ];
  const counters = { client_to_engine: 0, engine_to_client: 0 };
  const messages = [];
  for (const m of script) {
    const body =
      m.dir === "client_to_engine"
        ? await client.seal(m.plaintext)
        : await engine.seal(m.plaintext);
    messages.push({ dir: m.dir, counter: counters[m.dir]++, plaintext: m.plaintext, body });
  }
  const c2e = messages.filter((m) => m.dir === "client_to_engine");
  const e2c = messages.filter((m) => m.dir === "engine_to_client");
  const tampered = (body: string) => {
    const last = body.at(-1) === "A" ? "B" : "A";
    return body.slice(0, -1) + last;
  };
  // The first message sealed with a key from another device's static key: only the
  // token's device can finish the handshake, so the engine's channel can't open it.
  const otherDevice = await importP256Private(
    await completeJwk("jlXzCQ5mIUkILlLR4UN_tBnAQ0SEcXQUuiWsfHuRm2U"),
  );
  const wrongZ2 = (
    await clientSecrets(await importP256Private(CLIENT_EPHEMERAL), otherDevice, engineEpk)
  ).z2;
  const wrongKey = await deriveKeyBytes(engineSide.z1, wrongZ2, SESSION, MACHINE_ID);
  const wrongSealed = await (await E2EChannel.create(wrongKey, "client")).seal(
    script[0]?.plaintext ?? "",
  );
  // Base64url that decodes elsewhere but isn't canonical here.
  const first = c2e[0]?.body ?? "";
  const withTrailingBits = c2e.map((m) => m.body).find((b) => b.length % 4 !== 0);
  if (!withTrailingBits) throw new Error("no message with trailing bits to break");
  const nonCanonical =
    withTrailingBits.slice(0, -1) +
    "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".charAt(
      ("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".indexOf(
        withTrailingBits.at(-1) ?? "A",
      ) |
        1) &
        63,
    );

  // --- Tokens ------------------------------------------------------------------------------
  const cloudSeed = seed(0x01);
  const cloudKey = await importSeed(cloudSeed);
  const cloudPublic = await publicKeyOf(cloudKey);
  const claims: LinkClaims = {
    iss: CLOUD_URL,
    aud: MACHINE_ID,
    sub: "usr_vectorsvectorsvectors",
    org: "org_vectorsvectorsvectors",
    dev: "dev_vectorsvectorsvectors",
    dk: { kid: await p256Thumbprint(devicePub), pub: devicePub },
    perms: ["*"],
    iat: IAT,
    exp: IAT + 600,
    jti: "tok_vectorsvectorsvectors",
    name: "Ada",
    dn: "Ada's Mac",
  };
  const good = await signJws(cloudKey, LINK_TYP, claims);
  const [goodHeader, goodPayload] = good.split(".") as [string, string, string];
  const rawJws = async (header: object, payload: object, key = cloudKey) => {
    const h = b64url(utf8(JSON.stringify(header)));
    const p = b64url(utf8(JSON.stringify(payload)));
    return `${h}.${p}.${await signText(key, `${h}.${p}`)}`;
  };
  // Step 3's form of perms (a guest with grants) and the role claim: valid, with these claims.
  const objectClaims = {
    ...claims,
    perms: {
      machine: ["status"],
      servers: { "smp-1": ["console.read", "power"] },
      groups: { prod: ["status", "console.read"] },
      protected: false,
    },
    role: "guest",
  };
  const objectPerms = {
    token: await signJws(cloudKey, LINK_TYP, objectClaims),
    now: IAT + 1,
    claims: objectClaims,
  };
  const tamperedPayload = b64url(utf8(JSON.stringify({ ...claims, perms: ["*", "extra"] })));
  const ok = { ok: true };
  const fail = (error: string) => ({ ok: false, error });
  const cases = [
    { name: "valid", token: good, now: IAT + 1, expect: ok },
    { name: "valid at the end of its leeway", token: good, now: IAT + 600 + 59, expect: ok },
    { name: "valid with Cloud's clock a little ahead", token: good, now: IAT - 60, expect: ok },
    { name: "expired", token: good, now: IAT + 600 + 60, expect: fail("expired") },
    { name: "not yet valid", token: good, now: IAT - 61, expect: fail("not_yet_valid") },
    {
      name: "wrong audience",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, aud: "mch_someoneelse" }),
      now: IAT + 1,
      expect: fail("bad_aud"),
    },
    {
      name: "wrong issuer",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, iss: "https://evil.example" }),
      now: IAT + 1,
      expect: fail("bad_iss"),
    },
    {
      name: "wrong key",
      token: await signJws(otherKey, LINK_TYP, claims),
      now: IAT + 1,
      expect: fail("bad_signature"),
    },
    {
      name: "tampered payload",
      token: `${goodHeader}.${tamperedPayload}.${good.split(".")[2]}`,
      now: IAT + 1,
      expect: fail("bad_signature"),
    },
    {
      name: "unknown alg (ES256)",
      token: await rawJws({ alg: "ES256", typ: LINK_TYP }, claims),
      now: IAT + 1,
      expect: fail("bad_alg"),
    },
    {
      name: "alg none",
      token: `${b64url(utf8(JSON.stringify({ alg: "none", typ: LINK_TYP })))}.${goodPayload}.`,
      now: IAT + 1,
      expect: fail("bad_alg"),
    },
    {
      name: "wrong typ (a ticket)",
      token: await rawJws({ alg: "EdDSA", typ: "raptr-ticket" }, claims),
      now: IAT + 1,
      expect: fail("bad_typ"),
    },
    {
      name: "crit header",
      token: await rawJws({ alg: "EdDSA", typ: LINK_TYP, crit: ["x"], x: 1 }, claims),
      now: IAT + 1,
      expect: fail("malformed"),
    },
    {
      name: "lifetime over 10 minutes",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, exp: IAT + 601 }),
      now: IAT + 1,
      expect: fail("lifetime_too_long"),
    },
    {
      name: "missing dk",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, dk: undefined }),
      now: IAT + 1,
      expect: fail("bad_claims"),
    },
    {
      name: "perms object with a part of the wrong type",
      token: await signJws(cloudKey, LINK_TYP, {
        ...claims,
        perms: { machine: ["status"], servers: { "smp-1": "power" } },
      }),
      now: IAT + 1,
      expect: fail("bad_claims"),
    },
    {
      name: "role not a string",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, role: 1 }),
      now: IAT + 1,
      expect: fail("bad_claims"),
    },
    { name: "not a JWS", token: "not.a.token", now: IAT + 1, expect: fail("malformed") },
    {
      name: "iat a float",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, iat: IAT + 0.5 }),
      now: IAT + 1,
      expect: fail("bad_claims"),
    },
    {
      name: "iat a string",
      token: await signJws(cloudKey, LINK_TYP, { ...claims, iat: String(IAT) }),
      now: IAT + 1,
      expect: fail("bad_claims"),
    },
    {
      name: "a claim twice (duplicate JSON keys)",
      token: await (async () => {
        const h = b64url(utf8(JSON.stringify({ alg: "EdDSA", typ: LINK_TYP })));
        const body = JSON.stringify(claims).replace('"aud":', '"aud":"mch_someoneelse","aud":');
        const p = b64url(utf8(body));
        return `${h}.${p}.${await signText(cloudKey, `${h}.${p}`)}`;
      })(),
      now: IAT + 1,
      expect: fail("malformed"),
    },
    {
      name: "padded base64url",
      token: `${good.split(".")[0]}=.${good.split(".")[1]}.${good.split(".")[2]}`,
      now: IAT + 1,
      expect: fail("malformed"),
    },
  ];

  // --- Engine signatures -------------------------------------------------------------------
  const nonce = b64url(seed(0xc1));
  const authTs = IAT;
  const authMessage = engineAuthMessage(MACHINE_ID, authTs, nonce);
  const pairId = "pair_vectorsvectorsvectors";
  const pollMessage = pairPollMessage(pairId, authTs);

  return {
    about:
      "Shared test vectors for Raptr Link (docs/link-protocol.md). Generated by web/apps/cloud/test/vectors/generate.ts; regenerate with `pnpm --filter @raptr/cloud vectors`. Binary values are base64url without padding; text is UTF-8. Ed25519 seeds are the 32-byte private keys; P-256 private keys are JWK parts (d, x, y).",
    e2e: {
      machine_id: MACHINE_ID,
      session: SESSION,
      machine_key: { seed: b64url(machineSeed), public: machinePublic },
      device: { ...DEVICE, pub: devicePub, kid: claims.dk.kid },
      client_ephemeral: { ...CLIENT_EPHEMERAL, pub: clientEpk },
      engine_ephemeral: { ...ENGINE_EPHEMERAL, pub: engineEpk },
      client_hello: { e2e: 1, epk: clientEpk },
      engine_hello: { e2e: 1, epk: engineEpk, sig: await signText(machineKey, helloSigned) },
      engine_hello_signed: helloSigned,
      z1: b64url(engineSide.z1),
      z2: b64url(engineSide.z2),
      hkdf: { salt: SESSION, info: E2E_INFO + MACHINE_ID },
      key: b64url(key),
      messages,
      rejects: [
        {
          why: "replay",
          receiver: "engine",
          expect_counter: 1,
          body: c2e[0]?.body,
          error: "bad_counter",
        },
        {
          why: "out of order",
          receiver: "engine",
          expect_counter: 1,
          body: c2e[2]?.body,
          error: "bad_counter",
        },
        {
          why: "tampered",
          receiver: "engine",
          expect_counter: 0,
          body: tampered(c2e[0]?.body ?? ""),
          error: "bad_tag",
        },
        {
          why: "wrong direction",
          receiver: "engine",
          expect_counter: 0,
          body: e2c[0]?.body,
          error: "bad_direction",
        },
        {
          why: "too short",
          receiver: "client",
          expect_counter: 0,
          body: b64url(new Uint8Array(20)),
          error: "malformed",
        },
        {
          why: "sealed with a key from another device",
          receiver: "engine",
          expect_counter: 0,
          body: wrongSealed,
          error: "bad_tag",
        },
        {
          why: "padded base64url",
          receiver: "engine",
          expect_counter: 0,
          body: `${first}${"=".repeat((4 - (first.length % 4)) % 4 || 2)}`,
          error: "malformed",
        },
        {
          why: "the standard base64 alphabet",
          receiver: "engine",
          expect_counter: 0,
          body: first.replace(/-/g, "+").replace(/_/g, "/").replace(/^./, "+"),
          error: "malformed",
        },
        {
          why: "non-canonical trailing bits",
          receiver: "engine",
          expect_counter: c2e.findIndex((m) => m.body === withTrailingBits),
          body: nonCanonical,
          error: "malformed",
        },
      ],
      // The client refuses these engine hellos (bad_engine_signature): a broken
      // signature, and a hello signed by another machine's key.
      hello_rejects: [
        {
          why: "a broken signature",
          hello: { e2e: 1, epk: engineEpk, sig: tampered(await signText(machineKey, helloSigned)) },
          error: "bad_engine_signature",
        },
        {
          why: "signed by another machine's key",
          hello: { e2e: 1, epk: engineEpk, sig: await signText(otherKey, helloSigned) },
          error: "bad_engine_signature",
        },
      ],
      // Public keys both sides refuse, as a client epk (engine) or engine epk (client):
      // only the 65-byte uncompressed point is allowed, and it must be on the curve.
      bad_keys: [
        { why: "compressed point", epk: compressed(clientEpk) },
        { why: "not on the curve", epk: offCurve(clientEpk) },
        { why: "padded", epk: `${clientEpk}==` },
        { why: "too short", epk: b64url(new Uint8Array(64)) },
      ],
    },
    tokens: {
      cloud_url: CLOUD_URL,
      machine_id: MACHINE_ID,
      cloud_key: {
        seed: b64url(cloudSeed),
        public: cloudPublic,
        kid: await okpThumbprint(cloudPublic),
        pkcs8_pem: pemFromPkcs8(pkcs8FromSeed(cloudSeed)),
      },
      other_key: { seed: b64url(otherSeed), public: await publicKeyOf(otherKey) },
      claims,
      cases,
      object_perms: objectPerms,
    },
    engine_auth: {
      machine_id: MACHINE_ID,
      ts: authTs,
      nonce,
      message: authMessage,
      sig: await signText(machineKey, authMessage),
    },
    pair_poll: {
      pair_id: pairId,
      ts: authTs,
      message: pollMessage,
      sig: await signText(machineKey, pollMessage),
    },
  };
}
