// Accounts with passkeys (WebAuthn): sign up, sign in, sign out, more passkeys.

import { b64url, fromB64url, utf8 } from "@raptr/protocol/link";
import type { AuthenticationResponseJSON, RegistrationResponseJSON } from "@simplewebauthn/server";
import {
  generateAuthenticationOptions,
  generateRegistrationOptions,
  verifyAuthenticationResponse,
  verifyRegistrationResponse,
} from "@simplewebauthn/server";
import { type Context, Hono } from "hono";
import { clearSessionCookie, createDevice, requireAuth, startSession } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import {
  ApiError,
  appOrigins,
  audit,
  clientIp,
  ipBucket,
  LIMITS,
  newId,
  now,
  rateLimit,
  readBody,
  reqStr,
  str,
} from "../util.ts";
import { checkDeviceKey, revokeDevice } from "./devices.ts";

/** A passkey ceremony must finish within 5 minutes. */
const CHALLENGE_TTL = 300;

type Purpose = "register" | "login" | "add";

async function saveChallenge(
  c: Context<AppEnv>,
  purpose: Purpose,
  challenge: string,
  userId: string | null,
  data: unknown = null,
): Promise<string> {
  const id = newId("wa");
  await c.env.DB.prepare(
    "INSERT INTO challenges (id, challenge, purpose, user_id, data, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
  )
    .bind(
      id,
      challenge,
      purpose,
      userId,
      data === null ? null : JSON.stringify(data),
      now() + CHALLENGE_TTL,
    )
    .run();
  return id;
}

/** Takes a pending challenge out (single use). */
async function takeChallenge(c: Context<AppEnv>, flowId: string, purpose: Purpose) {
  const row = await c.env.DB.prepare(
    "DELETE FROM challenges WHERE id = ? AND purpose = ? RETURNING challenge, user_id, data, expires_at",
  )
    .bind(flowId, purpose)
    .first<{
      challenge: string;
      user_id: string | null;
      data: string | null;
      expires_at: number;
    }>();
  if (!row || row.expires_at <= now()) {
    throw new ApiError(400, "webauthn_failed", "That sign-in took too long. Try again.");
  }
  return row;
}

function webauthnResponse<T>(body: Record<string, unknown>): T {
  const r = body.response;
  if (typeof r !== "object" || r === null)
    throw new ApiError(400, "bad_request", '"response" is required.');
  return r as T;
}

/** The optional `device` object sent with sign-up and sign-in from a browser. */
function deviceFields(body: Record<string, unknown>) {
  const d = body.device;
  if (d === undefined || d === null) return { name: "Web browser" };
  if (typeof d !== "object" || Array.isArray(d))
    throw new ApiError(400, "bad_request", '"device" must be an object.');
  const o = d as Record<string, unknown>;
  return {
    name: str(o, "name", { max: 100, optional: true }) ?? "Web browser",
    publicKey: str(o, "public_key", { max: 200, optional: true }),
  };
}

async function newWebDevice(
  c: Context<AppEnv>,
  userId: string,
  body: Record<string, unknown>,
): Promise<string> {
  const d = deviceFields(body);
  const key = d.publicKey ? await checkDeviceKey(d.publicKey) : undefined;
  return createDevice(c, userId, {
    name: d.name,
    kind: "web",
    publicKey: key?.publicKey,
    keyId: key?.keyId,
  });
}

