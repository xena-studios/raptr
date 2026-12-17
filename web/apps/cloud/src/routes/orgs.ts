// Organisations: the org list, members and their roles, grants, and the audit log.
// Owners and admins manage; only owners delete an org and make, demote or remove owners;
// an org always keeps an owner. docs/link-protocol.md, "Teams", is the contract.

import { type Context, Hono } from "hono";
import { requireAuth } from "../auth.ts";
import type { AppEnv } from "../env.ts";
import { avatarUrl, checkName } from "../profile.ts";
import {
  canManage,
  dropInvitesBy,
  grantsText,
  isRole,
  orgMachines,
  type Role,
  readGrants,
  requireManager,
  revokeTokensMadeBy,
  revokeUser,
  roleIn,
} from "../teams.ts";
import { ApiError, auditStatement, newId, now, readBody, reqStr } from "../util.ts";

/** The audit log keeps 90 days. */
export const AUDIT_DAYS = 90;

export const orgRoutes = new Hono<AppEnv>();

interface OrgRow {
  id: string;
  name: string;
  personal: number;
  created_at: number;
  role: string;
  members: number;
  machines: number;
  invites: number;
}

function orgJson(o: OrgRow) {
  return {
    id: o.id,
    name: o.name,
    personal: o.personal === 1,
    role: o.role,
    created_at: o.created_at,
    members: o.members,
    machines: o.machines,
    invites: canManage(o.role) ? o.invites : 0,
  };
}

/** The caller's orgs with counts; a guest counts only the machines they hold grants on. */
const ORGS_SQL = `SELECT o.id, o.name, o.personal, o.created_at, om.role,
    (SELECT COUNT(*) FROM org_members WHERE org_id = o.id) AS members,
    CASE WHEN om.role = 'guest'
      THEN (SELECT COUNT(DISTINCT g.machine_id) FROM grants g JOIN machines m ON m.id = g.machine_id
            WHERE g.org_id = o.id AND g.user_id = om.user_id AND m.unlinked_at IS NULL)
      ELSE (SELECT COUNT(*) FROM machines WHERE org_id = o.id AND unlinked_at IS NULL) END AS machines,
    (SELECT COUNT(*) FROM invites WHERE org_id = o.id AND expires_at > ?) AS invites
  FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ?`;

async function orgFor(c: Context<AppEnv>, orgId: string): Promise<OrgRow> {
  const row = await c.env.DB.prepare(`${ORGS_SQL} AND o.id = ?`)
    .bind(now(), c.get("principal").userId, orgId)
    .first<OrgRow>();
  if (!row) throw new ApiError(404, "not_found", "No such organisation.");
  return row;
}

/** An org's name: the rules of a display name (visible, no control or invisible
 *  characters, not a web address), up to 100 characters. It reaches emails and invites. */
function orgName(body: Record<string, unknown>): string {
  return checkName(reqStr(body, "name", 400), "An organisation's name", 100);
}

// --- Orgs ------------------------------------------------------------------------------------

orgRoutes.get("/orgs", requireAuth, async (c) => {
  const rows = await c.env.DB.prepare(`${ORGS_SQL} ORDER BY o.personal DESC, o.created_at`)
    .bind(now(), c.get("principal").userId)
    .all<OrgRow>();
  return c.json(rows.results.map(orgJson));
});

orgRoutes.post("/orgs", requireAuth, async (c) => {
  const p = c.get("principal");
  const name = orgName(await readBody(c));
  const id = newId("org");
  const t = now();
  const db = c.env.DB;
  await db.batch([
    db
      .prepare("INSERT INTO orgs (id, name, personal, created_at) VALUES (?, ?, 0, ?)")
      .bind(id, name, t),
    db
      .prepare(
        "INSERT INTO org_members (org_id, user_id, role, created_at) VALUES (?, ?, 'owner', ?)",
      )
      .bind(id, p.userId, t),
    auditStatement(c, {
      action: "org_created",
      userId: p.userId,
      orgId: id,
      deviceId: p.deviceId,
      detail: name,
    }),
  ]);
  return c.json(
    orgJson({
      id,
      name,
      personal: 0,
      created_at: t,
      role: "owner",
      members: 1,
      machines: 0,
      invites: 0,
    }),
  );
});

