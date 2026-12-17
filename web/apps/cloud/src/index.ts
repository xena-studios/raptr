// Raptr Cloud (cloud.raptr.dev): the web app (static assets, served before this Worker runs)
// and the API under /v1. Email-based accounts (email links; GitHub, Google and Discord
// when set up; passkeys and an authenticator app as second factors), pairing machines, and the Link relay
// between clients and engines. Hono on Cloudflare Workers, D1, and one Durable Object per
// machine. The wire contract is docs/link-protocol.md.
import { Hono } from "hono";
import { cors } from "hono/cors";
import type { AppEnv, Env } from "./env.ts";
import { authRoutes } from "./routes/auth.ts";
import { deviceRoutes } from "./routes/devices.ts";
import { emailRoutes } from "./routes/email.ts";
import { inviteRoutes } from "./routes/invites.ts";
import { machineRoutes } from "./routes/machines.ts";
import { meRoutes } from "./routes/me.ts";
import { mfaRoutes } from "./routes/mfa.ts";
import { oauthRoutes } from "./routes/oauth.ts";
import { AUDIT_DAYS, orgRoutes } from "./routes/orgs.ts";
import { tokenRoutes } from "./routes/tokens.ts";
import { ApiError, appOrigins, bucketsByWindow, LONGEST_WINDOW, now, signingKey } from "./util.ts";

export { MachineRelay } from "./relay.ts";

const app = new Hono<AppEnv>();

// When the request came in, before anything is read for it: a link token's `iat`, so a
// revocation that lands while the request runs always covers it.
app.use("*", async (c, next) => {
  c.set("t0", now());
  await next();
});

// Nothing the Worker answers is to be read as another type (an error as HTML, a picture as
// a script).
app.use("*", async (c, next) => {
  await next();
  if (c.res.status !== 101) c.header("X-Content-Type-Options", "nosniff");
});

// The web app is served from this same origin (Workers static assets, wrangler.jsonc), so
// it needs no CORS. APP_ORIGIN may name more origins (the Vite dev server in development, or
// a self-hoster's separate app): those, and only those, get CORS with credentials.
app.use("/v1/*", async (c, next) => {
  const handler = cors({
    origin: (origin) => (appOrigins(c.env).includes(origin) ? origin : null),
    credentials: true,
    allowMethods: ["GET", "POST", "PUT", "PATCH", "DELETE"],
    allowHeaders: ["Content-Type", "Authorization", "X-Raptr"],
    maxAge: 600,
  });
  return handler(c, next);
});

// CSRF: every mutating request carries `X-Raptr: 1`. A cross-site form can't set it, and
// setting it from another origin needs a CORS preflight that only the app's origin passes.
app.use("/v1/*", async (c, next) => {
  const m = c.req.method;
  if (
    (m === "POST" || m === "PATCH" || m === "DELETE" || m === "PUT") &&
    c.req.header("x-raptr") !== "1"
  ) {
    throw new ApiError(403, "csrf", "Missing the X-Raptr: 1 header.");
  }
  await next();
  // Nothing is cached unless a route says so (keys, pictures).
  if (!c.res.headers.has("Cache-Control")) c.header("Cache-Control", "no-store");
});

app.get("/health", (c) => c.json({ ok: true, service: "raptr-cloud" }));
app.get("/v1/health", (c) => c.json({ ok: true, service: "raptr-cloud" }));

app.get("/v1/keys", async (c) => {
  const key = await signingKey(c.env);
  c.header("Cache-Control", "public, max-age=300");
  return c.json({
    issuer: c.env.CLOUD_URL,
    keys: [{ kty: "OKP", crv: "Ed25519", x: key.x, kid: key.kid, alg: "EdDSA", use: "sig" }],
  });
});

app.route("/v1/auth", authRoutes);
app.route("/v1/auth", oauthRoutes);
app.route("/v1/auth", emailRoutes);
app.route("/v1/auth", mfaRoutes);
app.route("/v1", meRoutes);
app.route("/v1", deviceRoutes);
app.route("/v1", machineRoutes);
app.route("/v1", orgRoutes);
app.route("/v1", inviteRoutes);
app.route("/v1", tokenRoutes);

app.notFound((c) => c.json({ error: "not_found", message: "No such endpoint." }, 404));

app.onError((err, c) => {
  if (err instanceof ApiError) {
    for (const [k, v] of Object.entries(err.headers)) c.header(k, v);
    c.header("Cache-Control", "no-store");
    return c.json({ error: err.code, message: err.message }, err.status);
  }
  console.error(err);
  return c.json({ error: "internal", message: "Something went wrong on our side." }, 500);
});

/** Hourly: drop expired codes, challenges, sessions, invites and rate-limit windows, and
 *  audit rows past 90 days. Each step on its own, so one failing (logged as `cleanup
 *  failed`) doesn't stop the rest; it throws at the end if any did. */
export async function cleanup(env: Env): Promise<void> {
  const t = now();
  const db = env.DB;
  const steps: [string, D1PreparedStatement[]][] = [
    [
      "pairing codes",
      [
        // A machine claimed but never confirmed on the machine leaves the account.
        db
          .prepare(
            "UPDATE machines SET unlinked_at = ? WHERE unlinked_at IS NULL AND id IN (SELECT machine_id FROM pair_codes WHERE expires_at < ? AND machine_id IS NOT NULL)",
          )
          .bind(t, t),
        db.prepare("DELETE FROM pair_codes WHERE expires_at < ?").bind(t),
      ],
    ],
    ["device codes", [db.prepare("DELETE FROM device_codes WHERE expires_at < ?").bind(t)]],
    ["challenges", [db.prepare("DELETE FROM challenges WHERE expires_at < ?").bind(t)]],
    ["sessions", [db.prepare("DELETE FROM sessions WHERE expires_at < ?").bind(t)]],
    ["invites", [db.prepare("DELETE FROM invites WHERE expires_at < ?").bind(t)]],
    ["audit", [db.prepare("DELETE FROM audit WHERE at < ?").bind(t - AUDIT_DAYS * 86400)]],
    ["rate limits", rateLimitCleanup(db, t)],
  ];
  let failed = 0;
  for (const [what, statements] of steps) {
    try {
      await db.batch(statements);
    } catch (e) {
      failed++;
      console.error(`cleanup failed (${what}): ${e instanceof Error ? e.message : String(e)}`);
    }
  }
  if (failed) throw new Error(`cleanup failed: ${failed} step(s)`);
}

/** Rate-limit rows go once their window has ended: a 10-minute window's rows within the
 *  hour after it, so rows keyed by an address live about as long as their window (an hour
 *  at most, so under 2 hours with the hourly run). Buckets no limit names any more go
 *  after the longest window. */
function rateLimitCleanup(db: D1Database, t: number): D1PreparedStatement[] {
  const out: D1PreparedStatement[] = [];
  for (const [length, buckets] of bucketsByWindow()) {
    out.push(
      db
        .prepare(
          `DELETE FROM rate_limits WHERE window <= ? AND substr(key, 1, instr(key, ':') - 1) IN (${buckets.map(() => "?").join(", ")})`,
        )
        .bind(t - length, ...buckets),
    );
  }
  out.push(db.prepare("DELETE FROM rate_limits WHERE window <= ?").bind(t - LONGEST_WINDOW));
  return out;
}

export default {
  fetch: app.fetch,
  async scheduled(_controller, env, ctx) {
    ctx.waitUntil(cleanup(env));
  },
} satisfies ExportedHandler<Env>;
