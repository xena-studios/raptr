// Pairing machines, the machine list, link tokens, transfers, and the two WebSockets
// (engine, client).

import { fromB64url, pairConfirmMessage, pairPollMessage, verifyText } from "@raptr/protocol/link";
import { type Context, Hono } from "hono";
import { requireAuth, requireAuthOrToken, resolvePrincipal, ticketPrincipal } from "../auth.ts";
import type { AppEnv, Principal } from "../env.ts";
import {
  LINK_TYP,
  type LinkClaims,
  MAX_LIFETIME,
  signJws,
  TICKET_TYP,
  verifyTicket,
} from "../link/token.ts";
import { checkName, fitName } from "../profile.ts";
import { canManage, computePerms, type GrantRow, membersOf, revokeUser } from "../teams.ts";
import {
  ApiError,
  appOrigins,
  audit,
  auditStatement,
  checkLimit,
  clientIp,
  formatCode,
  ipBucket,
  LIMITS,
  netBucket,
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
  org_name: string;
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
    org_name: m.org_name,
  };
}

/** Linked machines in the principal's orgs, with their role and the org's name. */
function machinesQuery(p: Principal, where: string): string {
  return `SELECT m.id, m.org_id, m.name, m.os, m.arch, m.version, m.public_key, m.online,
            m.last_seen, m.created_at, om.role, o.name AS org_name
     FROM machines m JOIN ${membersOf(p)} om ON om.org_id = m.org_id JOIN orgs o ON o.id = m.org_id
     WHERE om.user_id = ? AND m.unlinked_at IS NULL AND ${where}`;
}

/** A guest lists only the machines they hold a grant on. */
const GUEST_FILTER = `(om.role != 'guest' OR EXISTS (SELECT 1 FROM grants g
  WHERE g.org_id = m.org_id AND g.user_id = om.user_id AND g.machine_id = m.id))`;

/** A linked machine in one of the principal's orgs, with their role there; 404 otherwise,
 *  and for a guest without grants on it (it isn't theirs to know about). */
async function machineFor(
  c: Context<AppEnv>,
  machineId: string,
  p: Principal,
): Promise<MachineRow> {
  const m = await c.env.DB.prepare(machinesQuery(p, `m.id = ? AND ${GUEST_FILTER}`))
    .bind(p.userId, machineId)
    .first<MachineRow>();
  if (!m) throw new ApiError(404, "not_found", "No such machine.");
  return m;
}

/** A machine's name as typed: the name rules, up to 100 characters; a hostname
 *  (`mc.example.net`) is fine, since machine names never reach an email. */