orgRoutes.patch("/orgs/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const org = await orgFor(c, c.req.param("id"));
  await requireManager(c, org.id);
  const name = orgName(await readBody(c));
  await c.env.DB.batch([
    c.env.DB.prepare("UPDATE orgs SET name = ? WHERE id = ?").bind(name, org.id),
    auditStatement(c, {
      action: "org_renamed",
      userId: p.userId,
      orgId: org.id,
      deviceId: p.deviceId,
      detail: `${org.name} → ${name}`,
    }),
  ]);
  return c.json(orgJson({ ...org, name }));
});

orgRoutes.delete("/orgs/:id", requireAuth, async (c) => {
  const p = c.get("principal");
  const org = await orgFor(c, c.req.param("id"));
  if (org.role !== "owner")
    throw new ApiError(403, "forbidden", "Only an owner can delete the organisation.");
  if (org.personal)
    throw new ApiError(403, "forbidden", "Your personal organisation can't be deleted.");
  if (org.machines > 0)
    throw new ApiError(
      409,
      "org_not_empty",
      "Move or unlink this organisation's machines before deleting it.",
    );
  const db = c.env.DB;
  await db.batch([
    // Unlinked machines keep their tombstone (org_id goes null), so a returning engine
    // still hears it was unlinked.
    // Members, invites, grants, service accounts and their tokens go with it.
    db.prepare("DELETE FROM orgs WHERE id = ?").bind(org.id),
    auditStatement(c, {
      action: "org_deleted",
      userId: p.userId,
      orgId: org.id,
      deviceId: p.deviceId,
      detail: org.name,
    }),
  ]);
  return c.json({ ok: true });
});

// --- Members ---------------------------------------------------------------------------------

interface MemberRow {
  user_id: string;
  name: string;
  email: string | null;
  role: Role;
  created_at: number;
  avatar_hash: string | null;
}

const MEMBER_SQL = `SELECT om.user_id, u.name, u.email, om.role, om.created_at, a.hash AS avatar_hash
  FROM org_members om JOIN users u ON u.id = om.user_id
  LEFT JOIN user_avatars a ON a.user_id = om.user_id WHERE om.org_id = ?`;

const memberJson = (c: Context<AppEnv>, m: MemberRow, you: string) => ({
  user_id: m.user_id,
  name: m.name,
  email: m.email,
  avatar_url: avatarUrl(c.env, m.user_id, m.avatar_hash),
  role: m.role,
  created_at: m.created_at,
  you: m.user_id === you,
});

orgRoutes.get("/orgs/:id/members", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  const callerRole = await roleIn(c, orgId, p.userId);
  // Join order; rowid breaks ties within a second.
  const rows = await c.env.DB.prepare(`${MEMBER_SQL} ORDER BY om.created_at, om.rowid`)
    .bind(orgId)
    .all<MemberRow>();
  // Emails are for the people who manage the org.
  const emails = canManage(callerRole);
  return c.json(
    rows.results.map((m) => memberJson(c, { ...m, email: emails ? m.email : null }, p.userId)),
  );
});

async function memberOf(c: Context<AppEnv>, orgId: string, userId: string): Promise<MemberRow> {
  const m = await c.env.DB.prepare(`${MEMBER_SQL} AND om.user_id = ?`)
    .bind(orgId, userId)
    .first<MemberRow>();
  if (!m) throw new ApiError(404, "not_found", "No such member.");
  return m;
}

const lastOwner = () =>
  new ApiError(
    409,
    "last_owner",
    "An organisation needs at least one owner. Make someone else owner first.",
  );

/** Only owners make owners; a personal org has just its own owner. */
export async function checkCanGiveRole(
  c: Context<AppEnv>,
  orgId: string,
  callerRole: Role,
  role: Role,
): Promise<void> {
  if (role !== "owner") return;
  if (callerRole !== "owner")
    throw new ApiError(403, "forbidden", "Only an owner can make someone an owner.");
  const org = await c.env.DB.prepare("SELECT personal FROM orgs WHERE id = ?")
    .bind(orgId)
    .first<{ personal: number }>();
  if (org?.personal)
    throw new ApiError(
      403,
      "forbidden",
      "A personal organisation has one owner. Create an organisation to share ownership.",
    );
}

