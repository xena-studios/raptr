// Signing in with GitHub, Google or Discord, connecting one to an account, and
// disconnecting it. The callback is a top-level navigation back from the provider, so it
// answers with redirects to the app's /signin page: `?done=1`, `?mfa=<flow>`,
// `?linked=<provider>` or `?error=<code>` (never the provider's own words).
//
// A provider sign-in needs a verified email from the provider (else `error=email_unverified`):
// an account with that email gets the identity connected and signs in; otherwise it's a
// new account with that email. Joining an account by email waits for the sign-in to
// finish (its second step, with 2FA on) before the identity is connected. Connecting from
// Settings (`link`) works for any email; with 2FA on it, and disconnecting, need a fresh
// check first.
//
// Login CSRF: `start` sets a random nonce in a short-lived `__Host-` cookie and keeps only
// its hash with the state, and the callback needs both. So a link someone else started
// can't sign your browser in to their account.

import { b64url, sha256 } from "@raptr/protocol/link";
import { type Context, Hono } from "hono";
import { deleteCookie, getCookie, setCookie } from "hono/cookie";
import {
  appOrigin,
  connectIdentity,
  deviceFields,
  finishSignIn,
  newAccount,
  type PendingIdentity,
  saveFlow,
  takeFlow,
  userByEmail,
} from "../accounts.ts";
import { requireAuth, resolvePrincipal } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import { proveIfTwoFactor, securityNotice } from "../factors.ts";
import {
  authorizeUrl,
  fetchProfile,
  isProvider,
  PROVIDER_INFO,
  type Profile,
  type Provider,
  providerEnabled,
} from "../oauth.ts";
import { fetchProviderAvatar, newAccountName, saveAvatar } from "../profile.ts";
import { sameText } from "../totp.ts";
import {
  ApiError,
  appOrigins,
  audit,
  clientIp,
  hashSecret,
  ipBucket,
  LIMITS,
  newId,
  newSecret,
  now,
  rateLimit,
  readBody,
} from "../util.ts";
import { checkDeviceKey } from "./devices.ts";

export const OAUTH_COOKIE = "__Host-raptr_oauth";
/** Signing in at the provider must finish within 10 minutes. */
const STATE_TTL = 600;

interface OAuthState {
  provider: Provider;
  verifier: string;
  intent: "login" | "link";
  origin: string;
  device: ReturnType<typeof deviceFields>;
}

function enabledProvider(c: Context<AppEnv>): Provider {
  const p = c.req.param("provider") ?? "";
  if (!isProvider(p) || !providerEnabled(c.env, p))
    throw new ApiError(404, "not_enabled", "That way of signing in isn't set up on this Cloud.");
  return p;
}

export const oauthRoutes = new Hono<AppEnv>();

oauthRoutes.post("/oauth/:provider/start", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  const provider = enabledProvider(c);
  const body = await readBody(c);
  const intent = body.intent ?? "login";
  if (intent !== "login" && intent !== "link")
    throw new ApiError(400, "bad_request", '"intent" must be "login" or "link".');
  let userId: string | null = null;
  if (intent === "link") {
    const p = await resolvePrincipal(c);
    if (!p) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
    if (p.service) throw new ApiError(403, "forbidden", "An API token can't do that.");
    await proveIfTwoFactor(c, p.userId, body);
    userId = p.userId;
  }
  const device = deviceFields(body);
  if (device.publicKey) await checkDeviceKey(device.publicKey);
  const state = newSecret();
  const verifier = newSecret();
  const nonce = newSecret();
  const data: OAuthState = { provider, verifier, intent, origin: appOrigin(c, body), device };
  await saveFlow(c, {
    id: await hashSecret(state),
    purpose: "oauth",
    challenge: await hashSecret(nonce),
    userId,
    data,
    ttl: STATE_TTL,
  });
  setCookie(c, OAUTH_COOKIE, nonce, {
    httpOnly: true,
    secure: true,
    sameSite: "Lax",
    path: "/",
    maxAge: STATE_TTL,
  });
  return c.json({ url: authorizeUrl(c.env, provider, state, b64url(await sha256(verifier))) });
});

