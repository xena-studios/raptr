// Stand-ins for GitHub, Google and Discord: the Worker's outgoing fetches to them are
// answered here (the Worker runs in the tests' isolate).
import { vi } from "vitest";
import { Api, type Res } from "./api.ts";

export interface FakeProfile {
  subject: string;
  name?: string;
  email?: string;
  verified?: boolean;
  /** GitHub's avatar_url, Google's picture, or (Discord) the avatar hash. */
  avatar?: string;
}

/** Answers for picture URLs (by exact URL), and every URL fetched that isn't a provider
 *  API: the tests check nothing else is ever reached. */
export const images = new Map<string, () => Response>();
export const fetchedImages: string[] = [];

/** A tiny valid-looking PNG (its signature and an IHDR), `size` bytes long. */
export function pngBytes(size = 64): Uint8Array<ArrayBuffer> {
  const b = new Uint8Array(size);
  b.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, 0x49, 0x48, 0x44, 0x52]);
  return b;
}

/** What each provider answers for the next code exchange (by code). */
const profiles = new Map<string, { provider: string; profile: FakeProfile }>();
export const exchanges: { provider: string; body: URLSearchParams }[] = [];
let failExchange = false;

function json(body: unknown, status = 200): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json" },
  });
}

function providerOfToken(url: string): string | null {
  if (url.startsWith("https://github.com/login/oauth/access_token")) return "github";
  if (url.startsWith("https://oauth2.googleapis.com/token")) return "google";
  if (url.startsWith("https://discord.com/api/oauth2/token")) return "discord";
  return null;
}

/** Access tokens handed out, to the profile they read. */
const tokens = new Map<string, FakeProfile>();

export function installProviders(): void {
  vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
    const req = new Request(input, init);
    const url = req.url;
    const provider = providerOfToken(url);
    if (provider) {
      const body = new URLSearchParams(await req.text());
      exchanges.push({ provider, body });
      const entry = profiles.get(body.get("code") ?? "");
      if (failExchange || !entry || entry.provider !== provider)
        return json({ error: "bad_verification_code" }, 400);
      const token = `tok_${Math.random().toString(36).slice(2)}`;
      tokens.set(token, entry.profile);
      return json({ access_token: token, token_type: "bearer" });
    }
    const auth = req.headers.get("authorization")?.replace(/^Bearer /, "") ?? "";
    const p = tokens.get(auth);
    if (url === "https://api.github.com/user") {
      if (!p || !req.headers.get("user-agent")) return json({ message: "Bad" }, 401);
      return json({
        id: Number(p.subject),
        login: p.name ?? "octo",
        name: p.name ?? null,
        ...(p.avatar ? { avatar_url: p.avatar } : {}),
      });
    }
    if (url === "https://api.github.com/user/emails") {
      if (!p) return json({ message: "Bad" }, 401);
      return json(
        p.email
          ? [
              { email: "old@example.com", primary: false, verified: true },
              { email: p.email, primary: true, verified: p.verified ?? true },
            ]
          : [],
      );
    }
    if (url === "https://openidconnect.googleapis.com/v1/userinfo") {
      if (!p) return json({ error: "invalid_token" }, 401);
      return json({
        sub: p.subject,
        name: p.name,
        email: p.email,
        email_verified: p.verified ?? true,
        ...(p.avatar ? { picture: p.avatar } : {}),
      });
    }
    if (url === "https://discord.com/api/users/@me") {
      if (!p) return json({ message: "401: Unauthorized" }, 401);
      return json({
        id: p.subject,
        username: p.name ?? "someone",
        global_name: p.name ?? null,
        email: p.email ?? null,
        verified: p.verified ?? true,
        avatar: p.avatar ?? null,
      });
    }
    // Anything else is a picture (or an attempt to reach somewhere it shouldn't): never
    // the real network.
    fetchedImages.push(url);
    const image = images.get(url);
    if (image) return image();
    return new Response("not found", { status: 404 });
  });
}

/** The next code exchange at `provider` with `code` signs in as `profile`. */
export function willSignIn(provider: string, code: string, profile: FakeProfile): void {
  profiles.set(code, { provider, profile });
}

export function setExchangeFailing(on: boolean): void {
  failExchange = on;
}

let codes = 0;

/** A browser going through the provider: start, then the callback with what the provider
 *  sends back. Returns the redirect's query, and the start's state. */
export async function oauth(
  api: Api,
  provider: string,
  profile: FakeProfile | null,
  opts: {
    intent?: "login" | "link";
    device?: unknown;
    tamper?: (q: URLSearchParams) => void;
    callbackProvider?: string;
    /** A fresh check for `link` with 2FA on (`proof(user)`, or `{ code }`). */
    check?: object;
  } = {},
): Promise<{ start: Res; redirect: URL; query: URLSearchParams; state: string }> {
  const start = await api.post(`/v1/auth/oauth/${provider}/start`, {
    intent: opts.intent ?? "login",
    ...(opts.device ? { device: opts.device } : {}),
    ...opts.check,
  });
  if (start.status !== 200) throw new Error(`oauth start: ${JSON.stringify(start.body)}`);
  const authorize = new URL(start.body.url);
  const state = authorize.searchParams.get("state") as string;
  const q = new URLSearchParams({ state });
  if (profile) {
    const code = `code_${++codes}`;
    willSignIn(provider, code, profile);
    q.set("code", code);
  } else q.set("error", "access_denied");
  opts.tamper?.(q);
  const res = await api.get(`/v1/auth/oauth/${opts.callbackProvider ?? provider}/callback?${q}`);
  if (res.status !== 302) throw new Error(`callback: ${res.status} ${JSON.stringify(res.body)}`);
  const redirect = new URL(res.headers.get("location") as string);
  return { start, redirect, query: redirect.searchParams, state };
}

export { Api };