const machineName = (input: string): string =>
  checkName(input, "A machine's name", 100, { links: true });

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
  await rateLimit(c.env, LIMITS.pairStart, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const machineKey = reqStr(body, "machine_public_key", 100);
  if (!isEd25519Public(machineKey)) {
    throw new ApiError(
      400,
      "bad_request",
      '"machine_public_key" must be an Ed25519 public key (32 bytes, base64url).',
    );
  }
  // The machine's hostname, from its engine: cleaned, never refused.
  const name = fitName(reqStr(body, "name", 400), "Machine", 100, { links: true });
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
  const p = c.get("principal");
  const ip = clientIp(c);
  const net = netBucket(ip);
  await rateLimit(c.env, LIMITS.pairClaim, ipBucket(ip));
  await rateLimit(c.env, LIMITS.pairClaimUser, p.userId);
  await checkLimit(c.env, LIMITS.pairClaimFailedUser, p.userId);
  await checkLimit(c.env, LIMITS.pairClaimFailedNet, net);
  await checkLimit(c.env, LIMITS.pairClaimFailed, "all");
  const body = await readBody(c);
  const code = normalizeCode(reqStr(body, "code", 20));
  // A wrong code counts against the account, its network, and everyone's guesses together
  // (a breaker set far above what one account or network can reach).
  const invalid = async () => {
    await Promise.all([
      rateLimit(c.env, LIMITS.pairClaimFailedUser, p.userId).catch(() => {}),
      rateLimit(c.env, LIMITS.pairClaimFailedNet, net).catch(() => {}),
      rateLimit(c.env, LIMITS.pairClaimFailed, "all").catch(() => {}),
    ]);
    return new ApiError(
      404,
      "invalid_code",
      "That code isn't valid. Check it, or run raptr link again on the machine.",
    );
  };
  if (!code) throw await invalid();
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
  if (!pair || pair.expires_at <= now() || pair.machine_id) throw await invalid();

  // Personal use: the user's own org. Step 3 lets an admin pick a team's org.
  const wanted = str(body, "org_id", { max: 64, optional: true });
  const org = await c.env.DB.prepare(
    wanted
      ? "SELECT o.id, o.name, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ? AND o.id = ?"
      : "SELECT o.id, o.name, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ? AND o.personal = 1",
  )
    .bind(...(wanted ? [p.userId, wanted] : [p.userId]))
    .first<{ id: string; name: string; role: string }>();
  if (!org || !canManage(org.role))
    throw new ApiError(403, "forbidden", "You can't add machines to that organisation.");

  const machineId = newId("mch");
  const asked = str(body, "name", { max: 400, optional: true });
  const name = asked ? machineName(asked) : pair.name;
  const t = now();
  // The machine's owner now has PAIR_TTL to confirm who claimed it, on the machine.
  const claimed = await c.env.DB.prepare(
    "UPDATE pair_codes SET machine_id = ?, claimed_by = ?, expires_at = ? WHERE pair_id = ? AND machine_id IS NULL",
  )
    .bind(machineId, p.userId, t + PAIR_TTL, pair.pair_id)
    .run();
  if (claimed.meta.changes !== 1) throw await invalid();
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
    machineId,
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
      org_name: org.name,
    }),
  );
});

/** A pairing row, checked against the engine's signature over `message`. */
async function signedPair(
  c: Context<AppEnv>,
  body: Record<string, unknown>,
  message: (pairId: string, ts: number) => string,
) {
  const pairId = reqStr(body, "pair_id", 64);
  const ts = body.ts;
  const sig = reqStr(body, "sig", 200);
  if (typeof ts !== "number" || !Number.isSafeInteger(ts))
    throw new ApiError(400, "bad_request", '"ts" must be an integer.');
  const t = now();
  const pair = await c.env.DB.prepare(
    `SELECT p.machine_public_key, p.expires_at, p.last_polled_at, p.machine_id,
            u.id AS user_id, u.name AS user_name, u.email AS user_email
     FROM pair_codes p LEFT JOIN users u ON u.id = p.claimed_by WHERE p.pair_id = ?`,
  )
    .bind(pairId)
    .first<{
      machine_public_key: string;
      expires_at: number;
      last_polled_at: number | null;
      machine_id: string | null;
      user_id: string | null;
      user_name: string | null;
      user_email: string | null;
    }>();
  if (!pair || pair.expires_at <= t) {
    if (pair) await dropPair(c, pairId, pair.machine_id);
    throw new ApiError(400, "expired_token", "The code expired. Run raptr link again.");
  }
  if (
    Math.abs(t - ts) > SIGNATURE_WINDOW ||
    !(await verifyText(pair.machine_public_key, message(pairId, ts), sig))
  ) {
    throw new ApiError(
      401,
      "bad_signature",
      "The machine's signature didn't check out (is its clock right?).",
    );
  }
  return { pairId, t, pair };
}

/** Forgets a pairing; a machine claimed but never confirmed leaves the account. */
async function dropPair(c: Context<AppEnv>, pairId: string, machineId: string | null) {
  await c.env.DB.prepare("DELETE FROM pair_codes WHERE pair_id = ?").bind(pairId).run();
  if (machineId)
    await c.env.DB.prepare(
      "UPDATE machines SET unlinked_at = COALESCE(unlinked_at, ?) WHERE id = ?",
    )
      .bind(now(), machineId)
      .run();
}

