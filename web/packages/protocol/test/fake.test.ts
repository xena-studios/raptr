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
    await raptr.call("database_delete", { id: "valkey-smp-cache/smp_cache", confirm: true });
    const after = await raptr.call("db_hosts_list");
    expect(after.some((h) => h.id === "valkey-smp-cache")).toBe(false);
  });
});
