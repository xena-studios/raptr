// Teams: roles, grants and the permissions a link token carries (decision 0005; the
// contract is docs/link-protocol.md, "Teams"). Cloud computes `perms` from the caller's role
// plus their grants on the machine; the engine enforces it and evaluates groups itself.
import type { Context } from "hono";
import type { AppEnv, Principal } from "./env.ts";
import { ApiError, auditStatement, now } from "./util.ts";

export const ROLES = ["owner", "admin", "operator", "viewer", "guest"] as const;
export type Role = (typeof ROLES)[number];

/** 0005's fine permissions: what grants may give. Never `admin`. */
export const PERMISSIONS = [
  "status",
  "console.read",
  "console.send",
  "power",
  "kill",
  "files.read",
  "files.write",
  "backups",
  "backups.restore",
  "addons",
  "settings",
  "delete",
] as const;

/** What each role carries on every machine of its org, before grants. */
const ROLE_PERMS: Record<Role, string[]> = {
  owner: ["*"],
  admin: ["*"],
  operator: [
    "status",
    "console.read",
    "console.send",
    "power",
    "files.read",
    "files.write",
    "addons",
    "backups",
  ],
  viewer: ["status", "console.read"],
  guest: [],
};

export const isRole = (v: unknown): v is Role => ROLES.includes(v as Role);
export const canManage = (role: string): boolean => role === "owner" || role === "admin";

export interface TokenPerms {
  machine?: string[];
  servers?: Record<string, string[]>;
  groups?: Record<string, string[]>;
  protected: boolean;
}

export interface GrantRow {
  target: string;
  permissions: string;
}

/** A grant's target: the whole machine, one server, or one sidebar group. */
export function parseTarget(
  target: string,
): { kind: "machine" } | { kind: "servers" | "groups"; name: string } | null {
  if (target === "machine") return { kind: "machine" };
  const m = /^(server|group):(.{1,100})$/s.exec(target);
  if (!m) return null;
  return { kind: m[1] === "server" ? "servers" : "groups", name: m[2] as string };
}

/**
 * The token's `perms`: the role's machine permissions, then each grant added to `machine`,
 * `servers[id]` or `groups[name]`. Null when it grants nothing anywhere.
 */
export function computePerms(role: string, grants: GrantRow[]): TokenPerms | null {
  const base = isRole(role) ? ROLE_PERMS[role] : [];
  if (base.includes("*")) return { machine: ["*"], protected: true };
  const machine = new Set(base);
  const scoped: Record<"servers" | "groups", Record<string, Set<string>>> = {
    servers: {},
    groups: {},
  };
  for (const g of grants) {
    const target = parseTarget(g.target);
    if (!target) continue;
    const perms = (JSON.parse(g.permissions) as string[]).filter((p) =>
      PERMISSIONS.includes(p as (typeof PERMISSIONS)[number]),
    );
    if (target.kind === "machine") for (const p of perms) machine.add(p);
    else {
      const map = scoped[target.kind];
      const set = map[target.name] ?? new Set<string>();
      map[target.name] = set;
      for (const p of perms) set.add(p);
    }
  }
  const out: TokenPerms = { protected: false };
  if (machine.size) out.machine = [...machine];
  for (const kind of ["servers", "groups"] as const) {
    const entries = Object.entries(scoped[kind]).filter(([, set]) => set.size > 0);
    if (entries.length) out[kind] = Object.fromEntries(entries.map(([k, v]) => [k, [...v]]));
  }
  return out.machine || out.servers || out.groups ? out : null;
}

/** Checks a grants list from a request: `[{ target, permissions }]`, merged by target. */
export function readGrants(
  v: unknown,
  field = "grants",
): { target: string; permissions: string[] }[] {
  if (v === undefined || v === null) return [];
  if (!Array.isArray(v) || v.length > 100)
    throw new ApiError(400, "bad_request", `"${field}" must be a list of at most 100 grants.`);
  const merged = new Map<string, Set<string>>();
  for (const g of v) {
    const target = (g as { target?: unknown })?.target;
    const perms = (g as { permissions?: unknown })?.permissions;
    if (typeof target !== "string" || !parseTarget(target))
      throw new ApiError(
        400,
        "bad_request",
        'A grant\'s "target" must be "machine", "server:<id>" or "group:<name>".',
      );
    if (
      !Array.isArray(perms) ||
      !perms.every((p) => PERMISSIONS.includes(p as (typeof PERMISSIONS)[number]))
    )
      throw new ApiError(
        400,
        "bad_request",
        `A grant's "permissions" must come from: ${PERMISSIONS.join(", ")}.`,
      );
    const set = merged.get(target) ?? new Set();
    for (const p of perms as string[]) set.add(p);
    merged.set(target, set);
  }
  return [...merged]
    .filter(([, set]) => set.size > 0)
    .map(([target, set]) => ({ target, permissions: [...set] }));
}

/** A short text of grants for the audit log: "server:smp: power, console.read; machine: status". */
export function grantsText(grants: { target: string; permissions: string[] }[]): string {
  return grants.length
    ? grants.map((g) => `${g.target}: ${g.permissions.join(", ")}`).join("; ")
    : "none";
}

/** The caller's role in an org; 404 when they aren't in it (it isn't theirs to see). */
export async function roleIn(c: Context<AppEnv>, orgId: string, userId: string): Promise<Role> {
  const row = await c.env.DB.prepare(
    "SELECT role FROM org_members WHERE org_id = ? AND user_id = ?",
  )
    .bind(orgId, userId)
    .first<{ role: Role }>();
  if (!row) throw new ApiError(404, "not_found", "No such organisation.");
  return row.role;
}

