// The signed-in account: what it is (`GET /me`), its display name and picture, and deleting
// it. Pictures are served from `/avatars/<user_id>` with no auth: teammates see them, and
// they're low-sensitivity (the privacy policy says so).

import { type Context, Hono } from "hono";
import { clearSessionCookie, requireAuth } from "../auth.ts";
import { accountDeletedEmail } from "../email.ts";
import type { AppEnv } from "../env.ts";
import { proveIfTwoFactor, secondFactors } from "../factors.ts";
import { later, send } from "../outbox.ts";
import {
  AVATAR_MAX,
  avatarUrl,
  cacheAvatar,
  cachedAvatar,
  checkImage,
  displayName,
  fetchProviderAvatar,
  forgetAvatar,
  IMAGE_TYPES,
  type ImageType,
  saveAvatar,
  tooBig,
} from "../profile.ts";
import {
  revokeTokenStatements,
  revokeUser,
  tokensMadeBy,
  tokensRevokedOnMachines,
} from "../teams.ts";
import {
  ApiError,
  audit,
  auditStatement,
  LIMITS,
  normalizeEmail,
  now,
  rateLimit,
  readBody,
} from "../util.ts";

export const meRoutes = new Hono<AppEnv>();

async function avatarHash(c: Context<AppEnv>, userId: string): Promise<string | null> {
  const row = await c.env.DB.prepare("SELECT hash FROM user_avatars WHERE user_id = ?")
    .bind(userId)
    .first<{ hash: string }>();
  return row?.hash ?? null;
}

meRoutes.get("/me", requireAuth, async (c) => {
  const p = c.get("principal");
  const db = c.env.DB;
  const [user, org, passkeys, identities, factors] = await Promise.all([
    db
      .prepare(
        `SELECT u.id, u.name, u.email, u.created_at, a.hash AS avatar_hash
         FROM users u LEFT JOIN user_avatars a ON a.user_id = u.id WHERE u.id = ?`,
      )
      .bind(p.userId)
      .first<{
        id: string;
        name: string;
        email: string;
        created_at: number;
        avatar_hash: string | null;
      }>(),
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
        "SELECT provider, email, avatar_url, created_at, last_used_at FROM identities WHERE user_id = ? ORDER BY created_at",
      )
      .bind(p.userId)
      .all(),
    secondFactors(c, p.userId),
  ]);
  if (!user) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  const { avatar_hash, ...rest } = user;
  return c.json({
    user: { ...rest, avatar_url: avatarUrl(c.env, user.id, avatar_hash) },
    org,
    device_id: p.deviceId,
    passkeys: passkeys.results,
    identities: identities.results,
    totp: factors.totp,
    two_factor: factors.passkey || factors.totp,
    recovery_codes_left: factors.recoveryLeft,
  });
});

/** Changes the display name (1 to 60 characters, trimmed, no control characters). A
 *  personal org still named after the person follows it. */
