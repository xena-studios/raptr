// Service accounts and their API tokens, for CI, scripts and AI tools (`raptr mcp --cloud`).
// A token is `rat_<id>.<secret>.<key>`: Cloud keeps a SHA-256 of the secret and the public
// half of the P-256 key, which is registered as the token's device key for E2E. The client
// makes that key and sends only the public half; it appends `.<key>` itself.

import { type Context, Hono } from "hono";
import { requireAuth } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import { checkName } from "../profile.ts";
import { orgMachines, requireManager, revokeDeviceOn } from "../teams.ts";
import {
  ApiError,
  auditStatement,
  hashSecret,
  newId,
  newSecret,
  now,
  readBody,
  reqStr,
  str,
} from "../util.ts";
import { checkDeviceKey } from "./devices.ts";

const SERVICE_ROLES = ["admin", "operator", "viewer", "guest"];

/** A new token expires after this many days unless its maker asks for another number of
 *  days, or for none (`expires_in_days: null`). */
export const TOKEN_DEFAULT_DAYS = 90;

export const tokenRoutes = new Hono<AppEnv>();

interface TokenRow {
  id: string;
  service_account_id: string;
  name: string;
  created_by: string | null;
  created_by_name: string | null;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
}

/** A token as listed: who made it (`created_by`, a user id, and their name; null for a
 *  token made before Cloud kept that, or whose maker deleted their account). */
const tokenJson = (t: TokenRow) => ({
  id: t.id,
  name: t.name,
  created_by: t.created_by,
  created_by_name: t.created_by_name,
  created_at: t.created_at,
  last_used_at: t.last_used_at,
  expires_at: t.expires_at,
});

tokenRoutes.get("/orgs/:id/service-accounts", requireAuth, async (c) => {
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const db = c.env.DB;
  const [accounts, tokens] = await Promise.all([
    db
      .prepare(
        `SELECT s.id, s.name, s.role, u.name AS created_by_name, s.created_at
         FROM service_accounts s LEFT JOIN users u ON u.id = s.created_by
         WHERE s.org_id = ? ORDER BY s.created_at, s.rowid`,
      )
      .bind(orgId)
      .all<{
        id: string;
        name: string;
        role: string;
        created_by_name: string | null;
        created_at: number;
      }>(),
    db
      .prepare(
        `SELECT t.id, t.service_account_id, t.name, u.id AS created_by, u.name AS created_by_name,
           t.created_at, t.last_used_at, t.expires_at
         FROM api_tokens t JOIN service_accounts s ON s.id = t.service_account_id
         LEFT JOIN users u ON u.id = t.created_by
         WHERE s.org_id = ? AND t.revoked_at IS NULL
         ORDER BY t.created_at`,
      )
      .bind(orgId)
      .all<TokenRow>(),
  ]);
  return c.json(
    accounts.results.map((a) => ({
      ...a,
      tokens: tokens.results.filter((t) => t.service_account_id === a.id).map(tokenJson),
    })),
  );
});

tokenRoutes.post("/orgs/:id/service-accounts", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const body = await readBody(c);
  const name = checkName(reqStr(body, "name", 400), "A service account's name", 100);
  const role = body.role;
  if (typeof role !== "string" || !SERVICE_ROLES.includes(role))
    throw new ApiError(400, "bad_request", '"role" must be admin, operator, viewer or guest.');
  const id = newId("sva");
  const t = now();
  const me = await c.env.DB.prepare("SELECT name FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ name: string }>();
  await c.env.DB.batch([
    c.env.DB.prepare(
      "INSERT INTO service_accounts (id, org_id, name, role, created_by, created_at) VALUES (?, ?, ?, ?, ?, ?)",
    ).bind(id, orgId, name, role, p.userId, t),
    auditStatement(c, {
      action: "service_account_created",
      userId: p.userId,
      orgId,
      deviceId: p.deviceId,
      target: id,
      detail: `${name} (${role})`,
    }),
  ]);
  return c.json({
    id,
    name,
    role,
    created_by_name: me?.name ?? null,
    created_at: t,
    tokens: [],
  });
});

/** A service account in an org the caller manages; 404 if they can't see it. */
async function accountFor(c: Context<AppEnv>, id: string) {
  const sa = await c.env.DB.prepare(
    "SELECT id, org_id, name, role FROM service_accounts WHERE id = ?",
  )
    .bind(id)
    .first<{ id: string; org_id: string; name: string; role: string }>();
  if (!sa) throw new ApiError(404, "not_found", "No such service account.");
  try {
    await requireManager(c, sa.org_id);
  } catch (e) {
    // Not a member of its org: it doesn't exist as far as they know.
    if (e instanceof ApiError && e.status === 404)
      throw new ApiError(404, "not_found", "No such service account.");
    throw e;
  }
  return sa;
}