/** Owner or admin of the org, else 403 (404 when not a member). */
export async function requireManager(c: Context<AppEnv>, orgId: string): Promise<Role> {
  const role = await roleIn(c, orgId, c.get("principal").userId);
  if (!canManage(role))
    throw new ApiError(403, "forbidden", "Only the organisation's owners and admins can do that.");
  return role;
}

/** The members table a principal's role comes from: people, or service accounts. */
export function membersOf(p: Principal): string {
  return p.service ? "(SELECT org_id, id AS user_id, role FROM service_accounts)" : "org_members";
}

/**
 * Deletes the pending invites a member made that their role no longer lets them make:
 * all of them when they leave or drop below admin, their owner invites when they stop
 * being an owner. `role` is their new role, or null when they're gone.
 */
export function dropInvitesBy(
  c: Context<AppEnv>,
  orgId: string,
  userId: string,
  role: Role | null,
): D1PreparedStatement[] {
  if (role === "owner") return [];
  const db = c.env.DB;
  if (role === "admin")
    return [
      db
        .prepare("DELETE FROM invites WHERE org_id = ? AND created_by = ? AND role = 'owner'")
        .bind(orgId, userId),
    ];
  return [
    db.prepare("DELETE FROM invites WHERE org_id = ? AND created_by = ?").bind(orgId, userId),
  ];
}

// --- Telling the relays -------------------------------------------------------------------

function relay(c: Context<AppEnv>, machineId: string) {
  return c.env.MACHINE.get(c.env.MACHINE.idFromName(machineId));
}

/** Linked machines of an org. */
export async function orgMachines(c: Context<AppEnv>, orgId: string): Promise<string[]> {
  const rows = await c.env.DB.prepare(
    "SELECT id FROM machines WHERE org_id = ? AND unlinked_at IS NULL",
  )
    .bind(orgId)
    .all<{ id: string }>();
  return rows.results.map((r) => r.id);
}

/**
 * Closes a user's (or service account's) live sessions on these machines at once, and
 * tells each engine to refuse their tokens made at or before now (Cloud's clock; the relay
 * replays it to an engine that's offline, for 10 minutes). Their clients reconnect with a fresh
 * token, so a new role or new grants apply right away.
 */
export async function revokeUser(
  c: Context<AppEnv>,
  machineIds: string[],
  userIds: string[],
): Promise<void> {
  if (!userIds.length) return;
  const at = now();
  await Promise.all(
    machineIds.map((id) =>
      relay(c, id).fetch("https://relay/revoke-user", {
        method: "POST",
        body: JSON.stringify({ users: userIds, at }),
      }),
    ),
  );
}

/** Revokes a device or API token on these machines (relay closes, engine refuses). */
export async function revokeDeviceOn(
  c: Context<AppEnv>,
  machineIds: string[],
  deviceId: string,
): Promise<void> {
  const at = now();
  await Promise.all(
    machineIds.map((id) =>
      relay(c, id).fetch("https://relay/revoke", {
        method: "POST",
        body: JSON.stringify({ device: deviceId, at }),
      }),
    ),
  );
}

export interface MadeToken {
  id: string;
  name: string;
  org_id: string;
  account: string;
}

/** The live API tokens `maker` made (in `orgId`, else anywhere). Tokens from before Cloud
 *  kept who made each count as their service account's maker's. */
export async function tokensMadeBy(
  c: Context<AppEnv>,
  maker: string,
  orgId?: string,
): Promise<MadeToken[]> {
  const rows = await c.env.DB.prepare(
    `SELECT t.id, t.name, s.org_id, s.name AS account FROM api_tokens t
     JOIN service_accounts s ON s.id = t.service_account_id
     WHERE t.revoked_at IS NULL AND (t.created_by = ?1 OR (t.created_by IS NULL AND s.created_by = ?1))
     ${orgId ? "AND s.org_id = ?2" : ""}`,
  )
    .bind(...(orgId ? [maker, orgId] : [maker]))
    .all<MadeToken>();
  return rows.results;
}

/** Revoking these tokens, audited: statements to batch with the change that causes it. */
export function revokeTokenStatements(
  c: Context<AppEnv>,
  tokens: MadeToken[],
): D1PreparedStatement[] {
  const db = c.env.DB;
  const p = c.get("principal");
  const t = now();
  return tokens.flatMap((k) => [
    db
      .prepare("UPDATE api_tokens SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
      .bind(t, k.id),
    auditStatement(c, {
      action: "api_token_revoked",
      userId: p.userId,
      orgId: k.org_id,
      deviceId: p.deviceId,
      target: k.id,
      detail: `${k.name} for ${k.account}: its maker can no longer manage tokens`,
    }),
  ]);
}

/** Tells every machine of each token's org that it's revoked. */
export async function tokensRevokedOnMachines(
  c: Context<AppEnv>,
  tokens: MadeToken[],
): Promise<void> {
  const machines = new Map<string, string[]>();
  for (const k of tokens) {
    const ids = machines.get(k.org_id) ?? (await orgMachines(c, k.org_id));
    machines.set(k.org_id, ids);
    await revokeDeviceOn(c, ids, k.id);
  }
}

/**
 * Revokes the live API tokens `maker` made in `orgId`: when they leave the org or drop
 * below admin there, what they made stops working with them (decision 0005). Each is
 * audited, and every machine of the org is told.
 */
export async function revokeTokensMadeBy(
  c: Context<AppEnv>,
  maker: string,
  orgId: string,
): Promise<number> {
  const tokens = await tokensMadeBy(c, maker, orgId);
  if (!tokens.length) return 0;
  await c.env.DB.batch(revokeTokenStatements(c, tokens));
  await tokensRevokedOnMachines(c, tokens);
  return tokens.length;
}