orgRoutes.patch("/orgs/:id/members/:user", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  const callerRole = await requireManager(c, orgId);
  const target = await memberOf(c, orgId, c.req.param("user"));
  const role = (await readBody(c)).role;
  if (!isRole(role))
    throw new ApiError(
      400,
      "bad_request",
      '"role" must be owner, admin, operator, viewer or guest.',
    );
  if (target.role === "owner" && callerRole !== "owner")
    throw new ApiError(403, "forbidden", "Only an owner can change an owner's role.");
  await checkCanGiveRole(c, orgId, callerRole, role);
  if (role === target.role) return c.json(memberJson(c, target, p.userId));
  // In one statement, so two demotions at once can't leave the org without an owner.
  const r = await c.env.DB.prepare(
    `UPDATE org_members SET role = ? WHERE org_id = ? AND user_id = ? AND (role != 'owner' OR
       (SELECT COUNT(*) FROM org_members WHERE org_id = ? AND role = 'owner') > 1)`,
  )
    .bind(role, orgId, target.user_id, orgId)
    .run();
  if (r.meta.changes !== 1) throw lastOwner();
  await c.env.DB.batch([
    ...dropInvitesBy(c, orgId, target.user_id, role),
    auditStatement(c, {
      action: "member_role_changed",
      userId: p.userId,
      orgId,
      deviceId: p.deviceId,
      target: target.user_id,
      detail: `${target.name}: ${target.role} → ${role}`,
    }),
  ]);
  await revokeUser(c, await orgMachines(c, orgId), [target.user_id]);
  // Below admin, they can't manage tokens any more: the ones they made stop working.
  if (!canManage(role)) await revokeTokensMadeBy(c, target.user_id, orgId);
  return c.json(memberJson(c, { ...target, role }, p.userId));
});

/** Removes a member, or leaves (any member may remove themselves). */
orgRoutes.delete("/orgs/:id/members/:user", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  const callerRole = await roleIn(c, orgId, p.userId);
  const target = await memberOf(c, orgId, c.req.param("user"));
  const self = target.user_id === p.userId;
  if (!self) {
    if (!canManage(callerRole))
      throw new ApiError(
        403,
        "forbidden",
        "Only the organisation's owners and admins can remove people.",
      );
    if (target.role === "owner" && callerRole !== "owner")
      throw new ApiError(403, "forbidden", "Only an owner can remove an owner.");
  }
  const db = c.env.DB;
  const r = await db
    .prepare(
      `DELETE FROM org_members WHERE org_id = ? AND user_id = ? AND (role != 'owner' OR
         (SELECT COUNT(*) FROM org_members WHERE org_id = ? AND role = 'owner') > 1)`,
    )
    .bind(orgId, target.user_id, orgId)
    .run();
  if (r.meta.changes !== 1) throw lastOwner();
  await db.batch([
    db.prepare("DELETE FROM grants WHERE org_id = ? AND user_id = ?").bind(orgId, target.user_id),
    ...dropInvitesBy(c, orgId, target.user_id, null),
    auditStatement(c, {
      action: self ? "member_left" : "member_removed",
      userId: p.userId,
      orgId,
      deviceId: p.deviceId,
      target: target.user_id,
      detail: `${target.name} (${target.role})`,
    }),
  ]);
  await revokeUser(c, await orgMachines(c, orgId), [target.user_id]);
  // The API tokens they made go with them.
  await revokeTokensMadeBy(c, target.user_id, orgId);
  return c.json({ ok: true });
});

// --- Grants ----------------------------------------------------------------------------------

interface GrantDbRow {
  user_id: string;
  machine_id: string;
  target: string;
  permissions: string;
}

const grantJson = (g: GrantDbRow) => ({
  user_id: g.user_id,
  machine_id: g.machine_id,
  target: g.target,
  permissions: JSON.parse(g.permissions) as string[],
});

orgRoutes.get("/orgs/:id/grants", requireAuth, async (c) => {
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const rows = await c.env.DB.prepare(
    "SELECT user_id, machine_id, target, permissions FROM grants WHERE org_id = ? ORDER BY user_id, machine_id, target",
  )
    .bind(orgId)
    .all<GrantDbRow>();
  return c.json(rows.results.map(grantJson));
});

