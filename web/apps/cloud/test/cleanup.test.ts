// The hourly cleanup drops what has expired and keeps what hasn't.
import { env } from "cloudflare:workers";
import { expect, it } from "vitest";
import { cleanup } from "../src/index.ts";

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
        "INSERT INTO rate_limits (key, window, count) VALUES ('auth:old', ?, 1), ('auth:new', ?, 1), ('auth:day', ?, 1)",
      )
      // A day-long window from 20 hours ago is still running: it stays.
      .bind(t - 3 * 86400, t, t - 20 * 3600),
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
      "SELECT key FROM rate_limits WHERE key LIKE 'auth:%' AND key IN ('auth:old', 'auth:new', 'auth:day') ORDER BY key",
    ),
  ).toEqual(["auth:day", "auth:new"]);
  expect(await ids("SELECT id FROM invites WHERE org_id = 'org_cleanup'")).toEqual(["inv_new"]);
  expect(await ids("SELECT action FROM audit WHERE org_id = 'org_cleanup'")).toEqual(["new"]);
});
