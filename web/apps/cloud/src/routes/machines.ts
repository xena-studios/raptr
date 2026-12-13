// Pairing machines, the machine list, link tokens, and the two WebSockets (engine, client).
import { type Context, Hono } from "hono";
import { requireAuth, resolvePrincipal } from "../auth.ts";
import type { AppEnv, Principal } from "../env.ts";
import { fromB64url } from "../link/b64.ts";
import { pairPollMessage, verifyText } from "../link/ed25519.ts";
import {
  LINK_TYP,
  type LinkClaims,
  MAX_LIFETIME,
  signJws,
  TICKET_TYP,
  verifyTicket,
} from "../link/token.ts";
import {
  ApiError,
  appOrigins,
  audit,
  clientIp,
  formatCode,
  LIMITS,
  newCode,
  newId,
  normalizeCode,
  now,
  rateLimit,
  readBody,
  reqStr,
  signingKey,
  str,
} from "../util.ts";

const PAIR_TTL = 600;
const PAIR_INTERVAL = 3;
const TICKET_TTL = 60;
/** Engine signatures (pair poll, socket auth) must be this fresh, in seconds. */
export const SIGNATURE_WINDOW = 300;

interface MachineRow {
  id: string;
  org_id: string;
  name: string;
  os: string;
  arch: string;
  version: string;
  public_key: string;
  online: number;
  last_seen: number | null;
  created_at: number;
  role: string;
}

function machineJson(m: MachineRow) {
  return {
    id: m.id,
    org_id: m.org_id,
    name: m.name,
    os: m.os,
    arch: m.arch,
    version: m.version,
    public_key: m.public_key,
    online: m.online === 1,
    last_seen: m.last_seen,
    created_at: m.created_at,
    role: m.role,
  };
}

const MACHINE_COLUMNS =
  "m.id, m.org_id, m.name, m.os, m.arch, m.version, m.public_key, m.online, m.last_seen, m.created_at, om.role";

/** A linked machine the user can reach, with their role in its org; 404 otherwise. */
async function machineFor(
  c: Context<AppEnv>,
  machineId: string,
  userId: string,
): Promise<MachineRow> {
  const m = await c.env.DB.prepare(
    `SELECT ${MACHINE_COLUMNS} FROM machines m JOIN org_members om ON om.org_id = m.org_id
     WHERE m.id = ? AND om.user_id = ? AND m.unlinked_at IS NULL`,
  )
    .bind(machineId, userId)
    .first<MachineRow>();
  if (!m) throw new ApiError(404, "not_found", "No such machine.");
  return m;
}

const canManage = (role: string) => role === "owner" || role === "admin";

/** The permissions a role carries on a machine. Personal use is always the owner. */
function permsFor(role: string): string[] {
  return canManage(role) ? ["*"] : [];
}

function isEd25519Public(x: string): boolean {
  try {
    return fromB64url(x).length === 32;
  } catch {
    return false;
  }
}

function relay(c: Context<AppEnv>, machineId: string) {
  return c.env.MACHINE.get(c.env.MACHINE.idFromName(machineId));
}

export const machineRoutes = new Hono<AppEnv>();

// --- Pairing ---------------------------------------------------------------------------------

machineRoutes.post("/pair/start", async (c) => {
  await rateLimit(c.env, LIMITS.pairStart, clientIp(c));
  const body = await readBody(c);
  const machineKey = reqStr(body, "machine_public_key", 100);
  if (!isEd25519Public(machineKey)) {
    throw new ApiError(
      400,
      "bad_request",
      '"machine_public_key" must be an Ed25519 public key (32 bytes, base64url).',
    );
  }
  const name = reqStr(body, "name", 100);
  const os = reqStr(body, "os", 32);
  const arch = reqStr(body, "arch", 32);
  const version = reqStr(body, "version", 32);
  const pairId = newId("pair");
  const t = now();
  let code = "";
  for (let attempt = 0; ; attempt++) {
    code = newCode();
    const r = await c.env.DB.prepare(
      `INSERT INTO pair_codes (pair_id, code, machine_public_key, name, os, arch, version, created_at, expires_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT (code) DO NOTHING`,
    )
      .bind(pairId, code, machineKey, name, os, arch, version, t, t + PAIR_TTL)
      .run();
    if (r.meta.changes === 1) break;
    if (attempt > 5) throw new ApiError(500, "internal", "Couldn't make a code. Try again.");
  }
  return c.json({
    pair_id: pairId,
    code: formatCode(code),
    expires_in: PAIR_TTL,
    interval: PAIR_INTERVAL,
    verification_uri_complete: `${appOrigins(c.env)[0]}/pair?code=${formatCode(code)}`,
  });
});

