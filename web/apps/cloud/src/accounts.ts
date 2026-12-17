// What every way of signing in shares: making an account (an account is its email), the
// browser's device, starting the session (or asking for the second step first), and
// pending flows in `challenges`.

import type { Context } from "hono";
import { createDevice, startSession } from "./auth.ts";
import { emailConfigured } from "./email.ts";
import type { AppEnv, Env } from "./env.ts";
import { secondFactors, securityNotice } from "./factors.ts";
import { PROVIDER_INFO, type Provider, providerEnabled } from "./oauth.ts";
import { fitName } from "./profile.ts";
import { checkDeviceKey } from "./routes/devices.ts";
import { ApiError, appOrigins, audit, newId, now, str } from "./util.ts";

/** The browser signing in: its name and E2E key, and the device it had before, if any. */
export interface DeviceIn {
  name: string;
  publicKey?: string;
  /** A `device_id` from an earlier sign-in, kept if it's still this user's. */
  id?: string;
}

/** The optional `device` object sent with sign-up and sign-in from a browser. */
export function deviceFields(body: Record<string, unknown>): DeviceIn {
  const d = body.device;
  const id = str(body, "device_id", { max: 64, optional: true });
  if (d === undefined || d === null) return { name: "Web browser", id };
  if (typeof d !== "object" || Array.isArray(d))
    throw new ApiError(400, "bad_request", '"device" must be an object.');
  const o = d as Record<string, unknown>;
  return {
    name: fitName(str(o, "name", { max: 400, optional: true }), "Web browser", 100, {
      links: true,
    }),
    publicKey: str(o, "public_key", { max: 200, optional: true }),
    id,
  };
}

/** The browser's device: the one it had (same user, a browser, not revoked), or a new one. */
export async function webDevice(c: Context<AppEnv>, userId: string, d: DeviceIn): Promise<string> {
  if (d.id) {
    const row = await c.env.DB.prepare(
      "SELECT id FROM devices WHERE id = ? AND user_id = ? AND kind = 'web' AND revoked_at IS NULL",
    )
      .bind(d.id, userId)
      .first<{ id: string }>();
    if (row) return row.id;
  }
  const key = d.publicKey ? await checkDeviceKey(d.publicKey) : undefined;
  return createDevice(c, userId, {
    name: d.name,
    kind: "web",
    publicKey: key?.publicKey,
    keyId: key?.keyId,
  });
}

/** The statements that make an account: the user (with its verified email), their
 *  personal org, and its owner. */
export function newAccount(
  c: Context<AppEnv>,
  a: { userId: string; orgId: string; name: string; email: string },
): D1PreparedStatement[] {
  const t = now();
  const db = c.env.DB;
  return [
    db
      .prepare("INSERT INTO users (id, name, email, created_at) VALUES (?, ?, ?, ?)")
      .bind(a.userId, a.name, a.email, t),
    db
      .prepare("INSERT INTO orgs (id, name, personal, created_at) VALUES (?, ?, 1, ?)")
      .bind(a.orgId, a.name, t),
    db
      .prepare(
        "INSERT INTO org_members (org_id, user_id, role, created_at) VALUES (?, ?, 'owner', ?)",
      )
      .bind(a.orgId, a.userId, t),
  ];
}

/** The account with this email, if any. */
export async function userByEmail(c: Context<AppEnv>, email: string): Promise<string | null> {
  const row = await c.env.DB.prepare("SELECT id FROM users WHERE email = ?")
    .bind(email)
    .first<{ id: string }>();
  return row?.id ?? null;
}

export { normalizeEmail } from "./util.ts";

/** The app origin a link or redirect goes back to: the one asked for if it's allowed, else
 *  the first. */
export function appOrigin(c: Context<AppEnv>, body: Record<string, unknown>): string {
  const origins = appOrigins(c.env);
  const asked = str(body, "origin", { max: 200, optional: true });
  if (asked === undefined) return origins[0] as string;
  if (!origins.includes(asked)) throw new ApiError(400, "bad_request", '"origin" isn\'t allowed.');
  return asked;
}

/** Which ways in this Cloud offers. */
export function signInMethods(env: Env) {
  return {
    passkey: true,
    github: providerEnabled(env, "github"),
    google: providerEnabled(env, "google"),
    discord: providerEnabled(env, "discord"),
    email: emailConfigured(env),
  };
}

// Pending flows (OAuth states, email links, second steps) ---------------------------------

export interface Flow {
  challenge: string;
  user_id: string | null;
  data: string | null;
  expires_at: number;
}

export async function saveFlow(
  c: Context<AppEnv>,
  f: {
    id: string;
    purpose: string;
    challenge?: string;
    userId?: string | null;
    data: unknown;
    ttl: number;
  },
): Promise<void> {
  await c.env.DB.prepare(
    "INSERT INTO challenges (id, challenge, purpose, user_id, data, expires_at) VALUES (?, ?, ?, ?, ?, ?)",
  )
    .bind(
      f.id,
      f.challenge ?? "",
      f.purpose,
      f.userId ?? null,
      JSON.stringify(f.data),
      now() + f.ttl,
    )
    .run();
}

