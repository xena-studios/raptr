// Raptr Cloud (cloud.raptr.dev): email-based accounts (email links; GitHub, Google and Discord
// when set up; passkeys and an authenticator app as second factors), pairing machines, and the Link relay
// between clients and engines. Hono on Cloudflare Workers, D1, and one Durable Object per
// machine. The wire contract is docs/link-protocol.md.
import { Hono } from "hono";
import { cors } from "hono/cors";
import { requireAuth } from "./auth.ts";
import type { AppEnv, Env } from "./env.ts";
import { secondFactors } from "./factors.ts";
import { authRoutes } from "./routes/auth.ts";
import { deviceRoutes } from "./routes/devices.ts";
import { emailRoutes } from "./routes/email.ts";
import { inviteRoutes } from "./routes/invites.ts";
import { machineRoutes } from "./routes/machines.ts";
import { mfaRoutes } from "./routes/mfa.ts";
import { oauthRoutes } from "./routes/oauth.ts";
import { AUDIT_DAYS, orgRoutes } from "./routes/orgs.ts";
import { tokenRoutes } from "./routes/tokens.ts";
import { ApiError, appOrigins, now, signingKey } from "./util.ts";

export { MachineRelay } from "./relay.ts";

const app = new Hono<AppEnv>();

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
  c.header("Cache-Control", "no-store");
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

app.get("/v1/me", requireAuth, async (c) => {
  const p = c.get("principal");
  const db = c.env.DB;
  const [user, org, passkeys, identities, factors] = await Promise.all([
    db.prepare("SELECT id, name, email, created_at FROM users WHERE id = ?").bind(p.userId).first(),
    db
      .prepare(
        "SELECT o.id, o.name, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ? AND o.personal = 1",
      )
      .bind(p.userId)
      .first(),
    db
      .prepare(
        "SELECT id, name, created_at, last_used_at FROM passkeys WHERE user_id = ? ORDER BY created_at",
      )
      .bind(p.userId)
      .all(),
    db
      .prepare(
        "SELECT provider, email, created_at, last_used_at FROM identities WHERE user_id = ? ORDER BY created_at",
      )
      .bind(p.userId)
      .all(),
    secondFactors(c, p.userId),
  ]);
  return c.json({
    user,
    org,
    device_id: p.deviceId,
    passkeys: passkeys.results,
    identities: identities.results,
    totp: factors.totp,
    two_factor: factors.passkey || factors.totp,
    recovery_codes_left: factors.recoveryLeft,
  });
});

app.route("/v1/auth", authRoutes);
app.route("/v1/auth", oauthRoutes);
app.route("/v1/auth", emailRoutes);
app.route("/v1/auth", mfaRoutes);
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
 *  audit rows past 90 days. */
export async function cleanup(env: Env): Promise<void> {
  const t = now();
  const db = env.DB;
  await db.batch([
    // A machine claimed but never confirmed on the machine leaves the account.
    db
      .prepare(
        "UPDATE machines SET unlinked_at = ? WHERE unlinked_at IS NULL AND id IN (SELECT machine_id FROM pair_codes WHERE expires_at < ? AND machine_id IS NOT NULL)",
      )
      .bind(t, t),
    db.prepare("DELETE FROM pair_codes WHERE expires_at < ?").bind(t),
    db.prepare("DELETE FROM device_codes WHERE expires_at < ?").bind(t),
    db.prepare("DELETE FROM challenges WHERE expires_at < ?").bind(t),
    db.prepare("DELETE FROM sessions WHERE expires_at < ?").bind(t),
    db.prepare("DELETE FROM invites WHERE expires_at < ?").bind(t),
    db.prepare("DELETE FROM audit WHERE at < ?").bind(t - AUDIT_DAYS * 86400),
    // The longest rate-limit window is an hour.
    db.prepare("DELETE FROM rate_limits WHERE window < ?").bind(t - 7200),
  ]);
}

export default {
  fetch: app.fetch,
  async scheduled(_controller, env, ctx) {
    ctx.waitUntil(cleanup(env));
  },
} satisfies ExportedHandler<Env>;