machineRoutes.post("/pair/claim", requireAuth, async (c) => {
  await rateLimit(c.env, LIMITS.pairClaim, clientIp(c));
  const p = c.get("principal");
  const body = await readBody(c);
  const code = normalizeCode(reqStr(body, "code", 20));
  const invalid = () =>
    new ApiError(
      404,
      "invalid_code",
      "That code isn't valid. Check it, or run raptr link again on the machine.",
    );
  if (!code) throw invalid();
  const pair = await c.env.DB.prepare(
    "SELECT pair_id, machine_public_key, name, os, arch, version, expires_at, machine_id FROM pair_codes WHERE code = ?",
  )
    .bind(code)
    .first<{
      pair_id: string;
      machine_public_key: string;
      name: string;
      os: string;
      arch: string;
      version: string;
      expires_at: number;
      machine_id: string | null;
    }>();
  if (!pair || pair.expires_at <= now() || pair.machine_id) throw invalid();

  // Personal use: the user's own org. Step 3 lets an admin pick a team's org.
  const wanted = str(body, "org_id", { max: 64, optional: true });
  const org = await c.env.DB.prepare(
    wanted
      ? "SELECT o.id, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ? AND o.id = ?"
      : "SELECT o.id, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ? AND o.personal = 1",
  )
    .bind(...(wanted ? [p.userId, wanted] : [p.userId]))
    .first<{ id: string; role: string }>();
  if (!org || !canManage(org.role))
    throw new ApiError(403, "forbidden", "You can't add machines to that organisation.");

  const machineId = newId("mch");
  const name = str(body, "name", { max: 100, optional: true }) ?? pair.name;
  const t = now();
  const claimed = await c.env.DB.prepare(
    "UPDATE pair_codes SET machine_id = ?, claimed_by = ? WHERE pair_id = ? AND machine_id IS NULL",
  )
    .bind(machineId, p.userId, pair.pair_id)
    .run();
  if (claimed.meta.changes !== 1) throw invalid();
  await c.env.DB.prepare(
    `INSERT INTO machines (id, org_id, name, os, arch, version, public_key, created_by, created_at)
     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  )
    .bind(
      machineId,
      org.id,
      name,
      pair.os,
      pair.arch,
      pair.version,
      pair.machine_public_key,
      p.userId,
      t,
    )
    .run();
  await audit(c, {
    action: "machine_paired",
    userId: p.userId,
    orgId: org.id,
    deviceId: p.deviceId,
    target: machineId,
  });
  return c.json(
    machineJson({
      id: machineId,
      org_id: org.id,
      name,
      os: pair.os,
      arch: pair.arch,
      version: pair.version,
      public_key: pair.machine_public_key,
      online: 0,
      last_seen: null,
      created_at: t,
      role: org.role,
    }),
  );
});

machineRoutes.post("/pair/poll", async (c) => {
  await rateLimit(c.env, LIMITS.pairPoll, clientIp(c));
  const body = await readBody(c);
  const pairId = reqStr(body, "pair_id", 64);
  const ts = body.ts;
  const sig = reqStr(body, "sig", 200);
  if (typeof ts !== "number" || !Number.isSafeInteger(ts))
    throw new ApiError(400, "bad_request", '"ts" must be an integer.');
  const t = now();
  const pair = await c.env.DB.prepare(
    "SELECT machine_public_key, expires_at, last_polled_at, machine_id FROM pair_codes WHERE pair_id = ?",
  )
    .bind(pairId)
    .first<{
      machine_public_key: string;
      expires_at: number;
      last_polled_at: number | null;
      machine_id: string | null;
    }>();
  if (!pair || pair.expires_at <= t) {
    if (pair) await c.env.DB.prepare("DELETE FROM pair_codes WHERE pair_id = ?").bind(pairId).run();
    throw new ApiError(400, "expired_token", "The code expired. Run raptr link again.");
  }
  if (
    Math.abs(t - ts) > SIGNATURE_WINDOW ||
    !(await verifyText(pair.machine_public_key, pairPollMessage(pairId, ts), sig))
  ) {
    throw new ApiError(
      401,
      "bad_signature",
      "The machine's signature didn't check out (is its clock right?).",
    );
  }
  if (!pair.machine_id) {
    const tooSoon = pair.last_polled_at !== null && t - pair.last_polled_at < PAIR_INTERVAL - 1;
    await c.env.DB.prepare("UPDATE pair_codes SET last_polled_at = ? WHERE pair_id = ?")
      .bind(t, pairId)
      .run();
    if (tooSoon) throw new ApiError(400, "slow_down", "Polling too fast.");
    throw new ApiError(400, "authorization_pending", "Waiting for someone to enter the code.");
  }
  await c.env.DB.prepare("DELETE FROM pair_codes WHERE pair_id = ?").bind(pairId).run();
  const machine = await c.env.DB.prepare("SELECT org_id FROM machines WHERE id = ?")
    .bind(pair.machine_id)
    .first<{ org_id: string }>();
  const key = await signingKey(c.env);
  return c.json({
    machine_id: pair.machine_id,
    org_id: machine?.org_id,
    cloud_public_key: key.x,
    cloud_url: c.env.CLOUD_URL,
  });
});

// --- Machines --------------------------------------------------------------------------------

machineRoutes.get("/machines", requireAuth, async (c) => {
  const p = c.get("principal");
  const rows = await c.env.DB.prepare(
    `SELECT ${MACHINE_COLUMNS} FROM machines m JOIN org_members om ON om.org_id = m.org_id
     WHERE om.user_id = ? AND m.unlinked_at IS NULL ORDER BY m.created_at`,
  )
    .bind(p.userId)
    .all<MachineRow>();
  return c.json(rows.results.map(machineJson));
});

machineRoutes.patch("/machines/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p.userId);
  if (!canManage(m.role)) throw new ApiError(403, "forbidden", "You can't rename this machine.");
  const body = await readBody(c);
  const name = reqStr(body, "name", 100).trim();
  if (!name) throw new ApiError(400, "bad_request", '"name" is required.');
  await c.env.DB.prepare("UPDATE machines SET name = ? WHERE id = ?").bind(name, m.id).run();
  return c.json(machineJson({ ...m, name }));
});

machineRoutes.delete("/machines/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p.userId);
  if (!canManage(m.role)) throw new ApiError(403, "forbidden", "You can't unlink this machine.");
  await c.env.DB.prepare("UPDATE machines SET unlinked_at = ?, online = 0 WHERE id = ?")
    .bind(now(), m.id)
    .run();
  await relay(c, m.id).fetch("https://relay/unlink", { method: "POST" });
  await audit(c, {
    action: "machine_unlinked",
    userId: p.userId,
    orgId: m.org_id,
    deviceId: p.deviceId,
    target: m.id,
  });
  return c.json({ ok: true });
});

machineRoutes.post("/machines/:id/token", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p.userId);
  const row = await c.env.DB.prepare(
    "SELECT d.name AS dn, d.public_key, d.key_id, u.name FROM devices d JOIN users u ON u.id = d.user_id WHERE d.id = ?",
  )
    .bind(p.deviceId)
    .first<{ dn: string; public_key: string | null; key_id: string | null; name: string }>();
  if (!row?.public_key || !row.key_id) {
    throw new ApiError(
      409,
      "device_key_missing",
      "This device has no encryption key yet; register one first.",
    );
  }
  const key = await signingKey(c.env);
  const iat = now();
  const claims: LinkClaims = {
    iss: c.env.CLOUD_URL,
    aud: m.id,
    sub: p.userId,
    org: m.org_id,
    dev: p.deviceId,
    dk: { kid: row.key_id, pub: row.public_key },
    perms: permsFor(m.role),
    iat,
    exp: iat + MAX_LIFETIME,
    jti: newId("tok"),
    name: row.name,
    dn: row.dn,
  };
  return c.json({
    token: await signJws(key.privateKey, LINK_TYP, claims),
    expires_at: claims.exp,
    expires_in: MAX_LIFETIME,
  });
});

machineRoutes.post("/machines/:id/ticket", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p.userId);
  const key = await signingKey(c.env);
  const iat = now();
  const ticket = await signJws(key.privateKey, TICKET_TYP, {
    iss: c.env.CLOUD_URL,
    aud: m.id,
    sub: p.userId,
    dev: p.deviceId,
    iat,
    exp: iat + TICKET_TTL,
    jti: newId("tkt"),
  });
  return c.json({ ticket, expires_in: TICKET_TTL });
});

function requireUpgrade(c: Context<AppEnv>): void {
  if (c.req.header("upgrade")?.toLowerCase() !== "websocket") {
    throw new ApiError(426, "upgrade_required", "This endpoint is a WebSocket.");
  }
}

/** The client's WebSocket: one Link session. Auth: cookie (with an allowed Origin), Bearer, or ?ticket=. */
machineRoutes.get("/machines/:id/session", async (c) => {
  requireUpgrade(c);
  const machineId = c.req.param("id");
  let principal: Principal | null = null;
  let ticketJti: string | undefined;
  let ticketExp: number | undefined;
  const ticket = c.req.query("ticket");
  if (ticket) {
    const key = await signingKey(c.env);
    const v = await verifyTicket(ticket, {
      publicKey: key.publicKey,
      iss: c.env.CLOUD_URL,
      aud: machineId,
      now: now(),
    });
    if (!v.ok) throw new ApiError(401, "unauthorized", "That ticket isn't valid any more.");
    const dev = await c.env.DB.prepare(
      "SELECT id FROM devices WHERE id = ? AND user_id = ? AND revoked_at IS NULL",
    )
      .bind(v.claims.dev, v.claims.sub)
      .first();
    if (!dev) throw new ApiError(401, "unauthorized", "That device was signed out.");
    principal = { userId: v.claims.sub, deviceId: v.claims.dev, via: "ticket" };
    ticketJti = v.claims.jti;
    ticketExp = v.claims.exp;
  } else {
    principal = await resolvePrincipal(c);
    // Cookies ride along on cross-site WebSocket requests; only the app's origin may use them.
    if (principal?.via === "cookie" && !appOrigins(c.env).includes(c.req.header("origin") ?? "")) {
      throw new ApiError(403, "forbidden", "This origin can't open Raptr Cloud sessions.");
    }
  }
  if (!principal) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  await machineFor(c, machineId, principal.userId);
  const headers = new Headers({
    Upgrade: "websocket",
    "x-raptr-machine": machineId,
    "x-raptr-user": principal.userId,
    "x-raptr-device": principal.deviceId,
  });
  if (ticketJti) {
    headers.set("x-raptr-ticket", ticketJti);
    headers.set("x-raptr-ticket-exp", String(ticketExp));
  }
  return relay(c, machineId).fetch("https://relay/client", { headers });
});

/** The engine's WebSocket. It authenticates inside the socket (nonce, then a signed auth frame). */
machineRoutes.get("/machines/:id/engine", async (c) => {
  requireUpgrade(c);
  const machineId = c.req.param("id");
  const m = await c.env.DB.prepare("SELECT id, public_key, unlinked_at FROM machines WHERE id = ?")
    .bind(machineId)
    .first<{ id: string; public_key: string; unlinked_at: number | null }>();
  if (!m) throw new ApiError(404, "not_found", "No such machine.");
  return relay(c, machineId).fetch("https://relay/engine", {
    headers: {
      Upgrade: "websocket",
      "x-raptr-machine": m.id,
      "x-raptr-machine-key": m.public_key,
      "x-raptr-unlinked": m.unlinked_at ? "1" : "0",
    },
  });
});