async function insertPasskey(
  c: Context<AppEnv>,
  userId: string,
  info: NonNullable<Awaited<ReturnType<typeof verifyRegistrationResponse>>["registrationInfo"]>,
  name: string,
): Promise<D1PreparedStatement> {
  return c.env.DB.prepare(
    `INSERT INTO passkeys (id, user_id, public_key, counter, transports, device_type, backed_up, name, created_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  ).bind(
    info.credential.id,
    userId,
    b64url(info.credential.publicKey),
    info.credential.counter,
    JSON.stringify(info.credential.transports ?? []),
    info.credentialDeviceType,
    info.credentialBackedUp ? 1 : 0,
    name,
    now(),
  );
}

async function verifyRegistration(
  c: Context<AppEnv>,
  response: RegistrationResponseJSON,
  challenge: string,
) {
  try {
    const v = await verifyRegistrationResponse({
      response,
      expectedChallenge: challenge,
      expectedOrigin: appOrigins(c.env),
      expectedRPID: c.env.RP_ID,
      requireUserVerification: true,
    });
    if (v.verified) return v.registrationInfo;
  } catch {
    // fall through
  }
  throw new ApiError(400, "webauthn_failed", "That passkey didn't check out. Try again.");
}

export const authRoutes = new Hono<AppEnv>();

authRoutes.post("/register/options", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const name = reqStr(body, "name", 100).trim();
  if (!name) throw new ApiError(400, "bad_request", '"name" is required.');
  const email = str(body, "email", { max: 200, optional: true });
  const userId = newId("usr");
  const options = await generateRegistrationOptions({
    rpName: c.env.RP_NAME,
    rpID: c.env.RP_ID,
    userName: email ?? name,
    userDisplayName: name,
    userID: utf8(userId),
    attestationType: "none",
    authenticatorSelection: { residentKey: "required", userVerification: "required" },
  });
  const flowId = await saveChallenge(c, "register", options.challenge, userId, {
    name,
    email: email ?? null,
  });
  return c.json({ flow_id: flowId, options });
});

authRoutes.post("/register/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const pending = await takeChallenge(c, reqStr(body, "flow_id"), "register");
  const info = await verifyRegistration(c, webauthnResponse(body), pending.challenge);
  const { name, email } = JSON.parse(pending.data ?? "{}") as {
    name: string;
    email: string | null;
  };
  const userId = pending.user_id as string;
  const orgId = newId("org");
  const t = now();
  const db = c.env.DB;
  await db.batch([
    db
      .prepare("INSERT INTO users (id, name, email, created_at) VALUES (?, ?, ?, ?)")
      .bind(userId, name, email, t),
    db
      .prepare("INSERT INTO orgs (id, name, personal, created_at) VALUES (?, ?, 1, ?)")
      .bind(orgId, name, t),
    db
      .prepare(
        "INSERT INTO org_members (org_id, user_id, role, created_at) VALUES (?, ?, 'owner', ?)",
      )
      .bind(orgId, userId, t),
    await insertPasskey(
      c,
      userId,
      info,
      str(body, "passkey_name", { max: 100, optional: true }) ?? "Passkey",
    ),
  ]);
  const deviceId = await newWebDevice(c, userId, body);
  await startSession(c, userId, deviceId);
  await audit(c, { action: "signed_up", userId, orgId, deviceId });
  return c.json({
    user: { id: userId, name, email },
    org: { id: orgId, name },
    device_id: deviceId,
  });
});

authRoutes.post("/login/options", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const options = await generateAuthenticationOptions({
    rpID: c.env.RP_ID,
    userVerification: "required",
  });
  const flowId = await saveChallenge(c, "login", options.challenge, null);
  return c.json({ flow_id: flowId, options });
});

authRoutes.post("/login/verify", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const pending = await takeChallenge(c, reqStr(body, "flow_id"), "login");
  const response = webauthnResponse<AuthenticationResponseJSON>(body);
  const fail = () =>
    new ApiError(400, "webauthn_failed", "That passkey didn't check out. Try again.");
  if (typeof response.id !== "string") throw fail();
  const pk = await c.env.DB.prepare(
    "SELECT id, user_id, public_key, counter, transports FROM passkeys WHERE id = ?",
  )
    .bind(response.id)
    .first<{
      id: string;
      user_id: string;
      public_key: string;
      counter: number;
      transports: string | null;
    }>();
  if (!pk) throw fail();
  const handle = response.response?.userHandle;
  if (handle && handle !== b64url(utf8(pk.user_id))) throw fail();
  let newCounter: number;
  try {
    const v = await verifyAuthenticationResponse({
      response,
      expectedChallenge: pending.challenge,
      expectedOrigin: appOrigins(c.env),
      expectedRPID: c.env.RP_ID,
      credential: {
        id: pk.id,
        publicKey: fromB64url(pk.public_key),
        counter: pk.counter,
        transports: JSON.parse(pk.transports ?? "[]"),
      },
      requireUserVerification: true,
    });
    if (!v.verified) throw fail();
    newCounter = v.authenticationInfo.newCounter;
  } catch {
    throw fail();
  }
  await c.env.DB.prepare("UPDATE passkeys SET counter = ?, last_used_at = ? WHERE id = ?")
    .bind(newCounter, now(), pk.id)
    .run();

  // A browser that signed in before can keep its device (and its E2E key).
  let deviceId: string | undefined;
  const existing = str(body, "device_id", { max: 64, optional: true });
  if (existing) {
    const row = await c.env.DB.prepare(
      "SELECT id FROM devices WHERE id = ? AND user_id = ? AND kind = 'web' AND revoked_at IS NULL",
    )
      .bind(existing, pk.user_id)
      .first<{ id: string }>();
    deviceId = row?.id;
  }
  deviceId ??= await newWebDevice(c, pk.user_id, body);
  await startSession(c, pk.user_id, deviceId);
  await audit(c, { action: "signed_in", userId: pk.user_id, deviceId });
  return c.json({ user_id: pk.user_id, device_id: deviceId });
});

/** Signing out ends the session and revokes this device, closing its Cloud sessions. */
authRoutes.post("/logout", requireAuth, async (c) => {
  const p = c.get("principal");
  await revokeDevice(c, p.userId, p.deviceId);
  clearSessionCookie(c);
  await audit(c, { action: "sign_out", userId: p.userId, deviceId: p.deviceId });
  return c.json({ ok: true });
});

authRoutes.post("/passkeys/options", requireAuth, async (c) => {
  const p = c.get("principal");
  const user = await c.env.DB.prepare("SELECT name, email FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ name: string; email: string | null }>();
  const existing = await c.env.DB.prepare("SELECT id FROM passkeys WHERE user_id = ?")
    .bind(p.userId)
    .all<{ id: string }>();
  const options = await generateRegistrationOptions({
    rpName: c.env.RP_NAME,
    rpID: c.env.RP_ID,
    userName: user?.email ?? user?.name ?? p.userId,
    userDisplayName: user?.name ?? "",
    userID: utf8(p.userId),
    attestationType: "none",
    excludeCredentials: existing.results.map((r) => ({ id: r.id })),
    authenticatorSelection: { residentKey: "required", userVerification: "required" },
  });
  const flowId = await saveChallenge(c, "add", options.challenge, p.userId);
  return c.json({ flow_id: flowId, options });
});

authRoutes.post("/passkeys", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const pending = await takeChallenge(c, reqStr(body, "flow_id"), "add");
  if (pending.user_id !== p.userId)
    throw new ApiError(400, "webauthn_failed", "That passkey didn't check out. Try again.");
  const info = await verifyRegistration(c, webauthnResponse(body), pending.challenge);
  const name = str(body, "name", { max: 100, optional: true }) ?? "Passkey";
  try {
    await (await insertPasskey(c, p.userId, info, name)).run();
  } catch {
    throw new ApiError(409, "conflict", "That passkey is already on an account.");
  }
  await audit(c, {
    action: "passkey_added",
    userId: p.userId,
    deviceId: p.deviceId,
    target: info.credential.id,
  });
  return c.json({ id: info.credential.id, name });
});

authRoutes.delete("/passkeys/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const id = c.req.param("id");
  const count = await c.env.DB.prepare("SELECT COUNT(*) AS n FROM passkeys WHERE user_id = ?")
    .bind(p.userId)
    .first<{ n: number }>();
  const row = await c.env.DB.prepare("SELECT id FROM passkeys WHERE id = ? AND user_id = ?")
    .bind(id, p.userId)
    .first();
  if (!row) throw new ApiError(404, "not_found", "No such passkey.");
  if ((count?.n ?? 0) <= 1)
    throw new ApiError(409, "last_passkey", "You can't remove your only passkey.");
  await c.env.DB.prepare("DELETE FROM passkeys WHERE id = ?").bind(id).run();
  await audit(c, { action: "passkey_removed", userId: p.userId, deviceId: p.deviceId, target: id });
  return c.json({ ok: true });
});