/** Takes a flow out (single use); null if there's none or it has expired. */
export async function takeFlow(
  c: Context<AppEnv>,
  id: string,
  purpose: string,
  userId?: string,
): Promise<Flow | null> {
  const row = await c.env.DB.prepare(
    `DELETE FROM challenges WHERE id = ? AND purpose = ?${userId ? " AND user_id = ?" : ""}
     RETURNING challenge, user_id, data, expires_at`,
  )
    .bind(...(userId ? [id, purpose, userId] : [id, purpose]))
    .first<Flow>();
  return row && row.expires_at > now() ? row : null;
}

// Signing in --------------------------------------------------------------------------------

/** A second step (authenticator code) lasts 5 minutes and allows 5 wrong codes. */
export const MFA_TTL = 300;
export const MFA_TRIES = 5;

export type SignInResult = { mfa: string } | { user_id: string; device_id: string };

/** A provider account that joins an existing account by its email: connected only once the
 *  sign-in is complete (after the second step, with 2FA on). */
export interface PendingIdentity {
  provider: Provider;
  subject: string;
  email: string | null;
  /** The provider's picture (an allowlisted URL), offered as "use my … picture". */
  avatar?: string | null;
}

/** What a security notice says about connecting a provider account. */
function connectedWhat(identity: PendingIdentity): string {
  return `A ${PROVIDER_INFO[identity.provider].label} account${identity.email ? ` (${identity.email})` : ""} was connected`;
}

/** Connects a provider account and tells the account's email (unless `notify` is false: the
 *  caller tells it). False if it's taken now. */
export async function connectIdentity(
  c: Context<AppEnv>,
  userId: string,
  identity: PendingIdentity,
  used: boolean,
  notify = true,
): Promise<boolean> {
  try {
    await c.env.DB.prepare(
      "INSERT INTO identities (provider, subject, user_id, email, avatar_url, created_at, last_used_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
    )
      .bind(
        identity.provider,
        identity.subject,
        userId,
        identity.email,
        identity.avatar ?? null,
        now(),
        used ? now() : null,
      )
      .run();
  } catch {
    return false;
  }
  await audit(c, { action: "identity_linked", userId, target: identity.provider });
  if (notify) await securityNotice(c, userId, connectedWhat(identity));
  return true;
}

/**
 * Finishes a sign-in by `method`: when the account has a second factor (a passkey or an
 * authenticator app) and this isn't a new account or a passkey sign-in, saves a
 * second-step flow and returns its id; otherwise the device and the session.
 */
export async function finishSignIn(
  c: Context<AppEnv>,
  s: {
    userId: string;
    method: string;
    device: DeviceIn;
    /** A new account: its org, for the audit row. */
    orgId?: string;
    /** The second step is done (or not needed: passkeys). */
    skipMfa?: boolean;
    /** A provider account to connect once the sign-in is complete. */
    identity?: PendingIdentity;
    /** The second step took a recovery code: the account hears about it. */
    recoveryUsed?: boolean;
  },
): Promise<SignInResult> {
  if (!s.orgId && !s.skipMfa) {
    const f = await secondFactors(c, s.userId);
    if (f.passkey || f.totp) {
      const id = newId("mfa");
      await saveFlow(c, {
        id,
        purpose: "mfa",
        challenge: "0",
        userId: s.userId,
        data: { method: s.method, device: s.device, identity: s.identity },
        ttl: MFA_TTL,
      });
      return { mfa: id };
    }
  }
  // One notice for whatever this sign-in changed or used.
  const notice: string[] = [];
  // Taken a moment ago (the callback checked): sign in anyway, without connecting it.
  if (s.identity && (await connectIdentity(c, s.userId, s.identity, true, false)))
    notice.push(connectedWhat(s.identity));
  if (s.recoveryUsed) notice.push("A recovery code was used to sign in");
  if (notice.length) {
    let more: string | undefined;
    if (s.recoveryUsed) {
      const left = (await secondFactors(c, s.userId)).recoveryLeft;
      more = `${left === 0 ? "No recovery codes are" : left === 1 ? "1 recovery code is" : `${left} recovery codes are`} left. You can make new ones in Settings → Sign-in & security.`;
    }
    await securityNotice(c, s.userId, notice, {
      heading: notice.length === 1 && s.recoveryUsed ? "A recovery code was used" : undefined,
      more,
    });
  }
  const deviceId = await webDevice(c, s.userId, s.device);
  await startSession(c, s.userId, deviceId);
  await audit(c, {
    action: s.orgId ? "signed_up" : "signed_in",
    userId: s.userId,
    orgId: s.orgId,
    deviceId,
    detail: s.method,
  });
  return { user_id: s.userId, device_id: deviceId };
}
