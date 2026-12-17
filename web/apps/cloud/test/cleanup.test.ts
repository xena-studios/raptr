// The hourly cleanup drops what has expired and keeps what hasn't.
import { env } from "cloudflare:workers";
import { expect, it, vi } from "vitest";
import { cleanup } from "../src/index.ts";
import { LIMITS, LONGEST_WINDOW } from "../src/util.ts";

it("drops expired codes, challenges, sessions, invites, old rate-limit windows and old audit rows", async () => {
  const t = Math.floor(Date.now() / 1000);
  const db = env.DB;
  await db.batch([
    db
      .prepare(
        "INSERT INTO pair_codes (pair_id, code, machine_public_key, name, os, arch, version, created_at, expires_at) VALUES ('p_old', 'OLDOLDOL', 'k', 'n', 'o', 'a', 'v', 0, ?), ('p_new', 'NEWNEWNE', 'k', 'n', 'o', 'a', 'v', 0, ?)",
      )
      .bind(t - 1, t + 600),
    db
      .prepare(
        "INSERT INTO challenges (id, challenge, purpose, expires_at) VALUES ('c_old', 'x', 'login', ?), ('c_new', 'y', 'login', ?)",
      )
      .bind(t - 1, t + 300),
    db
      .prepare(
        `INSERT INTO rate_limits (key, window, count) VALUES ('auth:old', ?, 1), ('auth:ended', ?, 1),
           ('auth:new', ?, 1), ('invite-email-org:day', ?, 1), ('invite-email-org:over', ?, 1),
           ('gone-bucket:x', ?, 1)`,
      )
      // A 10-minute window that ended 5 minutes ago goes (an address is kept about as long
      // as its window); a day-long window from 20 hours ago is still running and stays; a
      // bucket no limit names goes after a day.
      .bind(t - 3 * 86400, t - 900, t, t - 20 * 3600, t - 86400 - 60, t - 86400 - 60),
    db.prepare(
      "INSERT INTO orgs (id, name, personal, created_at) VALUES ('org_cleanup', 'x', 0, 0)",
    ),
    db
      .prepare(
        "INSERT INTO invites (id, org_id, token_hash, role, created_at, expires_at) VALUES ('inv_old', 'org_cleanup', 'h1', 'viewer', 0, ?), ('inv_new', 'org_cleanup', 'h2', 'viewer', 0, ?)",
      )
      .bind(t - 1, t + 600),
    db
      .prepare(
        "INSERT INTO audit (at, org_id, action) VALUES (?, 'org_cleanup', 'old'), (?, 'org_cleanup', 'new')",
      )
      .bind(t - 91 * 86400, t - 89 * 86400),
  ]);
  await cleanup(env);
  const ids = async (sql: string) =>
    (await db.prepare(sql).all()).results.map((r) => Object.values(r)[0]);
  expect(await ids("SELECT pair_id FROM pair_codes WHERE pair_id LIKE 'p_%'")).toEqual(["p_new"]);
  expect(await ids("SELECT id FROM challenges WHERE id LIKE 'c_%'")).toEqual(["c_new"]);
  expect(
    await ids(
      `SELECT key FROM rate_limits WHERE key IN ('auth:old', 'auth:ended', 'auth:new',
         'invite-email-org:day', 'invite-email-org:over', 'gone-bucket:x') ORDER BY key`,
    ),
  ).toEqual(["auth:new", "invite-email-org:day"]);
  expect(await ids("SELECT id FROM invites WHERE org_id = 'org_cleanup'")).toEqual(["inv_new"]);
  expect(await ids("SELECT action FROM audit WHERE org_id = 'org_cleanup'")).toEqual(["new"]);
});

it("knows every limit's window, and none is longer than a day", () => {
  for (const l of Object.values(LIMITS)) expect(l.window).toBeLessThanOrEqual(LONGEST_WINDOW);
  // Address-keyed rows live about as long as their window: none of those is over an hour.
  const byAddress = [
    LIMITS.auth,
    LIMITS.pairStart,
    LIMITS.pairClaim,
    LIMITS.pairPoll,
    LIMITS.deviceCode,
    LIMITS.deviceApprove,
    LIMITS.deviceToken,
    LIMITS.emailStart,
    LIMITS.emailStartNet,
    LIMITS.pairClaimFailedNet,
    LIMITS.inviteEmailIp,
  ];
  for (const l of byAddress) expect(l.window).toBeLessThanOrEqual(3600);
});

it("logs a step that fails and still runs the others", async () => {
  const errors = vi.spyOn(console, "error").mockImplementation(() => {});
  const t = Math.floor(Date.now() / 1000);
  await env.DB.prepare(
    "INSERT INTO challenges (id, challenge, purpose, expires_at) VALUES ('c_fail', 'x', 'login', ?)",
  )
    .bind(t - 1)
    .run();
  const db = env.DB;
  // A database whose audit cleanup fails.
  const broken = new Proxy(db, {
    get(target, key) {
      if (key === "prepare")
        return (sql: string) =>
          target.prepare(sql.startsWith("DELETE FROM audit") ? "DELETE FROM no_such_table" : sql);
      const v = Reflect.get(target, key);
      return typeof v === "function" ? v.bind(target) : v;
    },
  });
  await expect(cleanup({ ...env, DB: broken })).rejects.toThrow("cleanup failed");
  expect(errors.mock.calls.some((c) => String(c[0]).startsWith("cleanup failed (audit)"))).toBe(
    true,
  );
  expect(await db.prepare("SELECT id FROM challenges WHERE id = 'c_fail'").first()).toBeNull();
  errors.mockRestore();
});

it("has indices for what it deletes by", async () => {
  const names = (
    await env.DB.prepare("SELECT name FROM sqlite_master WHERE type = 'index'").all<{
      name: string;
    }>()
  ).results.map((r) => r.name);
  for (const index of [
    "sessions_expires",
    "challenges_expires",
    "invites_expires",
    "device_codes_expires",
    "pair_codes_expires",
    "rate_limits_window",
  ])
    expect(names).toContain(index);
});