/** Replaces one person's (or service account's) grants on one machine. */
orgRoutes.put("/orgs/:id/grants", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  const callerRole = await requireManager(c, orgId);
  const body = await readBody(c);
  const subject = reqStr(body, "user_id", 64);
  const machineId = reqStr(body, "machine_id", 64);
  const grants = readGrants(body.grants);
  const db = c.env.DB;
  const [member, service, machine] = await Promise.all([
    db
      .prepare("SELECT role FROM org_members WHERE org_id = ? AND user_id = ?")
      .bind(orgId, subject)
      .first<{ role: Role }>(),
    db
      .prepare("SELECT role FROM service_accounts WHERE org_id = ? AND id = ?")
      .bind(orgId, subject)
      .first<{ role: Role }>(),
    db
      .prepare("SELECT id FROM machines WHERE id = ? AND org_id = ? AND unlinked_at IS NULL")
      .bind(machineId, orgId)
      .first(),
  ]);
  if (!member && !service) throw new ApiError(404, "not_found", "No such member.");
  if (!machine) throw new ApiError(404, "not_found", "No such machine.");
  if (member?.role === "owner" && callerRole !== "owner")
    throw new ApiError(403, "forbidden", "Only an owner can change an owner's access.");
  await db.batch([
    db
      .prepare("DELETE FROM grants WHERE org_id = ? AND user_id = ? AND machine_id = ?")
      .bind(orgId, subject, machineId),
    ...grants.map((g) =>
      db
        .prepare(
          "INSERT INTO grants (org_id, user_id, machine_id, target, permissions) VALUES (?, ?, ?, ?, ?)",
        )
        .bind(orgId, subject, machineId, g.target, JSON.stringify(g.permissions)),
    ),
    auditStatement(c, {
      action: "grants_changed",
      userId: p.userId,
      orgId,
      deviceId: p.deviceId,
      machineId,
      target: subject,
      detail: grantsText(grants),
    }),
  ]);
  await revokeUser(c, [machineId], [subject]);
  const rows = await db
    .prepare(
      "SELECT user_id, machine_id, target, permissions FROM grants WHERE org_id = ? AND user_id = ? ORDER BY machine_id, target",
    )
    .bind(orgId, subject)
    .all<GrantDbRow>();
  return c.json(rows.results.map(grantJson));
});

// --- Audit log -------------------------------------------------------------------------------

const AUDIT_COLUMNS = [
  "id",
  "at",
  "action",
  "user_id",
  "user_name",
  "device_id",
  "device_name",
  "machine_id",
  "target",
  "ip",
  "detail",
] as const;

/** One CSV field (RFC 4180), and never a formula when a spreadsheet opens it. */
export function csvField(v: unknown): string {
  let s = v === null || v === undefined ? "" : String(v);
  if (/^[=+\-@\t\r]/.test(s)) s = `'${s}`;
  return /[",\r\n]/.test(s) ? `"${s.replaceAll('"', '""')}"` : s;
}

orgRoutes.get("/orgs/:id/audit", requireAuth, async (c) => {
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const oldest = now() - AUDIT_DAYS * 86400;
  const since = Math.max(Number(c.req.query("since") ?? 0) || 0, oldest);
  const limit = Math.min(
    Math.max(Math.floor(Number(c.req.query("limit") ?? 1000)) || 1000, 1),
    10_000,
  );
  const format = c.req.query("format") ?? "json";
  if (format !== "json" && format !== "csv")
    throw new ApiError(400, "bad_request", '"format" must be json or csv.');
  // Names from people and devices, or from service accounts and their API tokens.
  const rows = await c.env.DB.prepare(
    `SELECT a.id, a.at, a.action, a.user_id, COALESCE(u.name, s.name) AS user_name,
            av.hash AS avatar_hash,
            a.device_id, COALESCE(d.name, t.name) AS device_name, a.machine_id, a.target, a.ip, a.detail
     FROM audit a
     LEFT JOIN users u ON u.id = a.user_id
     LEFT JOIN user_avatars av ON av.user_id = a.user_id
     LEFT JOIN service_accounts s ON s.id = a.user_id
     LEFT JOIN devices d ON d.id = a.device_id
     LEFT JOIN api_tokens t ON t.id = a.device_id
     WHERE a.org_id = ? AND a.at >= ? ORDER BY a.at DESC, a.id DESC LIMIT ?`,
  )
    .bind(orgId, since, limit)
    .all<Record<(typeof AUDIT_COLUMNS)[number] | "avatar_hash", unknown>>();
  if (format === "json")
    return c.json(
      rows.results.map(({ avatar_hash, ...r }) => ({
        ...r,
        user_avatar_url: avatarUrl(c.env, String(r.user_id), avatar_hash as string | null),
      })),
    );
  const lines = [
    AUDIT_COLUMNS.join(","),
    ...rows.results.map((r) => AUDIT_COLUMNS.map((k) => csvField(r[k])).join(",")),
  ];
  c.header("Content-Type", "text/csv; charset=utf-8");
  c.header("Content-Disposition", `attachment; filename="raptr-audit-${orgId}.csv"`);
  return c.body(`${lines.join("\r\n")}\r\n`);
});