meRoutes.patch("/me", requireAuth, async (c) => {
  const p = c.get("principal");
  await rateLimit(c.env, LIMITS.profile, p.userId);
  const name = displayName((await readBody(c)).name);
  const db = c.env.DB;
  const old = await db
    .prepare("SELECT name, email, created_at FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ name: string; email: string; created_at: number }>();
  if (!old) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  if (old.name !== name)
    await db.batch([
      db.prepare("UPDATE users SET name = ? WHERE id = ?").bind(name, p.userId),
      db
        .prepare(
          `UPDATE orgs SET name = ?1 WHERE personal = 1 AND name = ?2 AND id IN
             (SELECT org_id FROM org_members WHERE user_id = ?3)`,
        )
        .bind(name, old.name, p.userId),
      auditStatement(c, {
        action: "profile_renamed",
        userId: p.userId,
        deviceId: p.deviceId,
        detail: `${old.name} → ${name}`,
      }),
    ]);
  return c.json({
    user: {
      id: p.userId,
      name,
      email: old.email,
      created_at: old.created_at,
      avatar_url: avatarUrl(c.env, p.userId, await avatarHash(c, p.userId)),
    },
  });
});

/** Uploads a picture: the raw bytes (`Content-Type: image/webp`, `image/png` or
 *  `image/jpeg`), at most 32 KB, checked by their magic bytes. */
meRoutes.put("/me/avatar", requireAuth, async (c) => {
  const p = c.get("principal");
  const declared = (c.req.header("content-type") ?? "").split(";")[0]?.trim().toLowerCase();
  if (!IMAGE_TYPES.includes(declared as ImageType))
    throw new ApiError(
      415,
      "unsupported_media_type",
      "Send the picture as image/webp, image/png or image/jpeg.",
    );
  if (Number(c.req.header("content-length") ?? "0") > AVATAR_MAX) throw tooBig();
  await rateLimit(c.env, LIMITS.profile, p.userId);
  const bytes = await readCapped(c.req.raw, AVATAR_MAX);
  const type = checkImage(bytes);
  if (type !== declared)
    throw new ApiError(400, "bad_image", "That picture isn't the type it says it is.");
  const url = await saveAvatar(c.env, p.userId, bytes, type);
  await audit(c, { action: "avatar_changed", userId: p.userId, deviceId: p.deviceId });
  return c.json({ avatar_url: url });
});

/** Copies the picture of a connected provider account (`{ provider }`): fetched from the
 *  provider's image host only, then stored like an upload. */
meRoutes.post("/me/avatar/from-provider", requireAuth, async (c) => {
  const p = c.get("principal");
  const provider = (await readBody(c)).provider;
  if (typeof provider !== "string" || provider.length > 20)
    throw new ApiError(400, "bad_request", '"provider" is required.');
  const row = await c.env.DB.prepare(
    "SELECT avatar_url FROM identities WHERE user_id = ? AND provider = ?",
  )
    .bind(p.userId, provider)
    .first<{ avatar_url: string | null }>();
  if (!row) throw new ApiError(404, "not_found", "That account isn't connected.");
  if (!row.avatar_url)
    throw new ApiError(404, "no_avatar", "That account has no picture. Upload one instead.");
  await rateLimit(c.env, LIMITS.profile, p.userId);
  const img = await fetchProviderAvatar(row.avatar_url);
  const url = await saveAvatar(c.env, p.userId, img.bytes, img.type);
  await audit(c, {
    action: "avatar_changed",
    userId: p.userId,
    deviceId: p.deviceId,
    detail: provider,
  });
  return c.json({ avatar_url: url });
});

meRoutes.delete("/me/avatar", requireAuth, async (c) => {
  const p = c.get("principal");
  await forgetAvatar(c.env, p.userId);
  const r = await c.env.DB.prepare("DELETE FROM user_avatars WHERE user_id = ?")
    .bind(p.userId)
    .run();
  if (r.meta.changes)
    await audit(c, { action: "avatar_removed", userId: p.userId, deviceId: p.deviceId });
  return c.json({ ok: true });
});

/** The headers a picture goes out with: an image and nothing else, and cached for good
 *  only at its current versioned URL. */
function pictureHeaders(type: string, current: boolean): HeadersInit {
  return {
    "Content-Type": type,
    "Cache-Control": current ? "public, max-age=31536000, immutable" : "no-cache",
    "X-Content-Type-Options": "nosniff",
    "Content-Security-Policy": "default-src 'none'",
    "Cross-Origin-Resource-Policy": "cross-origin",
  };
}

/** A picture, by user id: no auth (teammates see it). At its current `?v=<hash>` it's cached
 *  for good, and for a few minutes at the edge, which also spares D1; any other `v` (an old
 *  picture's) gets the current one, not to be cached. Gone: 404, `no-store`. */
meRoutes.get("/avatars/:user_id", async (c) => {
  const userId = c.req.param("user_id");
  const v = c.req.query("v") ?? "";
  if (userId.length > 64) throw new ApiError(404, "not_found", "No such picture.");
  const key = /^[\w-]{16}$/.test(v) ? avatarUrl(c.env, userId, v) : null;
  if (key) {
    const hit = await cachedAvatar(key);
    if (hit)
      return new Response(hit.body, {
        headers: pictureHeaders(hit.headers.get("content-type") ?? "image/webp", true),
      });
  }
  const row = await c.env.DB.prepare(
    "SELECT content_type, bytes, hash FROM user_avatars WHERE user_id = ?",
  )
    .bind(userId)
    .first<{ content_type: string; bytes: ArrayBuffer | number[]; hash: string }>();
  if (!row) throw new ApiError(404, "not_found", "No such picture.");
  const bytes = row.bytes instanceof ArrayBuffer ? row.bytes : new Uint8Array(row.bytes).buffer;
  const current = v === row.hash;
  if (current && key) await cacheAvatar(key, bytes, row.content_type);
  return new Response(bytes, { headers: pictureHeaders(row.content_type, current) });
});

/** A request body of at most `max` bytes (read in a stream, never more), else 413. */
async function readCapped(req: Request, max: number): Promise<Uint8Array<ArrayBuffer>> {
  if (!req.body) return new Uint8Array();
  const reader = req.body.getReader();
  const chunks: Uint8Array[] = [];
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    if (size > max) {
      await reader.cancel();
      throw tooBig();
    }
    chunks.push(value);
  }
  const out = new Uint8Array(size);
  let at = 0;
  for (const chunk of chunks) {
    out.set(chunk, at);
    at += chunk.byteLength;
  }
  return out;
}