tokenRoutes.delete("/service-accounts/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const sa = await accountFor(c, c.req.param("id"));
  const db = c.env.DB;
  const tokens = await db
    .prepare("SELECT id FROM api_tokens WHERE service_account_id = ? AND revoked_at IS NULL")
    .bind(sa.id)
    .all<{ id: string }>();
  await db.batch([
    db.prepare("DELETE FROM grants WHERE org_id = ? AND user_id = ?").bind(sa.org_id, sa.id),
    // Its tokens go with it (ON DELETE CASCADE).
    db.prepare("DELETE FROM service_accounts WHERE id = ?").bind(sa.id),
    auditStatement(c, {
      action: "service_account_deleted",
      userId: p.userId,
      orgId: sa.org_id,
      deviceId: p.deviceId,
      target: sa.id,
      detail: sa.name,
    }),
  ]);
  const machines = await orgMachines(c, sa.org_id);
  for (const t of tokens.results) await revokeDeviceOn(c, machines, t.id);
  return c.json({ ok: true });
});

tokenRoutes.post("/service-accounts/:id/tokens", requireAuth, async (c) => {
  const p = c.get("principal");
  const sa = await accountFor(c, c.req.param("id"));
  const body = await readBody(c);
  const asked = str(body, "name", { max: 400, optional: true });
  const name = asked === undefined ? "API token" : checkName(asked, "A token's name", 100);
  // Left out: TOKEN_DEFAULT_DAYS. null: it never expires (the maker chose that).
  const days = body.expires_in_days === undefined ? TOKEN_DEFAULT_DAYS : body.expires_in_days;
  if (
    days !== null &&
    (typeof days !== "number" || !Number.isInteger(days) || days < 1 || days > 3650)
  )
    throw new ApiError(
      400,
      "bad_request",
      '"expires_in_days" must be a whole number from 1 to 3650, or null for never.',
    );
  // The E2E key is made by the client: Cloud only ever sees its public half.
  const key = await checkDeviceKey(reqStr(body, "public_key", 200));
  const t = now();
  const expiresAt = typeof days === "number" ? t + days * 86400 : null;
  const id = newId("apt");
  const secret = newSecret();
  await c.env.DB.batch([
    c.env.DB.prepare(
      `INSERT INTO api_tokens (id, service_account_id, name, secret_hash, public_key, key_id, created_by, created_at, expires_at)
       VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
    ).bind(
      id,
      sa.id,
      name,
      await hashSecret(secret),
      key.publicKey,
      key.keyId,
      p.userId,
      t,
      expiresAt,
    ),
    auditStatement(c, {
      action: "api_token_created",
      userId: p.userId,
      orgId: sa.org_id,
      deviceId: p.deviceId,
      target: id,
      detail: `${name} for ${sa.name}`,
    }),
  ]);
  const me = await c.env.DB.prepare("SELECT name FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ name: string }>();
  return c.json({
    id,
    name,
    token: `rat_${id}.${secret}`,
    created_by: p.userId,
    created_by_name: me?.name ?? null,
    created_at: t,
    expires_at: expiresAt,
  });
});

tokenRoutes.delete("/api-tokens/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const row = await c.env.DB.prepare(
    "SELECT t.id, t.name, t.service_account_id FROM api_tokens t WHERE t.id = ? AND t.revoked_at IS NULL",
  )
    .bind(c.req.param("id"))
    .first<{ id: string; name: string; service_account_id: string }>();
  if (!row) throw new ApiError(404, "not_found", "No such API token.");
  const sa = await accountFor(c, row.service_account_id);
  await c.env.DB.batch([
    c.env.DB.prepare("UPDATE api_tokens SET revoked_at = ? WHERE id = ?").bind(now(), row.id),
    auditStatement(c, {
      action: "api_token_revoked",
      userId: p.userId,
      orgId: sa.org_id,
      deviceId: p.deviceId,
      target: row.id,
      detail: `${row.name} for ${sa.name}`,
    }),
  ]);
  await revokeDeviceOn(c, await orgMachines(c, sa.org_id), row.id);
  return c.json({ ok: true });
});
