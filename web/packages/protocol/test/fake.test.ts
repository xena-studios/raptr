import { afterEach, describe, expect, it } from "vitest";
import { type Event, RaptrClient, RpcError } from "../src";
import { FakeEngine } from "../src/fake";

let engine: FakeEngine;
afterEach(() => engine.dispose());

const settle = () => new Promise((r) => setTimeout(r, 5));

describe("the fake engine", () => {
  it("answers through the typed client", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const hello = await raptr.call("hello");
    expect(hello.protocol).toBe(1);
    const servers = await raptr.call("list_servers");
    expect(servers.map((s) => s.id)).toEqual(["smp", "valheim", "kuma", "terraria"]);
    const kuma = await raptr.call("server_status", { id: "kuma" });
    expect(kuma.state).toBe("crashed");
    expect(kuma.diagnosis?.title).toMatch(/port/);
  });

  it("keeps the backup frequency as one schedule, like the engine", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const backupSchedules = async (id: string) =>
      (await raptr.call("schedules_list", { id })).filter((s) =>
        /^(Automatic|Daily) backup$/.test(s.name),
      );
    // A Minecraft server starts with one every 6 hours; Valheim has none.
    expect((await raptr.call("backups_overview", { id: "smp" })).every_hours).toBe(6);
    expect((await raptr.call("server_settings", { id: "smp" })).backup_every_hours).toBe(6);
    expect((await raptr.call("backups_overview", { id: "valheim" })).every_hours).toBeNull();

    for (const hours of [12, 12, 24]) {
      const set = await raptr.call("server_settings_set", {
        id: "valheim",
        backup_every_hours: hours,
      });
      expect(set.backup_every_hours).toBe(hours);
      expect(await backupSchedules("valheim")).toHaveLength(1);
      const overview = await raptr.call("backups_overview", { id: "valheim" });
      expect(overview.every_hours).toBe(hours);
      expect(overview.next).not.toBeNull();
    }
    expect((await backupSchedules("valheim"))[0]?.name).toBe("Daily backup");

    const off = await raptr.call("server_settings_set", {
      id: "valheim",
      backup_every_hours: 0,
      backups_keep: 3,
    });
    expect(off.backup_every_hours).toBeNull();
    expect(off.backups_keep).toBe(3);
    expect(await backupSchedules("valheim")).toHaveLength(0);
    const overview = await raptr.call("backups_overview", { id: "valheim" });
    expect(overview.every_hours).toBeNull();
    expect(overview.keep.last).toBe(3);
  });

  it("starts a server and streams its state and console", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const events: Event[] = [];
    raptr.subscribe((e) => events.push(e), { servers: ["valheim"] });
    await raptr.call("start", { id: "valheim" });
    for (
      let i = 0;
      i < 20 && !events.some((e) => e.type === "state" && e.state === "running");
      i++
    ) {
      await settle();
    }
    const states = events.flatMap((e) => (e.type === "state" ? [e.state] : []));
    expect(states).toEqual(["starting", "running"]);
    const seqs = events.flatMap((e) => (e.type === "console" ? [e.line.seq] : []));
    expect(seqs.every((s, i) => i === 0 || s === (seqs[i - 1] ?? 0) + 1)).toBe(true);
    expect(events.every((e) => !("id" in e) || e.id === "valheim")).toBe(true);
  });

  it("asks before destructive calls", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const error = await raptr.call("delete_server", { id: "smp", confirm: false }).catch((e) => e);
    expect(error).toBeInstanceOf(RpcError);
    expect((error as RpcError).needsConfirm).toBe(true);
    await raptr.call("delete_server", { id: "smp", confirm: true });
    expect((await raptr.call("list_servers")).map((s) => s.id)).not.toContain("smp");
  });

  it("searches the catalog", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const found = await raptr.call("eggs_search", { query: "paper" });
    expect(found.entries[0]?.egg).toBe("minecraft/paper");
    expect(found.entries[0]?.runs).toEqual(["native", "container"]);
  });

  it("reads binary files and refuses stale saves", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const png = await raptr.call("read_file", { id: "smp", path: "server-icon.png" });
    expect(png).toMatchObject({ binary: true, content: "", encoding: "text" });
    const preview = await raptr.call("read_file", {
      id: "smp",
      path: "server-icon.png",
      as_base64: true,
    });
    expect(preview.encoding).toBe("base64");
    expect(atob(preview.content).slice(1, 4)).toBe("PNG");

    const opened = await raptr.call("read_file", { id: "smp", path: "server.properties" });
    expect(opened.binary).toBe(false);
    const saved = await raptr.call("write_file", {
      id: "smp",
      path: "server.properties",
      content: "motd=a\n",
      expected_modified: opened.modified,
    });
    expect(saved.modified).not.toBe(opened.modified);
    const stale = await raptr
      .call("write_file", {
        id: "smp",
        path: "server.properties",
        content: "motd=b\n",
        expected_modified: opened.modified,
      })
      .catch((e) => e);
    expect((stale as RpcError).isConflict).toBe(true);
  });

  it("downloads, imports over SFTP and cancels transfers", async () => {
    // Slow enough to cancel one before it finishes.
    engine = new FakeEngine({ speed: 0.05 });
    const raptr = new RaptrClient(engine);
    const { job } = await raptr.call("files_pull", {
      id: "smp",
      dir: "plugins",
      url: "https://example.com/files/ViaVersion.jar",
    });
    const key = await raptr.call("sftp_host_key", { host: "nas.local" });
    const sftp = await raptr.call("files_sftp_import", {
      id: "smp",
      host: "nas.local",
      user: "steve",
      password: "hunter2",
      remote_path: "/srv/old-smp",
      fingerprint: key.fingerprint,
    });
    const doomed = await raptr.call("files_pull", {
      id: "smp",
      url: "https://example.com/big.zip",
    });
    expect(await raptr.call("transfer_cancel", { id: "smp", job: doomed.job })).toEqual({
      cancelled: true,
    });
    for (let i = 0; i < 100; i++) await settle();
    const transfers = await raptr.call("transfers_list", { id: "smp" });
    expect(transfers.map((t) => t.job)).toEqual([doomed.job, sftp.job, job]);
    expect(transfers.map((t) => t.state)).toEqual(["cancelled", "done", "done"]);
    expect(transfers[2]?.path).toBe("plugins/ViaVersion.jar");
    expect(transfers[1]?.files).toBe(5);
    const files = await raptr.call("list_files", { id: "smp", path: "old-smp" });
    expect(files.map((f) => f.name)).toContain("world");
  });

  it("makes a server from a modpack, exports a server and shares a log", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    // Modpacks: search, a version, its plan, a server that installs.
    const [top] = await raptr.call("modpacks_search", { query: "" });
    expect(top?.title).toBe("Cobblemon Official Modpack");
    const versions = await raptr.call("modpack_versions", { project: "atmpack" });
    expect(versions[0]?.version_type).toBe("beta");
    const plan = await raptr.call("modpack_plan", { version: "atm32" });
    expect(plan).toMatchObject({ loader: "NeoForge", minecraft: "1.21.1", memory: 6144 });
    await expect(raptr.call("modpack_plan", { path: "/x/notes.txt" })).rejects.toThrow(/mrpack/);
    const made = await raptr.call("modpack_create", {
      name: "ATM",
      version: "atm32",
      accept_eula: true,
    });
    expect(made).toMatchObject({ id: "atm", state: "installing", version: "1.21.1" });
    for (let i = 0; i < 20; i++) await settle();
    expect((await raptr.call("server_status", { id: "atm" })).state).toBe("stopped");
    const lines = (await raptr.call("console_tail", { id: "atm" })).lines.map((l) => l.text);
    expect(lines).toContain("[raptr] Installed the modpack All the Mods 10 3.2.");

    // Export: a running Minecraft server can; a running Valheim can't.
    await expect(raptr.call("server_export", { id: "valheim" })).resolves.toBeTruthy();
    await raptr.call("start", { id: "valheim" });
    for (let i = 0; i < 20; i++) await settle();
    await expect(raptr.call("server_export", { id: "valheim" })).rejects.toThrow(/Stop the server/);
    const { job } = await raptr.call("server_export", { id: "atm" });
    for (let i = 0; i < 20; i++) await settle();
    const done = (await raptr.call("transfers_list", { id: "atm" })).find((t) => t.job === job);
    expect(done).toMatchObject({ kind: "export", state: "done", label: "ATM.zip" });
    const piece = await raptr.call("export_download", { id: "atm", export: done?.path ?? "" });
    expect(piece.eof).toBe(true);
    expect(atob(piece.data).startsWith("PK")).toBe(true);

    // Share log: a preview with secrets hidden, then the link.
    const preview = await raptr.call("share_log_preview", { id: "smp", lines: 50 });
    expect(preview.lines).toBeLessThanOrEqual(50);
    const shared = await raptr.call("share_log", { id: "smp", preview: preview.preview });
    expect(shared.url).toMatch(/^https:\/\/mclo\.gs\//);
    await expect(raptr.call("share_log", { id: "smp", preview: preview.preview })).rejects.toThrow(
      /expired/,
    );
  });

  it("keeps databases: one for the SMP, a new one, its password and a plugin", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const events: Event[] = [];
    raptr.subscribe((e) => events.push(e), {});
    const [host] = await raptr.call("db_hosts_list");
    expect(host).toMatchObject({ id: "mariadb", port: 13306, state: "running", databases: 1 });
    const linked = await raptr.call("databases_list", { server: "smp" });
    expect(linked.map((d) => d.name)).toEqual(["smp_luckperms"]);
    const made = await raptr.call("database_create", { label: "coreprotect", server: "smp" });
    expect(made?.id).toBe("mariadb/smp_coreprotect");
    expect(events.some((e) => e.type === "databases_changed")).toBe(true);
    const conn = await raptr.call("database_connection", {
      id: "mariadb/smp_coreprotect",
      server: "smp",
    });
    expect(conn).toMatchObject({ host: "127.0.0.1", port: 13306, database: "smp_coreprotect" });
    expect(conn.variables).toContain("COREPROTECT_DB_PASSWORD");
    const refused = await raptr.call("database_password", { id: made?.id ?? "" }).catch((e) => e);
    expect((refused as RpcError).needsConfirm).toBe(true);
    const { password } = await raptr.call("database_password", {
      id: made?.id ?? "",
      confirm: true,
    });
    expect(password).toHaveLength(32);
    const plugins = await raptr.call("database_plugins", { server: "smp" });
    expect(plugins.find((p) => p.id === "luckperms")).toMatchObject({
      installed: true,
      has_local_data: false,
      database: "mariadb/smp_luckperms",
    });
    const cp = plugins.find((p) => p.id === "coreprotect");
    expect(cp).toMatchObject({ installed: true, has_local_data: true, can_move_data: false });
    expect(cp?.notes).toMatch(/^https:/);
    expect(plugins.map((p) => p.id)).toEqual(
      expect.arrayContaining(["litebans", "plan", "advancedban", "cmi"]),
    );
    // Its data can't be moved, so it switches only when told to start empty.
    const use = {
      id: "mariadb/smp_coreprotect",
      server: "smp",
      plugin: "coreprotect",
      confirm: true,
    };
    const kept = await raptr.call("database_use_plugin", use).catch((e) => e);
    expect((kept as RpcError).message).toContain("start");
    const used = await raptr.call("database_use_plugin", { ...use, start_empty: true });
    expect(used.message).toContain("old data stays");
  });

  it("pages through a big query result, read-only only", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const id = "mariadb/smp_luckperms";
    const sql = "SELECT * FROM luckperms_actions";
    const first = await raptr.call("database_query", { id, sql });
    expect(first.results[0]).toMatchObject({ offset: 0, more: true, total: 1234 });
    expect(first.results[0]?.rows).toHaveLength(500);
    const last = await raptr.call("database_query", {
      id,
      sql,
      page: { statement: 1, result: 1, offset: 1000 },
    });
    expect(last.results).toHaveLength(1);
    expect(last.results[0]).toMatchObject({ offset: 1000, more: false, total: 1234 });
    expect(last.results[0]?.rows).toHaveLength(234);
    const refused = await raptr
      .call("database_query", {
        id,
        sql,
        write: true,
        confirm: true,
        page: { statement: 1, result: 1, offset: 500 },
      })
      .catch((e) => e);
    expect((refused as RpcError).message).toMatch(/read-only/);
  });

  it("backs databases up with their server, restores, imports and exports them", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const db = "mariadb/smp_luckperms";
    const backups = await raptr.call("backups_list", { id: "smp" });
    const withDb = backups.find((b) => b.databases?.some((d) => d.id === db && !d.skipped));
    expect(withDb).toBeDefined();
    expect(backups.some((b) => b.databases?.some((d) => d.skipped))).toBe(true);
    expect((await raptr.call("backups_overview", { id: "smp" })).include_databases).toBe(true);
    const some = await raptr.call("backup_restore", {
      id: "smp",
      name: withDb?.name ?? "",
      databases: [],
      confirm: true,
    });
    expect(some.databases).toEqual([]);
    const all = await raptr.call("backup_restore", {
      id: "smp",
      name: withDb?.name ?? "",
      confirm: true,
    });
    expect(all.databases).toEqual([db]);
    const off = await raptr.call("backup_settings_set", { id: "smp", include_databases: false });
    expect(off.include_databases).toBe(false);
    expect((await raptr.call("backup_create", { id: "smp" })).databases).toEqual([]);

    const held = await raptr.call("database_backups", { id: db });
    expect(held.some((b) => b.server === null)).toBe(true);
    const fromServer = held.find((b) => b.server === "smp");
    expect(fromServer?.source_name).toBe("Survival SMP");
    // The SMP runs, so a restore asks for it to stop first.
    const refused = await raptr
      .call("database_restore", {
        id: db,
        backup: fromServer?.name ?? "",
        server: "smp",
        confirm: true,
      })
      .catch((e) => e);
    expect(String((refused as RpcError).message)).toMatch(/^Stop Survival SMP first/);

    const made = await raptr.call("database_create", { label: "spare" });
    const id = made?.id ?? "";
    const { job } = await raptr.call("database_import", {
      id,
      file: "/tmp/dump.sql.gz",
      confirm: true,
    });
    const out = await raptr.call("database_export", { id, to: "/tmp/exports/" });
    expect(await raptr.call("database_job_cancel", { job: out.job })).toEqual({ cancelled: true });
    for (let i = 0; i < 40; i++) {
      const jobs = await raptr.call("database_jobs", { id });
      if (jobs.find((j) => j.job === job)?.state !== "running") break;
      await settle();
    }
    const jobs = await raptr.call("database_jobs", { id });
    expect(jobs.map((j) => [j.kind, j.state])).toEqual([
      ["export", "cancelled"],
      ["import", "done"],
    ]);
    expect(jobs[0]?.file).toMatch(/^\/tmp\/exports\/spare-\d{4}-\d{2}-\d{2}\.sql\.gz$/);
  });

  it("makes PostgreSQL and Valkey databases, Valkey's on a host of its own", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const pg = await raptr.call("database_create", {
      label: "plan",
      server: "smp",
      engine: "postgres",
    });
    expect(pg).toMatchObject({ id: "postgres/smp_plan", engine: "postgres" });
    const pgConn = await raptr.call("database_connection", {
      id: "postgres/smp_plan",
      server: "smp",
    });
    expect(pgConn).toMatchObject({
      port: 15432,
      url: "postgres://smp_plan@127.0.0.1:15432/smp_plan",
    });
    expect(pgConn.variables).toContain("PLAN_DATABASE_URL");
    // MariaDB's LuckPerms came first: it has the unprefixed ones.
    expect(pgConn.variables).not.toContain("DB_HOST");

    const vk = await raptr.call("database_create", {
      label: "cache",
      server: "smp",
      engine: "valkey",
    });
    expect(vk).toMatchObject({ id: "valkey-smp-cache/smp_cache", engine: "valkey" });
    const hosts = await raptr.call("db_hosts_list");
    expect(hosts.find((h) => h.id === "valkey-smp-cache")).toMatchObject({
      engine: "valkey",
      port: 16379,
      memory_mb: 128,
    });
    const vkConn = await raptr.call("database_connection", {
      id: "valkey-smp-cache/smp_cache",
      server: "smp",
    });
    expect(vkConn.url).toBe("redis://smp_cache@127.0.0.1:16379");
    expect(vkConn.variables).toEqual(
      expect.arrayContaining(["CACHE_REDIS_HOST", "CACHE_REDIS_USER", "REDIS_URL"]),
    );
    const full = await raptr
      .call("database_create", { label: "more", host: "valkey-smp-cache" })
      .catch((e) => e);
    expect((full as RpcError).message).toMatch(/holds one/);
    // Its files are .rdb snapshots, not SQL.
    const sqlFile = await raptr
      .call("database_import", { id: vk.id, file: "/tmp/dump.sql", confirm: true })
      .catch((e) => e);
    expect((sqlFile as RpcError).message).toMatch(/\.rdb/);
    const exported = await raptr.call("database_export", { id: vk.id, to: "/tmp/exports" });
    const jobs = await raptr.call("database_jobs", { id: vk.id });
    expect(jobs.find((j) => j.job === exported.job)?.file).toMatch(
      /^\/tmp\/exports\/smp_cache-\d{4}-\d{2}-\d{2}\.rdb$/,
    );
    await raptr.call("database_job_cancel", { job: exported.job });
    await raptr.call("database_delete", { id: "valkey-smp-cache/smp_cache", confirm: true });
    const after = await raptr.call("db_hosts_list");
    expect(after.some((h) => h.id === "valkey-smp-cache")).toBe(false);
  });

  it("makes a MongoDB database, with its URL, variables and files", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const db = await raptr.call("database_create", {
      label: "shop",
      server: "smp",
      engine: "mongodb",
    });
    expect(db).toMatchObject({ id: "mongodb/smp_shop", engine: "mongodb" });
    const host = (await raptr.call("db_hosts_list")).find((h) => h.id === "mongodb");
    expect(host).toMatchObject({ port: 19017, memory_mb: 512, version: "8.0", release: "8.0.38" });
    const conn = await raptr.call("database_connection", { id: db.id, server: "smp" });
    expect(conn.url).toBe("mongodb://smp_shop@127.0.0.1:19017/smp_shop?authSource=smp_shop");
    expect(conn.variables).toEqual(
      expect.arrayContaining(["SHOP_DB_HOST", "SHOP_DATABASE_URL", "SHOP_MONGODB_URI"]),
    );
    // The first MongoDB database gets MONGODB_URI unprefixed; the unprefixed DB_ ones
    // stay an SQL database's.
    expect(conn.variables).toContain("MONGODB_URI");
    expect(conn.variables).not.toContain("DB_HOST");
    expect(conn.variables).not.toContain("DATABASE_URL");
    const reserved = await raptr
      .call("database_create", { label: "admin", engine: "mongodb" })
      .catch((e) => e);
    expect((reserved as RpcError).message).toMatch(/keep for themselves/);
    // Only MongoDB keeps it: a MariaDB database may be called admin.
    const maria = await raptr.call("database_create", { label: "admin", engine: "mariadb" });
    expect(maria).toMatchObject({ name: "admin", engine: "mariadb" });
    const updates = await raptr.call("db_host_updates", { id: "mongodb" });
    expect(updates.majors).toEqual(["9.0"]);

    await raptr.call("stop", { id: "smp" });
    for (
      let i = 0;
      i < 100 && (await raptr.call("server_status", { id: "smp" })).state !== "stopped";
      i++
    )
      await settle();
    const sql = await raptr
      .call("database_import", { id: db.id, file: "/tmp/dump.sql", confirm: true })
      .catch((e) => e);
    expect((sql as RpcError).message).toMatch(/mongodump archive/);
    await raptr.call("database_import", { id: db.id, file: "/tmp/players.json", confirm: true });
    await raptr.call("database_export", { id: db.id, to: "/tmp/exports" });
    const jobs = await raptr.call("database_jobs", { id: db.id });
    expect(jobs.some((j) => /\/tmp\/exports\/smp_shop-[\d-]+\.archive\.gz$/.test(j.file))).toBe(
      true,
    );

    const reach = await raptr.call("db_host_reach_set", {
      id: "mongodb",
      mode: "lan",
      allow: [{ address: "192.168.1.0/24", note: "" }],
      confirm: true,
    });
    expect(reach.reach.port).toBe(39017);
    const c = reach.reach.connections[0];
    expect(c?.url).toMatch(
      /^mongodb:\/\/smp_shop@.*:39017\/smp_shop\?authSource=smp_shop&tls=true&tlsCAFile=/,
    );
    expect(c?.command).toMatch(
      /^mongosh "mongodb:\/\/.*" --tls --tlsCAFile .* --username smp_shop$/,
    );
  });

  it("browses, edits and finds a MongoDB database's documents", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const { id } = await raptr.call("database_create", { label: "docs", engine: "mongodb" });
    const collections = await raptr.call("database_tables", { id });
    expect(collections.map((c) => [c.name, c.kind])).toEqual([
      ["events", "table"],
      ["players", "table"],
      ["rich_players", "view"],
      ["settings", "table"],
    ]);
    expect(collections.find((c) => c.name === "players")?.rows_estimate).toBe(3);
    const refused = await raptr.call("database_rows", { id, table: "players" }).catch((e) => e);
    expect((refused as RpcError).message).toMatch(/not tables/);

    const page = await raptr.call("database_documents", {
      id,
      collection: "players",
      sort: '{"coins": -1}',
      limit: 2,
    });
    expect(page.more).toBe(true);
    expect(JSON.parse(page.documents[0]?.json ?? "{}").name).toBe("jeb_");
    const notch = (
      await raptr.call("database_documents", {
        id,
        collection: "players",
        filter: '{"name": "Notch"}',
      })
    ).documents[0];
    expect(notch?.canonical).toContain('"$numberInt": "120"');
    const bad = await raptr
      .call("database_documents", { id, collection: "players", filter: "{name: 'Notch'}" })
      .catch((e) => e);
    expect((bad as RpcError).message).toMatch(/The filter isn't JSON .*double quotes/);
    const big = await raptr.call("database_documents", { id, collection: "events" });
    expect(big.documents[0]).toMatchObject({ cut: true, canonical: null });

    // Edited by its _id, which can't change.
    const changed = JSON.parse(notch?.canonical ?? "{}");
    changed.coins = { $numberInt: "999" };
    const saved = await raptr.call("database_document_save", {
      id,
      collection: "players",
      document_id: notch?.id,
      document: JSON.stringify(changed),
      confirm: true,
    });
    expect(saved).toMatchObject({ message: "Saved.", document_id: notch?.id });
    const moved = await raptr
      .call("database_document_save", {
        id,
        collection: "players",
        document_id: notch?.id,
        document: '{"_id": 5, "name": "x"}',
      })
      .catch((e) => e);
    expect((moved as RpcError).message).toMatch(/_id can't be changed/);
    const added = await raptr.call("database_document_save", {
      id,
      collection: "players",
      document: '{"name": "Alex", "coins": 7}',
      confirm: true,
    });
    expect(added.message).toBe("Added.");
    expect(added.document_id).toMatch(/\$oid/);
    const view = await raptr
      .call("database_document_save", { id, collection: "rich_players", document: "{}" })
      .catch((e) => e);
    expect((view as RpcError).message).toMatch(/is a view/);

    // Finds are read-only, as a read-only user.
    const found = await raptr.call("database_find", {
      id,
      collection: "players",
      filter: '{"coins": {"$gt": 500}}',
      projection: '{"name": 1, "_id": 0}',
      sort: '{"name": 1}',
    });
    expect(found.user).toBe("docs_ro");
    expect(found.documents.map((d) => JSON.parse(d.json))).toEqual([
      { name: "Dinnerbone" },
      { name: "Notch" },
      { name: "jeb_" },
    ]);
    expect(found).toMatchObject({ offset: 0, more: false });

    // A page at a time: skip what came before, and more says there's another.
    const first = await raptr.call("database_find", {
      id,
      collection: "players",
      filter: '{"coins": {"$gt": 500}}',
      sort: '{"name": 1}',
      limit: 2,
    });
    expect(first).toMatchObject({ offset: 0, more: true });
    expect(first.documents.map((d) => JSON.parse(d.json).name)).toEqual(["Dinnerbone", "Notch"]);
    const next = await raptr.call("database_find", {
      id,
      collection: "players",
      filter: '{"coins": {"$gt": 500}}',
      sort: '{"name": 1}',
      limit: 2,
      offset: 2,
    });
    expect(next).toMatchObject({ offset: 2, more: false });
    expect(next.documents.map((d) => JSON.parse(d.json).name)).toEqual(["jeb_"]);
    const piped = await raptr.call("database_find", {
      id,
      collection: "players",
      pipeline: '[{"$match": {"coins": {"$gt": 500}}}, {"$sort": {"name": 1}}]',
      limit: 1,
      offset: 1,
    });
    expect(piped).toMatchObject({ offset: 1, more: true });
    expect(JSON.parse(piped.documents[0]?.json ?? "{}").name).toBe("Notch");
    const counted = await raptr.call("database_find", {
      id,
      collection: "players",
      pipeline: '[{"$match": {"rank": "default"}}, {"$count": "n"}]',
    });
    expect(JSON.parse(counted.documents[0]?.json ?? "{}")).toEqual({ n: 2 });
    const out = await raptr
      .call("database_find", { id, collection: "players", pipeline: '[{"$out": "copy"}]' })
      .catch((e) => e);
    expect((out as RpcError).message).toMatch(/read-only/);

    const asked = await raptr
      .call("database_document_delete", {
        id,
        collection: "players",
        document_id: added.document_id,
      })
      .catch((e) => e);
    expect((asked as RpcError).needsConfirm).toBe(true);
    await raptr.call("database_document_delete", {
      id,
      collection: "players",
      document_id: added.document_id,
      confirm: true,
    });
    expect((await raptr.call("database_tables", { id }))[1]?.rows_estimate).toBe(3);
    const ops = await raptr.call("database_queries", { id });
    expect(ops[0]?.query).toMatch(/"find"/);
  });

  it("makes MySQL databases like MariaDB's, and sets plugins up only for their engines", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const my = await raptr.call("database_create", {
      label: "litebans",
      server: "smp",
      engine: "mysql",
    });
    expect(my).toMatchObject({ id: "mysql/smp_litebans", engine: "mysql" });
    const host = (await raptr.call("db_hosts_list")).find((h) => h.id === "mysql");
    expect(host).toMatchObject({ name: "MySQL", port: 14306, memory_mb: 512, version: "8.4" });
    const second = await raptr.call("db_host_create", { engine: "mysql" });
    expect(second).toMatchObject({ id: "mysql-2", port: 14307 });
    const conn = await raptr.call("database_connection", {
      id: "mysql/smp_litebans",
      server: "smp",
    });
    expect(conn.url).toBe("mysql://smp_litebans@127.0.0.1:14306/smp_litebans");
    expect(conn.variables).toContain("LITEBANS_DB_PASSWORD");
    const updates = await raptr.call("db_host_updates", { id: "mysql" });
    expect(updates).toMatchObject({ version: "8.4", release: "8.4.11" });

    // The browser treats it like MariaDB.
    const missing = await raptr
      .call("database_query", { id: "mysql/smp_litebans", sql: "SELECT * FROM `missing`" })
      .catch((e) => e);
    expect((missing as RpcError).message).toMatch(/Table 'smp_litebans\.missing' doesn't exist/);
    const reader = await raptr.call("database_reader_add", { id: "mysql/smp_litebans" });
    expect(reader.url).toMatch(/^mysql:\/\/smp_litebans_ro@127\.0\.0\.1:14306\/smp_litebans$/);

    // Each plugin says which engines it works with.
    const plugins = await raptr.call("database_plugins", { server: "smp" });
    const engines = Object.fromEntries(plugins.map((p) => [p.id, p.engines]));
    expect(engines.luckperms).toEqual(["mariadb", "mysql", "postgres", "mongodb"]);
    expect(engines.litebans).toEqual(["mariadb", "mysql", "postgres"]);
    expect(engines.coreprotect).toEqual(["mariadb", "mysql"]);
    expect(engines.plan).toEqual(["mariadb", "mysql"]);
    const used = await raptr.call("database_use_plugin", {
      id: "mysql/smp_litebans",
      server: "smp",
      plugin: "litebans",
      confirm: true,
    });
    expect(used.message).toBeTruthy();
    await raptr.call("database_create", { label: "plan", server: "smp", engine: "postgres" });
    const refused = await raptr
      .call("database_use_plugin", {
        id: "postgres/smp_plan",
        server: "smp",
        plugin: "plan",
        start_empty: true,
        confirm: true,
      })
      .catch((e) => e);
    expect((refused as RpcError).message).toBe(
      "Plan works with MariaDB or MySQL databases, and postgres/smp_plan is a PostgreSQL one. Make a MariaDB database for it.",
    );

    // Other computers: MySQL's own TLS form, from port 34306.
    const saved = await raptr.call("db_host_reach_set", {
      id: "mysql",
      mode: "lan",
      allow: [{ address: "192.168.1.0/24", note: "" }],
      confirm: true,
    });
    expect(saved.reach.port).toBe(34306);
    const c = saved.reach.connections[0];
    expect(c?.url).toMatch(
      /^mysql:\/\/smp_litebans@[^/]+:34306\/smp_litebans\?ssl-mode=VERIFY_IDENTITY&ssl-ca=raptr-mysql-ca\.pem$/,
    );
    expect(c?.command).toMatch(
      /^mysql --host=\S+ --port=34306 --user=smp_litebans --password --ssl-ca=raptr-mysql-ca\.pem --ssl-mode=VERIFY_IDENTITY smp_litebans$/,
    );
    expect((await raptr.call("db_host_ca", { id: "mysql" })).file_name).toBe("raptr-mysql-ca.pem");
  });

  it("watches a database host's health and follows its backups", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const events: Event[] = [];
    raptr.subscribe((e) => events.push(e), { console: false, stats: true });
    const m = await raptr.call("db_host_metrics", { id: "mariadb" });
    expect(m).toMatchObject({ id: "mariadb", state: "running", memory_limit_mb: 512 });
    expect(m.connections).toBeLessThan(m.max_connections ?? 0);
    expect(m.databases.map((d) => d.name)).toEqual(["smp_luckperms"]);
    // Watched: samples follow (a few, with delays off).
    for (let i = 0; i < 20 && !events.some((e) => e.type === "db_host_stats"); i++) await settle();
    expect(events.some((e) => e.type === "db_host_stats" && e.id === "mariadb")).toBe(true);
    // A backup is told as a job, to its end.
    await raptr.call("db_host_backup", { id: "mariadb" });
    const jobs = events.flatMap((e) => (e.type === "database_job" ? [e.job] : []));
    expect(jobs.map((j) => [j.kind, j.state])).toEqual([
      ["backup", "running"],
      ["backup", "done"],
    ]);
    // Stopping it is a state event and an activity entry.
    await raptr.call("db_host_power", { id: "mariadb", action: "stop" });
    for (
      let i = 0;
      i < 20 && !events.some((e) => e.type === "db_host_state" && e.state === "stopped");
      i++
    )
      await settle();
    const activity = await raptr.call("db_host_activity", { id: "mariadb" });
    expect(activity[0]).toMatchObject({ kind: "power", text: "Stopped" });
    expect(activity.some((e) => e.kind === "alert")).toBe(true);
    const stopped = await raptr.call("db_host_metrics", { id: "mariadb" });
    expect(stopped).toMatchObject({ state: "stopped", cpu_percent: null, connections: null });
    const doctor = await raptr.call("doctor");
    expect(doctor.find((c) => c.title === "MariaDB: answers")?.status).toBe("ok");
  });

  it("updates a database host, moves it to a newer version and goes back", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const done = async () => {
      for (let i = 0; i < 200; i++) {
        const u = await raptr.call("db_host_updates", { id: "mariadb" });
        if (u.progress && u.progress.state !== "running") return u;
        await settle();
      }
      throw new Error("the update didn't end");
    };
    const before = await raptr.call("db_host_updates", { id: "mariadb" });
    expect(before).toMatchObject({ release: "11.4.13", patch: "11.4.14", majors: ["11.8"] });
    const asked = await raptr.call("db_host_update", { id: "mariadb" }).catch((e) => e);
    expect((asked as RpcError).needsConfirm).toBe(true);
    // Any update needs the SMP stopped: what it wrote meanwhile would be lost on a rollback.
    const running = await raptr
      .call("db_host_update", { id: "mariadb", confirm: true })
      .catch((e) => e);
    expect((running as RpcError).message).toMatch(/Stop Survival SMP first.*update it to/);
    await raptr.call("stop", { id: "smp" });
    for (
      let i = 0;
      i < 100 && (await raptr.call("server_status", { id: "smp" })).state !== "stopped";
      i++
    )
      await settle();
    const started = await raptr.call("db_host_update", { id: "mariadb", confirm: true });
    expect(started).toMatchObject({ from: "11.4.13", to: "11.4.14", major: false });
    const patched = await done();
    expect(patched.release).toBe("11.4.14");
    expect(patched.patch).toBeNull();
    expect(patched.progress?.steps.at(-1)).toBe("Updated to 11.4.14");
    const backups = await raptr.call("db_host_backups", { id: "mariadb" });
    expect(backups[0]?.label).toBe("Before update to 11.4.14");

    await raptr.call("db_host_update", { id: "mariadb", to: "11.8", confirm: true });
    const moved = await done();
    expect(moved).toMatchObject({ version: "11.8", release: "11.8.9", majors: [] });
    expect(moved.go_back?.version).toBe("11.4");
    const back = await raptr.call("db_host_go_back", { id: "mariadb", confirm: true });
    expect(back.message).toMatch(/back on 11.4.14/);
    const after = await raptr.call("db_host_updates", { id: "mariadb" });
    expect(after).toMatchObject({ version: "11.4", release: "11.4.14", go_back: null });
  });

  it("opens a database host to other computers only with a list, TLS and a yes", async () => {
    engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const off = await raptr.call("db_host_reach", { id: "mariadb" });
    expect(off).toMatchObject({ mode: "off", listening: false, require_tls: true });
    const empty = await raptr
      .call("db_host_reach_set", { id: "mariadb", mode: "lan" })
      .catch((e) => e);
    expect(String(empty.message)).toMatch(/Add who may connect/);
    const lan = {
      id: "mariadb",
      mode: "lan" as const,
      allow: [{ address: "192.168.1.0/24", note: "Home" }],
    };
    const asked = await raptr.call("db_host_reach_set", lan).catch((e) => e);
    expect(asked).toBeInstanceOf(RpcError);
    const saved = await raptr.call("db_host_reach_set", { ...lan, confirm: true });
    expect(saved.reach).toMatchObject({ mode: "lan", port: 33306, listening: true, has_ca: true });
    expect(saved.reach.connections[0]?.url).toMatch(/sslMode=verify-full/);
    expect((await raptr.call("db_hosts_list"))[0]?.reach).toBe("lan");
    const outside = await raptr
      .call("db_host_reach_set", {
        ...lan,
        allow: [{ address: "203.0.113.7", note: "" }],
        confirm: true,
      })
      .catch((e) => e);
    expect(String(outside.message)).toMatch(/isn't on a local network/);
    const inside = await raptr
      .call("db_host_reach_set", {
        ...lan,
        allow: [{ address: "192.168.1.5/24", note: "" }],
        confirm: true,
      })
      .catch((e) => e);
    expect(String(inside.message)).toMatch(/Did you mean 192.168.1.0\/24/);
    const everyone = {
      id: "mariadb",
      mode: "internet" as const,
      allow: [{ address: "0.0.0.0/0", note: "" }],
      confirm: true,
    };
    expect(
      String((await raptr.call("db_host_reach_set", everyone).catch((e) => e)).message),
    ).toMatch(/a large part of the internet/);
    // Two halves are everyone too.
    const halves = {
      ...everyone,
      allow: [
        { address: "0.0.0.0/1", note: "" },
        { address: "128.0.0.0/1", note: "" },
      ],
    };
    expect(String((await raptr.call("db_host_reach_set", halves).catch((e) => e)).message)).toMatch(
      /a large part of the internet/,
    );
    const open = await raptr.call("db_host_reach_set", { ...everyone, everyone: true });
    expect(open.reach).toMatchObject({ mode: "internet", require_tls: true });
    const closed = await raptr.call("db_host_reach_set", { id: "mariadb", mode: "off" });
    expect(closed.reach.listening).toBe(false);
    expect(closed.reach.allow).toHaveLength(1);
    const ca = await raptr.call("db_host_ca", { id: "mariadb" });
    expect(ca.pem).toMatch(/BEGIN CERTIFICATE/);
    expect(ca.file_name).toBe("raptr-mariadb-ca.pem");
  });
});
