// Invite links: `<app>/invite#token=<token>`, single use, 7 days, carrying a role and any
// grants, shared by hand or (with `email`) emailed by Cloud. The token rides in the
// fragment and in request bodies, never in a path, so it stays out of server logs and
// Referer headers. (Links from before, `<app>/invite/<token>`, and their GET and accept
// routes still work.)
// The token is stored hashed; taking the invite deletes it, so only one accept can win.
// An invite is only as good as its maker: it goes when they leave or are demoted, and
// accepting checks they may still give that role.

import { type Context, Hono } from "hono";
import { requireAuth } from "../auth.ts";
import { emailConfigured, inviteEmail } from "../email.ts";
import type { AppEnv } from "../env.ts";
import { send } from "../outbox.ts";
import { avatarUrl } from "../profile.ts";
import { grantsText, isRole, readGrants, requireManager } from "../teams.ts";
import {
  ApiError,
  appOrigins,
  auditStatement,
  clientIp,
  hashSecret,
  ipBucket,
  LIMITS,
  mailboxKey,
  newId,
  newSecret,
  normalizeEmail,
  now,
  rateLimit,
  readBody,
  reqStr,
} from "../util.ts";
import { checkCanGiveRole } from "./orgs.ts";

const INVITE_TTL = 7 * 24 * 3600;

interface InviteGrant {
  machine_id: string;
  target: string;
  permissions: string[];
}

export const inviteRoutes = new Hono<AppEnv>();

/** `[{ machine_id, target, permissions }]`, each machine a linked one of the org. */
async function readInviteGrants(
  c: Context<AppEnv>,
  orgId: string,
  v: unknown,
): Promise<InviteGrant[]> {
  if (v === undefined || v === null) return [];
  if (!Array.isArray(v) || v.length > 100)
    throw new ApiError(400, "bad_request", '"grants" must be a list of at most 100 grants.');
  const byMachine = new Map<string, unknown[]>();
  for (const g of v) {
    const machineId = (g as { machine_id?: unknown })?.machine_id;
    if (typeof machineId !== "string" || machineId.length > 64)
      throw new ApiError(400, "bad_request", 'Each grant needs a "machine_id".');
    byMachine.set(machineId, [...(byMachine.get(machineId) ?? []), g]);
  }
  const out: InviteGrant[] = [];
  for (const [machineId, list] of byMachine) {
    const m = await c.env.DB.prepare(
      "SELECT id FROM machines WHERE id = ? AND org_id = ? AND unlinked_at IS NULL",
    )
      .bind(machineId, orgId)
      .first();
    if (!m) throw new ApiError(404, "not_found", "No such machine.");
    for (const g of readGrants(list)) out.push({ machine_id: machineId, ...g });
  }
  return out;
}

/** Who may email invites, and how many: Cloud's own domain sends them, so they're capped
 *  per account (lower for accounts under a day old), per org a day, per address and per
 *  recipient (their own bucket: invites can't use up someone's sign-in emails). */
async function limitInviteEmails(
  c: Context<AppEnv>,
  orgId: string,
  userId: string,
  to: string,
): Promise<void> {
  const user = await c.env.DB.prepare("SELECT created_at FROM users WHERE id = ?")
    .bind(userId)
    .first<{ created_at: number }>();
  const young = !user || user.created_at > now() - 86400;
  await rateLimit(c.env, young ? LIMITS.inviteEmailNew : LIMITS.inviteEmail, userId);
  await rateLimit(c.env, LIMITS.inviteEmailIp, ipBucket(clientIp(c)));
  await rateLimit(c.env, LIMITS.inviteEmailOrg, orgId);
  await rateLimit(c.env, LIMITS.inviteTarget, await hashSecret(`invite:${mailboxKey(to)}`));
}

inviteRoutes.get("/orgs/:id/invites", requireAuth, async (c) => {
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const rows = await c.env.DB.prepare(
    `SELECT i.id, i.role, i.grants, i.created_by, u.name AS created_by_name, a.hash AS avatar_hash,
       i.created_at, i.expires_at
     FROM invites i LEFT JOIN users u ON u.id = i.created_by
     LEFT JOIN user_avatars a ON a.user_id = i.created_by
     WHERE i.org_id = ? AND i.expires_at > ? ORDER BY i.created_at`,
  )
    .bind(orgId, now())
    .all<{
      id: string;
      role: string;
      grants: string;
      created_by: string | null;
      created_by_name: string | null;
      avatar_hash: string | null;
      created_at: number;
      expires_at: number;
    }>();
  return c.json(
    rows.results.map(({ avatar_hash, created_by, ...r }) => ({
      ...r,
      grants: JSON.parse(r.grants),
      created_by_avatar_url: created_by ? avatarUrl(c.env, created_by, avatar_hash) : null,
    })),
  );
});