oauthRoutes.get("/oauth/:provider/callback", async (c) => {
  const provider = c.req.param("provider");
  const back = (origin: string, query: Record<string, string>) =>
    c.redirect(`${origin}/signin?${new URLSearchParams(query)}`, 302);
  const fallback = appOrigins(c.env)[0] as string;
  try {
    await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  } catch {
    return back(fallback, { error: "rate_limited" });
  }
  const nonce = getCookie(c, OAUTH_COOKIE);
  deleteCookie(c, OAUTH_COOKIE, { path: "/", secure: true });
  const state = c.req.query("state");
  const flow =
    state && state.length <= 100 ? await takeFlow(c, await hashSecret(state), "oauth") : null;
  if (!flow) return back(fallback, { error: "expired" });
  const s = JSON.parse(flow.data ?? "{}") as OAuthState;
  if (
    s.provider !== provider ||
    !nonce ||
    nonce.length > 100 ||
    !sameText(await hashSecret(nonce), flow.challenge)
  )
    return back(s.origin, { error: "wrong_browser" });
  const code = c.req.query("code");
  if (c.req.query("error") || !code) return back(s.origin, { error: "cancelled" });

  let profile: Profile;
  try {
    profile = await fetchProfile(c.env, s.provider, code.slice(0, 2000), s.verifier);
  } catch (e) {
    console.error(e);
    return back(s.origin, { error: "provider_failed" });
  }
  const db = c.env.DB;
  const known = await db
    .prepare("SELECT user_id FROM identities WHERE provider = ? AND subject = ?")
    .bind(s.provider, profile.subject)
    .first<{ user_id: string }>();
  const identity: PendingIdentity = {
    provider: s.provider,
    subject: profile.subject,
    email: profile.email,
    avatar: profile.avatar,
  };
  /** Whether the account has a (different) account at this provider connected already. */
  const hasOne = async (userId: string) =>
    Boolean(
      await db
        .prepare("SELECT 1 FROM identities WHERE user_id = ? AND provider = ?")
        .bind(userId, s.provider)
        .first(),
    );

  if (s.intent === "link") {
    const userId = flow.user_id as string;
    if (known && known.user_id !== userId) return back(s.origin, { error: "identity_in_use" });
    // Another account at the same provider is connected already.
    if (!known && !(await connectIdentity(c, userId, identity, false)))
      return back(s.origin, { error: "already_linked" });
    return back(s.origin, { linked: s.provider });
  }

  let userId: string;
  let orgId: string | undefined;
  let pending: PendingIdentity | undefined;
  if (known) {
    userId = known.user_id;
    await db
      .prepare(
        "UPDATE identities SET last_used_at = ?, email = coalesce(?, email), avatar_url = ? WHERE provider = ? AND subject = ?",
      )
      .bind(now(), profile.email, profile.avatar, s.provider, profile.subject)
      .run();
  } else {
    // An account is its email: without one the provider has verified, there's no account
    // to sign in to or make.
    if (!profile.email) return back(s.origin, { error: "email_unverified" });
    const owner = await userByEmail(c, profile.email);
    if (owner) {
      // The provider vouches for the address, so the identity joins that account, once the
      // sign-in finishes: with 2FA on, after the second step.
      if (await hasOne(owner)) return back(s.origin, { error: "already_linked" });
      pending = identity;
      userId = owner;
    } else {
      userId = newId("usr");
      orgId = newId("org");
      const name = newAccountName(profile.name, profile.email);
      try {
        await db.batch([
          ...newAccount(c, { userId, orgId, name, email: profile.email }),
          db
            .prepare(
              "INSERT INTO identities (provider, subject, user_id, email, avatar_url, created_at, last_used_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(s.provider, profile.subject, userId, profile.email, profile.avatar, now(), now()),
        ]);
      } catch {
        // The same email or identity signed up a moment ago: try again.
        return back(s.origin, { error: "expired" });
      }
      // A new account starts with a copy of the provider's picture (best effort).
      if (profile.avatar) {
        try {
          const img = await fetchProviderAvatar(profile.avatar);
          await saveAvatar(c.env, userId, img.bytes, img.type);
        } catch {
          // No picture: the app shows initials.
        }
      }
    }
  }
  const done = await finishSignIn(c, {
    userId,
    method: s.provider,
    device: s.device,
    orgId,
    identity: pending,
  });
  return back(s.origin, "mfa" in done ? { mfa: done.mfa } : { done: "1" });
});

/** Disconnects a provider. The account's email is always a way in, so any can go; with 2FA
 *  on, after a fresh check (`code`, or `passkey: { flow_id, response }`). */
oauthRoutes.delete("/identities/:provider", requireAuth, async (c) => {
  const p = c.get("principal");
  const provider = c.req.param("provider");
  const body = await readBody(c);
  const row = await c.env.DB.prepare(
    "SELECT subject FROM identities WHERE user_id = ? AND provider = ?",
  )
    .bind(p.userId, provider)
    .first();
  if (!row) throw new ApiError(404, "not_found", "That account isn't connected.");
  await proveIfTwoFactor(c, p.userId, body);
  await c.env.DB.prepare("DELETE FROM identities WHERE user_id = ? AND provider = ?")
    .bind(p.userId, provider)
    .run();
  await audit(c, {
    action: "identity_unlinked",
    userId: p.userId,
    deviceId: p.deviceId,
    target: provider,
  });
  const label = isProvider(provider) ? PROVIDER_INFO[provider].label : provider;
  await securityNotice(c, p.userId, `A ${label} account was disconnected`);
  return c.json({ ok: true });
});
