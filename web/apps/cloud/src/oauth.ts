// Signing in with GitHub, Google or Discord: the OAuth 2.0 authorization code flow with
// PKCE (S256). Each provider is a small table entry: where to send the person, where to
// trade the code, and how to read who they are from its profile API.

import type { Env } from "./env.ts";
import { providerAvatarUrl } from "./profile.ts";
import { normalizeEmail } from "./util.ts";

export const PROVIDERS = ["github", "google", "discord"] as const;
export type Provider = (typeof PROVIDERS)[number];

/** Who the provider says signed in. `email` only when the provider says it's verified;
 *  `avatar` a 256-pixel picture on the provider's image host, if they have one. */
export interface Profile {
  subject: string;
  name: string;
  email: string | null;
  avatar: string | null;
}

/** A picture URL at 256 pixels, if it's on an allowed host. */
function sized(url: unknown, size: (u: URL) => void): string | null {
  const ok = providerAvatarUrl(url);
  if (!ok) return null;
  const u = new URL(ok);
  size(u);
  return u.toString();
}

interface ProviderInfo {
  label: string;
  authorize: string;
  token: string;
  scope: string;
  /** Extra query parameters for the authorize URL. */
  extra?: Record<string, string>;
  profile: (accessToken: string) => Promise<Profile>;
}

const UA = "raptr-cloud";
/** A provider call gives up after this long (the sign-in then fails and can be retried). */
const TIMEOUT = 10_000;

async function getJson<T>(url: string, token: string, headers: Record<string, string> = {}) {
  const res = await fetch(url, {
    headers: { Authorization: `Bearer ${token}`, Accept: "application/json", ...headers },
    signal: AbortSignal.timeout(TIMEOUT),
  });
  if (!res.ok) throw new Error(`${url}: ${res.status}`);
  return (await res.json()) as T;
}

/** A provider's email, if it's a plain address (as for email sign-in), else none. */
const lower = (email: unknown): string | null =>
  typeof email === "string" ? normalizeEmail(email) : null;

export const PROVIDER_INFO: Record<Provider, ProviderInfo> = {
  github: {
    label: "GitHub",
    authorize: "https://github.com/login/oauth/authorize",
    token: "https://github.com/login/oauth/access_token",
    scope: "read:user user:email",
    async profile(token) {
      const headers = { "User-Agent": UA, Accept: "application/vnd.github+json" };
      const user = await getJson<{
        id: number;
        login: string;
        name: string | null;
        avatar_url?: string;
      }>("https://api.github.com/user", token, headers);
      const emails = await getJson<{ email: string; primary: boolean; verified: boolean }[]>(
        "https://api.github.com/user/emails",
        token,
        headers,
      ).catch(() => []);
      const primary = emails.find((e) => e.primary && e.verified);
      if (typeof user.id !== "number") throw new Error("github: no id");
      return {
        subject: String(user.id),
        name: user.name || user.login,
        email: lower(primary?.email),
        avatar: sized(user.avatar_url, (u) => u.searchParams.set("s", "256")),
      };
    },
  },
  google: {
    label: "Google",
    authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    token: "https://oauth2.googleapis.com/token",
    scope: "openid email profile",
    extra: { prompt: "select_account" },
    async profile(token) {
      const u = await getJson<{
        sub: string;
        name?: string;
        email?: string;
        email_verified?: boolean;
        picture?: string;
      }>("https://openidconnect.googleapis.com/v1/userinfo", token);
      if (!u.sub) throw new Error("google: no sub");
      const email = u.email_verified === true ? lower(u.email) : null;
      return {
        subject: u.sub,
        name: u.name || email?.split("@")[0] || "Google user",
        email,
        // Google sizes by a suffix: …=s96-c.
        avatar: sized(u.picture, (x) => {
          x.pathname = `${x.pathname.replace(/=s\d+(-c)?$/, "")}=s256-c`;
        }),
      };
    },
  },
  discord: {
    label: "Discord",
    authorize: "https://discord.com/oauth2/authorize",
    token: "https://discord.com/api/oauth2/token",
    scope: "identify email",
    async profile(token) {
      const u = await getJson<{
        id: string;
        username: string;
        global_name?: string | null;
        email?: string | null;
        verified?: boolean;
        avatar?: string | null;
      }>("https://discord.com/api/users/@me", token, { "User-Agent": UA });
      if (!u.id) throw new Error("discord: no id");
      // Discord gives a hash; the picture is on its CDN (a still WebP, even when animated:
      // a PNG at 256 px can pass the 32 KB cap).
      const avatar =
        typeof u.avatar === "string" && /^(a_)?[0-9a-f]{32}$/.test(u.avatar) && /^\d+$/.test(u.id)
          ? `https://cdn.discordapp.com/avatars/${u.id}/${u.avatar}.webp?size=256`
          : null;
      return {
        subject: u.id,
        name: u.global_name || u.username,
        email: u.verified === true ? lower(u.email) : null,
        avatar: providerAvatarUrl(avatar),
      };
    },
  },
};

function credentials(env: Env, p: Provider): { id: string; secret: string } | null {
  const pair = {
    github: [env.GITHUB_CLIENT_ID, env.GITHUB_CLIENT_SECRET],
    google: [env.GOOGLE_CLIENT_ID, env.GOOGLE_CLIENT_SECRET],
    discord: [env.DISCORD_CLIENT_ID, env.DISCORD_CLIENT_SECRET],
  }[p];
  return pair[0] && pair[1] ? { id: pair[0], secret: pair[1] } : null;
}

export function providerEnabled(env: Env, p: Provider): boolean {
  return credentials(env, p) !== null;
}

export function isProvider(s: string): s is Provider {
  return (PROVIDERS as readonly string[]).includes(s);
}

export const redirectUri = (env: Env, p: Provider) =>
  `${env.CLOUD_URL.replace(/\/+$/, "")}/v1/auth/oauth/${p}/callback`;

export function authorizeUrl(env: Env, p: Provider, state: string, codeChallenge: string): string {
  const info = PROVIDER_INFO[p];
  const creds = credentials(env, p);
  if (!creds) throw new Error(`${p} isn't set up`);
  const q = new URLSearchParams({
    response_type: "code",
    client_id: creds.id,
    redirect_uri: redirectUri(env, p),
    scope: info.scope,
    state,
    code_challenge: codeChallenge,
    code_challenge_method: "S256",
    ...info.extra,
  });
  return `${info.authorize}?${q}`;
}

/** Trades the code for an access token, then reads the profile. Throws on any failure. */
export async function fetchProfile(
  env: Env,
  p: Provider,
  code: string,
  verifier: string,
): Promise<Profile> {
  const info = PROVIDER_INFO[p];
  const creds = credentials(env, p);
  if (!creds) throw new Error(`${p} isn't set up`);
  const res = await fetch(info.token, {
    method: "POST",
    headers: {
      "Content-Type": "application/x-www-form-urlencoded",
      Accept: "application/json",
      "User-Agent": UA,
    },
    body: new URLSearchParams({
      grant_type: "authorization_code",
      code,
      redirect_uri: redirectUri(env, p),
      client_id: creds.id,
      client_secret: creds.secret,
      code_verifier: verifier,
    }),
    signal: AbortSignal.timeout(TIMEOUT),
  });
  const body = (await res.json().catch(() => ({}))) as { access_token?: unknown };
  if (!res.ok || typeof body.access_token !== "string") throw new Error(`${p}: token exchange`);
  return info.profile(body.access_token);
}