inviteRoutes.post("/orgs/:id/invites", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  const callerRole = await requireManager(c, orgId);
  const body = await readBody(c);
  if (!isRole(body.role))
    throw new ApiError(
      400,
      "bad_request",
      '"role" must be owner, admin, operator, viewer or guest.',
    );
  const role = body.role;
  await checkCanGiveRole(c, orgId, callerRole, role);
  const grants = await readInviteGrants(c, orgId, body.grants);
  // Optionally, the link is emailed too.
  let to: string | null = null;
  if (body.email !== undefined && body.email !== null && body.email !== "") {
    to = typeof body.email === "string" ? normalizeEmail(body.email.slice(0, 320)) : null;
    if (!to) throw new ApiError(400, "bad_request", "That doesn't look like an email address.");
    if (!emailConfigured(c.env))
      throw new ApiError(
        503,
        "email_not_configured",
        "This Raptr Cloud can't send email, so share the link instead.",
      );
    await limitInviteEmails(c, orgId, p.userId, to);
  }
  const id = newId("inv");
  const token = newSecret();
  const t = now();
  const expiresAt = t + INVITE_TTL;
  await c.env.DB.batch([
    c.env.DB.prepare(
      "INSERT INTO invites (id, org_id, token_hash, role, grants, created_by, created_at, expires_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    ).bind(
      id,
      orgId,
      await hashSecret(token),
      role,
      JSON.stringify(grants),
      p.userId,
      t,
      expiresAt,
    ),
    auditStatement(c, {
      action: "invite_created",
      userId: p.userId,
      orgId,
      deviceId: p.deviceId,
      target: id,
      detail: `${grants.length ? `${role}; ${grantsText(grants)}` : role}${to ? "; emailed" : ""}`,
    }),
  ]);
  const url = `${appOrigins(c.env)[0]}/invite#token=${token}`;
  // The invite stands even if the email doesn't go: `emailed: false` says to share the link.
  let emailed = false;
  if (to) {
    const names = await c.env.DB.prepare(
      "SELECT (SELECT name FROM users WHERE id = ?) AS inviter, (SELECT name FROM orgs WHERE id = ?) AS org",
    )
      .bind(p.userId, orgId)
      .first<{ inviter: string; org: string }>();
    emailed = await send(
      c.env,
      inviteEmail({
        to,
        key: id,
        url,
        inviter: names?.inviter ?? "Someone",
        org: names?.org ?? "an organisation",
        role,
        expires: "This invite works once and expires in 7 days.",
      }),
    ).then(
      () => true,
      () => false,
    );
  }
  return c.json({ id, url, token, expires_at: expiresAt, emailed });
});

inviteRoutes.delete("/orgs/:id/invites/:invite", requireAuth, async (c) => {
  const p = c.get("principal");
  const orgId = c.req.param("id");
  await requireManager(c, orgId);
  const r = await c.env.DB.prepare("DELETE FROM invites WHERE id = ? AND org_id = ?")
    .bind(c.req.param("invite"), orgId)
    .run();
  if (r.meta.changes !== 1) throw new ApiError(404, "not_found", "No such invite.");
  await auditStatement(c, {
    action: "invite_revoked",
    userId: p.userId,
    orgId,
    deviceId: p.deviceId,
    target: c.req.param("invite"),
  }).run();
  return c.json({ ok: true });
});

interface InviteRow {
  id: string;
  org_id: string;
  org_name: string;
  role: string;
  grants: string;
  inviter: string | null;
  inviter_id: string | null;
  inviter_avatar: string | null;
  expires_at: number;
}

const invalidInvite = () =>
  new ApiError(404, "invalid_invite", "That invite isn't valid any more. Ask for a new link.");

/** The inviter is still allowed to give this invite's role: an owner, or an admin for any
 *  role but owner. (Invites go when their maker leaves or is demoted; this is the check.) */