// --- Deleting the account ----------------------------------------------------------------------

interface MyOrg {
  id: string;
  name: string;
  personal: number;
  role: string;
  members: number;
  owners: number;
}

const soleOwnerOf = (orgs: { name: string }[]) =>
  new ApiError(
    409,
    "sole_owner",
    `You're the only owner of ${orgs.length ? orgs.map((o) => `"${o.name}"`).join(", ") : "an organisation with other members"}. Make someone else an owner, or remove its other members, first.`,
  );

/**
 * Deletes the account, for good. The body repeats the account's email (`email`), and with
 * 2FA on carries a fresh check (`code`, or `passkey: { flow_id, response }`).
 *
 * Refused (409 `sole_owner`) while the account is the only owner of an organisation that
 * has other members. Otherwise: its personal organisation, and any organisation it's alone
 * in, go with their machines (unlinked, keeping the tombstone a returning engine reads);
 * it leaves every other organisation; its sessions, devices, sign-in methods and picture
 * are deleted. The address gets a goodbye email.
 */
meRoutes.delete("/me", requireAuth, async (c) => {
  const p = c.get("principal");
  const body = await readBody(c);
  const db = c.env.DB;
  const user = await db
    .prepare("SELECT email FROM users WHERE id = ?")
    .bind(p.userId)
    .first<{ email: string }>();
  if (!user) throw new ApiError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  const typed = typeof body.email === "string" ? normalizeEmail(body.email.slice(0, 320)) : null;
  if (typed !== user.email)
    throw new ApiError(
      400,
      "email_mismatch",
      "Type your account's email exactly to confirm deleting it.",
    );
  await proveIfTwoFactor(c, p.userId, body);

  const orgs = (
    await db
      .prepare(
        `SELECT o.id, o.name, o.personal, om.role,
           (SELECT COUNT(*) FROM org_members WHERE org_id = o.id) AS members,
           (SELECT COUNT(*) FROM org_members WHERE org_id = o.id AND role = 'owner') AS owners
         FROM orgs o JOIN org_members om ON om.org_id = o.id WHERE om.user_id = ?`,
      )
      .bind(p.userId)
      .all<MyOrg>()
  ).results;
  // A personal org has one owner by design, and goes with the account whoever is in it.
  const blocking = orgs.filter(
    (o) => !o.personal && o.role === "owner" && o.owners === 1 && o.members > 1,
  );
  if (blocking.length) throw soleOwnerOf(blocking);
  const gone = orgs.filter((o) => o.personal === 1 || o.members === 1);
  const left = orgs.filter((o) => !gone.includes(o));

  const machinesOf = async (ids: string[]) =>
    ids.length
      ? (
          await db
            .prepare(
              `SELECT id, org_id FROM machines WHERE unlinked_at IS NULL AND org_id IN (${ids.map(() => "?").join(", ")})`,
            )
            .bind(...ids)
            .all<{ id: string; org_id: string }>()
        ).results
      : [];
  const unlinking = await machinesOf(gone.map((o) => o.id));
  const leaving = await machinesOf(left.map((o) => o.id));
  // The API tokens they made in the organisations that stay stop working with the account
  // (those in the organisations that go, go with them).
  const tokens = (await tokensMadeBy(c, p.userId)).filter((k) =>
    left.some((o) => o.id === k.org_id),
  );
  const t = now();
  await forgetAvatar(c.env, p.userId);
  try {
    await db.batch([
      // Fails the whole batch (a NOT NULL violation, so nothing is deleted) if, by now, the
      // account is the only owner of an org with other members: another owner may have left,
      // or someone joined, since the check above.
      db
        .prepare(
          `INSERT INTO rate_limits (key, window, count) SELECT NULL, 0, 0 WHERE EXISTS (
           SELECT 1 FROM org_members om JOIN orgs o ON o.id = om.org_id
           WHERE om.user_id = ?1 AND o.personal = 0 AND om.role = 'owner'
             AND EXISTS (SELECT 1 FROM org_members x WHERE x.org_id = om.org_id AND x.user_id != ?1)
             AND NOT EXISTS (SELECT 1 FROM org_members x
               WHERE x.org_id = om.org_id AND x.user_id != ?1 AND x.role = 'owner'))`,
        )
        .bind(p.userId),
      // Machines in the organisations that go: unlinked, nameless tombstones (org_id goes
      // null with the org).
      ...gone.map((o) =>
        db
          .prepare(
            "UPDATE machines SET unlinked_at = coalesce(unlinked_at, ?), online = 0, name = '', created_by = NULL WHERE org_id = ?",
          )
          .bind(t, o.id),
      ),
      ...gone.map((o) => db.prepare("DELETE FROM orgs WHERE id = ?").bind(o.id)),
      // What isn't tied to the user row: grants, invites they made, pending codes.
      db.prepare("DELETE FROM grants WHERE user_id = ?").bind(p.userId),
      db.prepare("DELETE FROM invites WHERE created_by = ?").bind(p.userId),
      db.prepare("DELETE FROM device_codes WHERE approved_by = ?").bind(p.userId),
      db.prepare("DELETE FROM pair_codes WHERE claimed_by = ?").bind(p.userId),
      db.prepare("DELETE FROM challenges WHERE user_id = ?").bind(p.userId),
      ...revokeTokenStatements(c, tokens),
      // And any made since the list above was read.
      db
        .prepare("UPDATE api_tokens SET revoked_at = ? WHERE created_by = ? AND revoked_at IS NULL")
        .bind(t, p.userId),
      // The organisations they stay out of keep a line in their logs.
      ...left.map((o) =>
        auditStatement(c, {
          action: "member_left",
          userId: p.userId,
          orgId: o.id,
          target: p.userId,
          detail: `Account deleted (${o.role})`,
        }),
      ),
      auditStatement(c, { action: "account_deleted", userId: p.userId }),
      // Memberships, devices, sessions, identities, passkeys, the authenticator, recovery
      // codes and the picture go with it.
      db.prepare("DELETE FROM users WHERE id = ?").bind(p.userId),
    ]);
  } catch (e) {
    if (String(e).includes("NOT NULL constraint failed: rate_limits.key")) throw soleOwnerOf([]);
    throw e;
  }
  // The account is gone. Engines drop the machines that went, and the user's sessions
  // everywhere else; one relay failing doesn't stop the others (or the answer).
  const relays = await Promise.allSettled([
    ...unlinking.map((m) =>
      c.env.MACHINE.get(c.env.MACHINE.idFromName(m.id)).fetch("https://relay/unlink", {
        method: "POST",
      }),
    ),
    revokeUser(
      c,
      leaving.map((m) => m.id),
      [p.userId],
    ),
  ]);
  const failed = relays.filter((r) => r.status === "rejected").length;
  if (failed) console.error(`account deleted: ${failed} relay call(s) failed`);
  await tokensRevokedOnMachines(c, tokens).catch(() =>
    console.error("account deleted: telling machines about revoked API tokens failed"),
  );
  clearSessionCookie(c);
  later(
    c,
    "account deleted email",
    send(c.env, accountDeletedEmail({ to: user.email, key: p.userId })),
  );
  return c.json({ ok: true });
});