machineRoutes.post("/pair/poll", async (c) => {
  await rateLimit(c.env, LIMITS.pairPoll, ipBucket(clientIp(c)));
  const body = await readBody(c);
  const { pairId, t, pair } = await signedPair(c, body, pairPollMessage);
  const tooSoon = pair.last_polled_at !== null && t - pair.last_polled_at < PAIR_INTERVAL - 1;
  await c.env.DB.prepare("UPDATE pair_codes SET last_polled_at = ? WHERE pair_id = ?")
    .bind(t, pairId)
    .run();
  if (!pair.machine_id) {
    if (tooSoon) throw new ApiError(400, "slow_down", "Polling too fast.");
    throw new ApiError(400, "authorization_pending", "Waiting for someone to enter the code.");
  }
  // Claimed: who claimed it, for the machine's owner to confirm (pair/confirm). The row
  // stays until then, so polling again gives the same answer.
  const machine = await c.env.DB.prepare("SELECT org_id FROM machines WHERE id = ?")
    .bind(pair.machine_id)
    .first<{ org_id: string }>();
  const key = await signingKey(c.env);
  return c.json({
    machine_id: pair.machine_id,
    org_id: machine?.org_id,
    cloud_public_key: key.x,
    cloud_url: c.env.CLOUD_URL,
    account: { id: pair.user_id, name: pair.user_name ?? "", email: pair.user_email },
  });
});

/** The machine's owner confirms (or declines) the account that claimed its code. */
machineRoutes.post("/pair/confirm", async (c) => {
  await rateLimit(c.env, LIMITS.pairPoll, ipBucket(clientIp(c)));
  const body = await readBody(c);
  if (typeof body.accept !== "boolean")
    throw new ApiError(400, "bad_request", '"accept" must be true or false.');
  const accept = body.accept;
  const { pairId, pair } = await signedPair(c, body, (id, ts) =>
    pairConfirmMessage(id, ts, accept),
  );
  if (!pair.machine_id)
    throw new ApiError(400, "authorization_pending", "Nobody has claimed the code yet.");
  const machine = await c.env.DB.prepare("SELECT org_id FROM machines WHERE id = ?")
    .bind(pair.machine_id)
    .first<{ org_id: string }>();
  if (accept) {
    await c.env.DB.prepare("DELETE FROM pair_codes WHERE pair_id = ?").bind(pairId).run();
  } else {
    await dropPair(c, pairId, pair.machine_id);
  }
  await audit(c, {
    action: accept ? "machine_confirmed" : "machine_declined",
    userId: pair.user_id,
    orgId: machine?.org_id ?? null,
    machineId: pair.machine_id,
  });
  return c.json({ ok: true, accepted: accept });
});

// --- Machines --------------------------------------------------------------------------------

machineRoutes.get("/machines", requireAuthOrToken, async (c) => {
  const p = c.get("principal");
  const rows = await c.env.DB.prepare(`${machinesQuery(p, GUEST_FILTER)} ORDER BY m.created_at`)
    .bind(p.userId)
    .all<MachineRow>();
  return c.json(rows.results.map(machineJson));
});

machineRoutes.patch("/machines/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p);
  if (!canManage(m.role)) throw new ApiError(403, "forbidden", "You can't rename this machine.");
  const body = await readBody(c);
  const name = machineName(reqStr(body, "name", 400));
  await c.env.DB.prepare("UPDATE machines SET name = ? WHERE id = ?").bind(name, m.id).run();
  return c.json(machineJson({ ...m, name }));
});

machineRoutes.delete("/machines/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p);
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
    machineId: m.id,
  });
  return c.json({ ok: true });
});

