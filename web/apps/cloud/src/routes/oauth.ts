// Signing in with GitHub, Google or Discord, connecting one to an account, and
// disconnecting it. The callback is a top-level navigation back from the provider, so it
// answers with redirects to the app's /signin page: `?done=1`, `?mfa=<flow>`,
// `?linked=<provider>` or `?error=<code>` (never the provider's own words).
//
// A provider sign-in needs a verified email from the provider (else `error=email_unverified`):
// an account with that email gets the identity connected and signs in; otherwise it's a
// new account with that email. Connecting from Settings (`link`) works for any email.
//
// Login CSRF: `start` sets a random nonce in a short-lived `__Host-` cookie and keeps only
// its hash with the state, and the callback needs both. So a link someone else started
// can't sign your browser in to their account.

import { b64url, sha256 } from "@raptr/protocol/link";
import { type Context, Hono } from "hono";
import { deleteCookie, getCookie, setCookie } from "hono/cookie";
import {
  appOrigin,
  deviceFields,
  finishSignIn,
  newAccount,
  saveFlow,
  takeFlow,
  userByEmail,
} from "../accounts.ts";
import { requireAuth, resolvePrincipal } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import {
  authorizeUrl,
  fetchProfile,
  isProvider,
  type Profile,
  type Provider,
  providerEnabled,
} from "../oauth.ts";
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
  const connect = (userId: string, used: boolean) =>
    db
      .prepare(
        "INSERT INTO identities (provider, subject, user_id, email, created_at, last_used_at) VALUES (?, ?, ?, ?, ?, ?)",
      )
      .bind(s.provider, profile.subject, userId, profile.email, now(), used ? now() : null);

  if (s.intent === "link") {
    const userId = flow.user_id as string;
    if (known && known.user_id !== userId) return back(s.origin, { error: "identity_in_use" });
    if (!known) {
      try {
        await connect(userId, false).run();
      } catch {
        // Another account at the same provider is connected already.
        return back(s.origin, { error: "already_linked" });
      }
      await audit(c, { action: "identity_linked", userId, target: s.provider });
    }
    return back(s.origin, { linked: s.provider });
  }

  let userId: string;
  let orgId: string | undefined;
  if (known) {
    userId = known.user_id;
    await db
      .prepare(
        "UPDATE identities SET last_used_at = ?, email = coalesce(?, email) WHERE provider = ? AND subject = ?",
      )
      .bind(now(), profile.email, s.provider, profile.subject)
      .run();
  } else {
    // An account is its email: without one the provider has verified, there's no account
    // to sign in to or make.
    if (!profile.email) return back(s.origin, { error: "email_unverified" });
    const owner = await userByEmail(c, profile.email);
    if (owner) {
      // The provider vouches for the address, so the identity joins that account. With 2FA
      // on, it still finishes with a second factor below.
      try {
        await connect(owner, true).run();
      } catch {
        return back(s.origin, { error: "already_linked" });
      }
      await audit(c, { action: "identity_linked", userId: owner, target: s.provider });
      userId = owner;
    } else {
      userId = newId("usr");
      orgId = newId("org");
      const name = profile.name.trim().slice(0, 100) || profile.email.split("@")[0] || "Raptr user";
      try {
        await db.batch([
          ...newAccount(c, { userId, orgId, name, email: profile.email }),
          connect(userId, true),
        ]);
      } catch {
        // The same email or identity signed up a moment ago: try again.
        return back(s.origin, { error: "expired" });
      }
    }
  }
  const done = await finishSignIn(c, { userId, method: s.provider, device: s.device, orgId });
  return back(s.origin, "mfa" in done ? { mfa: done.mfa } : { done: "1" });
});

/** Disconnects a provider. The account's email is always a way in, so any can go. */
oauthRoutes.delete("/identities/:provider", requireAuth, async (c) => {
  const p = c.get("principal");
  const provider = c.req.param("provider");
  const row = await c.env.DB.prepare(
    "SELECT subject FROM identities WHERE user_id = ? AND provider = ?",
  )
    .bind(p.userId, provider)
    .first();
  if (!row) throw new ApiError(404, "not_found", "That account isn't connected.");
  await c.env.DB.prepare("DELETE FROM identities WHERE user_id = ? AND provider = ?")
    .bind(p.userId, provider)
    .run();
  await audit(c, {
    action: "identity_unlinked",
    userId: p.userId,
    deviceId: p.deviceId,
    target: provider,
  });
  return c.json({ ok: true });
});