const INVITER_OK = `EXISTS (SELECT 1 FROM org_members im
  WHERE im.org_id = i.org_id AND im.user_id = i.created_by
    AND (im.role = 'owner' OR (im.role = 'admin' AND i.role != 'owner')))`;

async function inviteFor(c: Context<AppEnv>, token: string): Promise<InviteRow> {
  const row = await c.env.DB.prepare(
    `SELECT i.id, i.org_id, o.name AS org_name, i.role, i.grants, u.name AS inviter,
       i.created_by AS inviter_id, a.hash AS inviter_avatar, i.expires_at
     FROM invites i JOIN orgs o ON o.id = i.org_id LEFT JOIN users u ON u.id = i.created_by
     LEFT JOIN user_avatars a ON a.user_id = i.created_by
     WHERE i.token_hash = ? AND ${INVITER_OK}`,
  )
    .bind(await hashSecret(token.slice(0, 200)))
    .first<InviteRow>();
  if (!row || row.expires_at <= now()) throw invalidInvite();
  return row;
}

/** The token from a request body. */
const tokenOf = async (c: Context<AppEnv>): Promise<string> =>
  reqStr(await readBody(c), "token", 200);

/** What an invite is for: `{ org, role, inviter, expires_at }`. */
function previewJson(c: Context<AppEnv>, i: InviteRow) {
  return {
    org: { id: i.org_id, name: i.org_name },
    role: i.role,
    inviter: {
      name: i.inviter ?? "",
      avatar_url: i.inviter_id ? avatarUrl(c.env, i.inviter_id, i.inviter_avatar) : null,
    },
    expires_at: i.expires_at,
  };
}

/** What an invite is for, before signing in (no auth): `{ token }`. */
inviteRoutes.post("/invites/lookup", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  return c.json(previewJson(c, await inviteFor(c, await tokenOf(c))));
});

/** The same, for links from before tokens left the path. */
inviteRoutes.get("/invites/:token", async (c) => {
  await rateLimit(c.env, LIMITS.auth, ipBucket(clientIp(c)));
  return c.json(previewJson(c, await inviteFor(c, c.req.param("token"))));
});

/** Joins the invite's org: `{ token }`. */
inviteRoutes.post("/invites/accept", requireAuth, async (c) =>
  c.json(await accept(c, await inviteFor(c, await tokenOf(c)))),
);

/** The same, for links from before tokens left the path. */
inviteRoutes.post("/invites/:token/accept", requireAuth, async (c) =>
  c.json(await accept(c, await inviteFor(c, c.req.param("token")))),
);

async function accept(c: Context<AppEnv>, i: InviteRow) {
  const p = c.get("principal");
  const db = c.env.DB;
  const member = await db
    .prepare("SELECT role FROM org_members WHERE org_id = ? AND user_id = ?")
    .bind(i.org_id, p.userId)
    .first();
  if (member) throw new ApiError(409, "already_member", "You're already in this organisation.");
  // Single use: whoever deletes the row has it.
  const taken = await db
    .prepare(
      `DELETE FROM invites AS i WHERE id = ? AND expires_at > ? AND ${INVITER_OK} RETURNING id`,
    )
    .bind(i.id, now())
    .first();
  if (!taken) throw invalidInvite();
  const grants = JSON.parse(i.grants) as InviteGrant[];
  await db.batch([
    db
      .prepare(
        "INSERT INTO org_members (org_id, user_id, role, created_at) VALUES (?, ?, ?, ?) ON CONFLICT DO NOTHING",
      )
      .bind(i.org_id, p.userId, i.role, now()),
    // Grants only for machines still in the org (one may have moved since).
    ...grants.map((g) =>
      db
        .prepare(
          `INSERT INTO grants (org_id, user_id, machine_id, target, permissions)
           SELECT ?, ?, id, ?, ? FROM machines WHERE id = ? AND org_id = ? AND unlinked_at IS NULL
           ON CONFLICT DO UPDATE SET permissions = excluded.permissions`,
        )
        .bind(i.org_id, p.userId, g.target, JSON.stringify(g.permissions), g.machine_id, i.org_id),
    ),
    auditStatement(c, {
      action: "invite_accepted",
      userId: p.userId,
      orgId: i.org_id,
      deviceId: p.deviceId,
      target: i.id,
      detail: i.role,
    }),
  ]);
  return { org: { id: i.org_id, name: i.org_name }, role: i.role };
}