machineRoutes.post("/machines/:id/token", requireAuthOrToken, async (c) => {
  // Issued as of when the request came in, before the caller, their role and grants were
  // read: a change (or revocation) that lands while this runs revokes with an `at` at or
  // after this `iat`, so the engine refuses a token made from what was there before (it
  // refuses `iat <= at`).
  const iat = c.get("t0") ?? now();
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p);
  // An API token is its own device: the token's name and key, the service account's name.
  const row = await c.env.DB.prepare(
    p.service
      ? "SELECT t.name AS dn, t.public_key, t.key_id, s.name FROM api_tokens t JOIN service_accounts s ON s.id = t.service_account_id WHERE t.id = ?"
      : "SELECT d.name AS dn, d.public_key, d.key_id, u.name FROM devices d JOIN users u ON u.id = d.user_id WHERE d.id = ?",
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
  const grants = await c.env.DB.prepare(
    "SELECT target, permissions FROM grants WHERE org_id = ? AND user_id = ? AND machine_id = ?",
  )
    .bind(m.org_id, p.userId, m.id)
    .all<GrantRow>();
  const perms = computePerms(m.role, grants.results);
  if (!perms)
    throw new ApiError(403, "forbidden", "You don't have any access to this machine yet.");
  const key = await signingKey(c.env);
  const claims: LinkClaims = {
    iss: c.env.CLOUD_URL,
    aud: m.id,
    sub: p.userId,
    org: m.org_id,
    dev: p.deviceId,
    dk: { kid: row.key_id, pub: row.public_key },
    perms,
    iat,
    exp: iat + MAX_LIFETIME,
    jti: newId("tok"),
    name: row.name,
    dn: row.dn,
    role: m.role,
  };
  return c.json({
    token: await signJws(key.privateKey, LINK_TYP, claims),
    expires_at: claims.exp,
    expires_in: MAX_LIFETIME,
  });
});

machineRoutes.post("/machines/:id/ticket", requireAuthOrToken, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p);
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

/** Moves a machine to another org. Owners of both only. Its grants go (they named the old
 *  org's people), and everyone of the old org loses their sessions on it at once. */
machineRoutes.post("/machines/:id/transfer", requireAuth, async (c) => {
  const p = c.get("principal");
  const m = await machineFor(c, c.req.param("id"), p);
  const body = await readBody(c);
  const to = reqStr(body, "org", 64);
  const toRole = await c.env.DB.prepare(
    "SELECT o.name, om.role FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE o.id = ? AND om.user_id = ?",
  )
    .bind(to, p.userId)
    .first<{ name: string; role: string }>();
  if (!toRole) throw new ApiError(404, "not_found", "No such organisation.");
  if (m.role !== "owner" || toRole.role !== "owner")
    throw new ApiError(
      403,
      "forbidden",
      "Only someone who owns both organisations can move a machine between them.",
    );
  if (to === m.org_id) return c.json(machineJson(m));
  const [members, services] = await Promise.all([
    c.env.DB.prepare("SELECT user_id FROM org_members WHERE org_id = ?")
      .bind(m.org_id)
      .all<{ user_id: string }>(),
    c.env.DB.prepare("SELECT id FROM service_accounts WHERE org_id = ?")
      .bind(m.org_id)
      .all<{ id: string }>(),
  ]);
  const db = c.env.DB;
  const entry = {
    action: "machine_transferred",
    userId: p.userId,
    deviceId: p.deviceId,
    machineId: m.id,
  };
  await db.batch([
    db.prepare("UPDATE machines SET org_id = ? WHERE id = ?").bind(to, m.id),
    db.prepare("DELETE FROM grants WHERE machine_id = ?").bind(m.id),
    // Both orgs' logs show it.
    auditStatement(c, { ...entry, orgId: m.org_id, detail: `To ${toRole.name} (${to})` }),
    auditStatement(c, { ...entry, orgId: to, detail: `From ${m.org_name} (${m.org_id})` }),
  ]);
  await revokeUser(
    c,
    [m.id],
    [...members.results.map((r) => r.user_id), ...services.results.map((r) => r.id)],
  );
  return c.json(machineJson({ ...m, org_id: to, org_name: toRole.name, role: toRole.role }));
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
    principal = await ticketPrincipal(c, v.claims.sub, v.claims.dev);
    if (!principal) throw new ApiError(401, "unauthorized", "That device was signed out.");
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
  const m = await machineFor(c, machineId, principal);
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
  const res = await relay(c, machineId).fetch("https://relay/client", { headers });
  if (res.status === 101) {
    await audit(c, {
      action: "session_opened",
      userId: principal.userId,
      orgId: m.org_id,
      deviceId: principal.deviceId,
      machineId,
    });
  }
  return res;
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
      "x-raptr-ip": ipBucket(clientIp(c)),
    },
  });
});
