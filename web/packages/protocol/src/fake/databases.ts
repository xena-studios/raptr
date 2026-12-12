// The fake engine's databases: MariaDB, PostgreSQL and Valkey hosts in made-up
// containers, their databases, links to servers, passwords, logs and backups, all in
// memory. Like the real one, each Valkey database gets a host of its own.

import type { Event, MethodName, Methods } from "../gen/protocol";
import { ErrorCode, RpcError } from "../transport";

type Result<M extends MethodName> = Methods[M]["result"];
type Params<M extends MethodName> = Methods[M]["params"];
type Host = Result<"db_hosts_list">[number];
type HostState = Host["state"];
type Engine = Host["engine"];

/** What each engine is like: its name, version, port inside and first port here,
 *  default memory, URL scheme and variables (the first of its kind also unprefixed). */
const ENGINES: Record<
  Engine,
  {
    name: string;
    version: string;
    port: number;
    firstPort: number;
    memory: number;
    scheme: string;
    variables: string[];
    ready: string;
  }
> = {
  mariadb: {
    name: "MariaDB",
    version: "11.4",
    port: 3306,
    firstPort: 13306,
    memory: 512,
    scheme: "mysql",
    variables: ["DB_HOST", "DB_PORT", "DB_NAME", "DB_USER", "DB_PASSWORD", "DATABASE_URL"],
    ready: "mariadbd: ready for connections.",
  },
  postgres: {
    name: "PostgreSQL",
    version: "17",
    port: 5432,
    firstPort: 15432,
    memory: 512,
    scheme: "postgres",
    variables: ["DB_HOST", "DB_PORT", "DB_NAME", "DB_USER", "DB_PASSWORD", "DATABASE_URL"],
    ready: "database system is ready to accept connections",
  },
  valkey: {
    name: "Valkey",
    version: "8.1",
    port: 6379,
    firstPort: 16379,
    memory: 128,
    scheme: "redis",
    variables: ["REDIS_HOST", "REDIS_PORT", "REDIS_USER", "REDIS_PASSWORD", "REDIS_URL"],
    ready: "Ready to accept connections tcp",
  },
};
type Backup = Result<"db_host_backups">[number];

interface FakeHost extends Omit<Host, "databases" | "size_bytes"> {
  backups: Backup[];
  logs: string[];
}

interface FakeLink {
  server: string;
  label: string;
  plugins: string[];
}

interface FakeDatabase {
  host: string;
  name: string;
  user: string;
  password: string;
  links: FakeLink[];
  size_bytes: number;
  created: string;
}

/** What the fake engine tells the databases about its servers. */
export interface DatabaseWorld {
  /** A server's name and how it runs; throws when there's none. */
  server(id: string): { name: string; egg: string; runtime: "native" | "container" };
  emit(event: Event): void;
  later(ms: number, run: () => void): void;
}

/** Plugins whose database settings Raptr knows how to write. */
const PLUGINS = [
  { id: "luckperms", name: "LuckPerms", can_move_data: true },
  { id: "coreprotect", name: "CoreProtect", can_move_data: false },
];

const ago = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();
const backupName = (iso: string, auto: boolean) =>
  `${iso.slice(0, 19).replace("T", "_").replaceAll(":", "-")}${auto ? "-auto" : ""}`;

function password(): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
  let out = "";
  for (let i = 0; i < 32; i++) out += chars[Math.floor(Math.random() * chars.length)];
  return out;
}

function failed(text: string): RpcError {
  return new RpcError(ErrorCode.Failed, text);
}

export class FakeDatabases {
  private readonly hosts = new Map<string, FakeHost>();
  private readonly dbs = new Map<string, FakeDatabase>();
  /** Plugins installed on each server, and whether they have data of their own. */
  private readonly installed = new Map<string, Map<string, { local: boolean }>>();

  constructor(private readonly world: DatabaseWorld) {
    const host = this.makeHost("MariaDB", 512, "mariadb");
    host.state = "running";
    host.created = ago(24 * 9);
    host.logs = [
      "2026-12-03 09:12:01 0 [Note] Starting MariaDB 11.4.4-MariaDB source revision as process 1",
      "2026-12-03 09:12:01 0 [Note] InnoDB: Number of transaction pools: 1",
      "2026-12-03 09:12:02 0 [Note] InnoDB: Buffer pool(s) load completed",
      "2026-12-03 09:12:02 0 [Note] mariadbd: ready for connections.",
      "Version: '11.4.4-MariaDB'  socket: '/run/mysqld/mysqld.sock'  port: 3306  mariadb.org binary distribution",
    ];
    host.backups = [
      this.backup(6, true, 182_000),
      this.backup(30, true, 141_000),
      this.backup(54, false, 2_400_000, "Before update to 11.4.4"),
    ];
    this.dbs.set("mariadb/smp_luckperms", {
      host: host.id,
      name: "smp_luckperms",
      user: "smp_luckperms",
      password: password(),
      links: [{ server: "smp", label: "luckperms", plugins: ["luckperms"] }],
      size_bytes: 3_276_800,
      created: ago(24 * 9),
    });
    this.installed.set("smp", new Map([["luckperms", { local: false }]]));
  }

  /** Forget a deleted server's links (its databases stay). */
  serverDeleted(id: string): void {
    for (const db of this.dbs.values()) db.links = db.links.filter((l) => l.server !== id);
    this.installed.delete(id);
  }

  private backup(hours: number, automatic: boolean, added: number, label: string | null = null) {
    const created = ago(hours);
    return {
      name: backupName(created, automatic),
      created,
      size: 3_400_000,
      automatic,
      added,
      label,
      locations: ["local"],
      legacy: false,
    } satisfies Backup;
  }

  private makeHost(name: string, memory: number, engine: Engine, idBase?: string): FakeHost {
    const spec = ENGINES[engine];
    // Like the real one: named after the engine, whatever it's called.
    const base = idBase ?? engine;
    let id = base;
    for (let n = 2; this.hosts.has(id); n++) id = `${base}-${n}`;
    const ports = [...this.hosts.values()].filter((h) => h.engine === engine).map((h) => h.port);
    const host: FakeHost = {
      id,
      name,
      engine,
      version: spec.version,
      port: ports.length ? Math.max(...ports) + 1 : spec.firstPort,
      memory_mb: memory,
      keep_running: false,
      state: "stopped",
      last_error: null,
      created: new Date().toISOString(),
      backups: [],
      logs: [],
    };
    this.hosts.set(id, host);
    return host;
  }

  private host(id: string): FakeHost {
    const host = this.hosts.get(id);
    if (!host) throw failed(`no database host "${id}"; call db_hosts_list to see them`);
    return host;
  }

  private db(id: string): FakeDatabase {
    const db = this.dbs.get(id);
    if (!db) throw failed(`no database "${id}"; call databases_list to see them`);
    return db;
  }

  private view(h: FakeHost): Host {
    const { backups: _, logs: __, ...rest } = h;
    const mine = [...this.dbs.values()].filter((d) => d.host === h.id);
    return {
      ...rest,
      databases: mine.length,
      size_bytes: mine.reduce((n, d) => n + d.size_bytes, 0) + 98_000_000,
    };
  }

  private dbView(id: string, d: FakeDatabase): Result<"databases_list">[number] {
    const host = this.host(d.host);
    return {
      id,
      host: d.host,
      host_name: host.name,
      engine: host.engine,
      name: d.name,
      user: d.user,
      links: d.links.map((l) => ({
        ...l,
        server_name: this.serverName(l.server),
      })),
      size_bytes: d.size_bytes,
      created: d.created,
    };
  }

  private serverName(id: string): string {
    try {
      return this.world.server(id).name;
    } catch {
      return id;
    }
  }

  private changed(): void {
    this.world.emit({ type: "databases_changed" });
  }

  private setState(h: FakeHost, state: HostState): void {
    h.state = state;
    const line = state === "running" ? ENGINES[h.engine].ready : `[raptr] state: ${state}`;
    h.logs.push(`${new Date().toISOString().slice(0, 19).replace("T", " ")} 0 [Note] ${line}`);
    this.changed();
  }

  private needsConfirm(confirm: boolean | undefined, what: string): void {
    if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, what);
  }

  private start(h: FakeHost): void {
    if (h.state === "no_engine")
      throw failed("No container engine is running. Start Docker, or pick one in Settings.");
    if (h.state === "data_gone") throw failed("Its data is gone. Restore its newest backup first.");
    if (h.state === "running" || h.state === "starting") return;
    this.setState(h, "starting");
    this.world.later(900, () => h.state === "starting" && this.setState(h, "running"));
  }

  private stop(h: FakeHost, then?: () => void): void {
    if (h.state !== "running" && h.state !== "starting") {
      then?.();
      return;
    }
    this.setState(h, "stopping");
    this.world.later(700, () => {
      if (h.state === "stopping") this.setState(h, "stopped");
      then?.();
    });
  }

  // Methods ------------------------------------------------------------------------

  hostsList(): Result<"db_hosts_list"> {
    return [...this.hosts.values()].map((h) => this.view(h));
  }

  hostCreate({ name, engine, memory_mb }: Params<"db_host_create">): Result<"db_host_create"> {
    const e = engine ?? "mariadb";
    const host = this.makeHost(name?.trim() || ENGINES[e].name, memory_mb ?? ENGINES[e].memory, e);
    host.backups = [];
    this.changed();
    this.start(host);
    return this.view(host);
  }

  hostPower({ id, action }: Params<"db_host_power">): Result<"db_host_power"> {
    const h = this.host(id);
    if (action === "start") this.start(h);
    else if (action === "stop") this.stop(h);
    else this.stop(h, () => this.start(h));
    const done = { start: "Starting", stop: "Stopping", restart: "Restarting" }[action];
    return { message: `${done} ${h.name}.` };
  }

  hostSettings({
    id,
    memory_mb,
    keep_running,
  }: Params<"db_host_settings">): Result<"db_host_settings"> {
    const h = this.host(id);
    if (memory_mb != null) {
      const least = h.engine === "valkey" ? 64 : 256;
      if (memory_mb < least) throw failed(`Give it at least ${least} MB.`);
      h.memory_mb = memory_mb;
    }
    if (keep_running != null) h.keep_running = keep_running;
    this.changed();
    return {
      message:
        memory_mb != null && h.state === "running" ? "Saved. Used from its next start." : "Saved.",
    };
  }

  hostDelete({ id, confirm }: Params<"db_host_delete">): Result<"db_host_delete"> {
    const h = this.host(id);
    this.needsConfirm(confirm, `Delete ${h.name} and every database in it?`);
    this.hosts.delete(id);
    for (const [key, d] of this.dbs) if (d.host === id) this.dbs.delete(key);
    this.changed();
    return { message: `Deleted ${h.name}. A final backup is kept for 30 days.` };
  }

  hostLogs({ id, lines }: Params<"db_host_logs">): Result<"db_host_logs"> {
    return this.host(id).logs.slice(-(lines ?? 200));
  }

  hostBackups({ id }: Params<"db_host_backups">): Result<"db_host_backups"> {
    return [...this.host(id).backups];
  }

  hostBackup({ id }: Params<"db_host_backup">): Result<"db_host_backup"> {
    const h = this.host(id);
    if (h.state !== "running") throw failed(`${h.name} isn't running. Start it first.`);
    const b = this.backup(0, false, 96_000);
    h.backups.unshift(b);
    this.changed();
    return b;
  }

  hostRestore({ id, backup, confirm }: Params<"db_host_restore">): Result<"db_host_restore"> {
    const h = this.host(id);
    const b = h.backups.find((x) => x.name === backup);
    if (!b) throw failed(`no backup "${backup}"; call db_host_backups to see them`);
    this.needsConfirm(confirm, `Put ${h.name}'s databases back as they were?`);
    if (h.state === "data_gone") {
      h.state = "stopped";
      this.start(h);
    } else h.backups.unshift(this.backup(0, true, 12_000, "Before restore"));
    this.changed();
    return { message: `Restored ${h.name} from ${new Date(b.created).toLocaleString()}.` };
  }

  hostKeepData({ id }: Params<"db_host_keep_data">): Result<"db_host_keep_data"> {
    const h = this.host(id);
    if (h.state !== "data_gone") throw failed(`${h.name}'s data isn't gone.`);
    h.state = "stopped";
    this.start(h);
    this.changed();
    return { message: "Kept its data, and it's running." };
  }

  list({ server }: Params<"databases_list">): Result<"databases_list"> {
    return [...this.dbs]
      .filter(([, d]) => !server || d.links.some((l) => l.server === server))
      .map(([id, d]) => this.dbView(id, d));
  }

  create({ host, engine, label, server }: Params<"database_create">): Result<"database_create"> {
    if (!/^[A-Za-z0-9_]{1,32}$/.test(label))
      throw new RpcError(ErrorCode.InvalidParams, "Use letters, digits and _ in the name.");
    const lower = label.toLowerCase();
    if (server) this.world.server(server);
    const name = server ? `${server}_${lower}` : lower;
    if (server && this.list({ server }).some((d) => d.links.some((l) => l.label === lower)))
      throw failed(`This server already has a database called ${lower}.`);
    let h: FakeHost | undefined;
    if (host) {
      h = this.host(host);
      if (engine && engine !== h.engine)
        throw failed(`${h.name} is a ${ENGINES[h.engine].name} host, not ${ENGINES[engine].name}.`);
      if (h.engine === "valkey" && [...this.dbs.values()].some((d) => d.host === h?.id))
        throw failed(`${h.name} already holds a database, and a Valkey host holds one.`);
    } else {
      const e = engine ?? "mariadb";
      h =
        e === "valkey"
          ? this.makeHost(`Valkey ${name}`, 128, e, `valkey-${name.replaceAll("_", "-")}`)
          : ([...this.hosts.values()].find((x) => x.engine === e) ??
            this.makeHost(ENGINES[e].name, ENGINES[e].memory, e));
    }
    const id = `${h.id}/${name}`;
    if (this.dbs.has(id)) throw failed(`There's already a database called ${name}.`);
    this.dbs.set(id, {
      host: h.id,
      name,
      user: name,
      password: password(),
      links: server ? [{ server, label: lower, plugins: [] }] : [],
      size_bytes: 49_152,
      created: new Date().toISOString(),
    });
    this.start(h);
    this.changed();
    return this.dbView(id, this.db(id));
  }

  delete({ id, confirm }: Params<"database_delete">): Result<"database_delete"> {
    const d = this.db(id);
    this.needsConfirm(confirm, `Delete ${d.name} and everything in it?`);
    this.dbs.delete(id);
    // A Valkey host is its one database's.
    if (this.host(d.host).engine === "valkey") this.hosts.delete(d.host);
    this.changed();
    return { message: `Deleted ${d.name}. Its host was backed up first.` };
  }

  link({ id, server, label }: Params<"database_link">): Result<"database_link"> {
    const d = this.db(id);
    const name = this.world.server(server).name;
    if (d.links.some((l) => l.server === server)) throw failed(`${name} already uses ${d.name}.`);
    const as = (label?.trim() || d.name).toLowerCase();
    if (!/^[a-z0-9_]+$/.test(as))
      throw new RpcError(ErrorCode.InvalidParams, "Use letters, digits and _ in the name.");
    d.links.push({ server, label: as, plugins: [] });
    this.changed();
    return { message: `${name} uses ${d.name} from its next start.` };
  }

  unlink({ id, server }: Params<"database_unlink">): Result<"database_unlink"> {
    const d = this.db(id);
    d.links = d.links.filter((l) => l.server !== server);
    this.changed();
    return { message: `${this.serverName(server)} no longer uses ${d.name}. The database stays.` };
  }

  connection({ id, server }: Params<"database_connection">): Result<"database_connection"> {
    const d = this.db(id);
    const h = this.host(d.host);
    const spec = ENGINES[h.engine];
    const inContainer = server ? this.world.server(server).runtime === "container" : false;
    const address = inContainer ? `db-${h.id}` : "127.0.0.1";
    const port = inContainer ? spec.port : h.port;
    let variables: string[] = [];
    if (server) {
      const links = this.list({ server }).flatMap((x) =>
        x.links
          .filter((l) => l.server === server)
          .map((l) => ({ id: x.id, label: l.label, engine: x.engine })),
      );
      const link = links.find((l) => l.id === id);
      if (link) {
        const prefix = link.label.toUpperCase();
        variables = spec.variables.map((k) => `${prefix}_${k}`);
        // The first of its kind (SQL, or Valkey) also gets them unprefixed.
        const kind = (e: Engine) => ENGINES[e].variables[0];
        if (links.find((l) => kind(l.engine) === kind(h.engine))?.id === id)
          variables.push(...spec.variables);
      }
    }
    const at = `${d.user}@${address}:${port}`;
    return {
      host: address,
      port,
      database: d.name,
      user: d.user,
      url: h.engine === "valkey" ? `redis://${at}` : `${spec.scheme}://${at}/${d.name}`,
      variables,
    };
  }

  password({ id, confirm }: Params<"database_password">): Result<"database_password"> {
    const d = this.db(id);
    this.needsConfirm(confirm, `Show ${d.name}'s password?`);
    return { password: d.password };
  }

  rotate({ id }: Params<"database_password_rotate">): Result<"database_password_rotate"> {
    const d = this.db(id);
    d.password = password();
    this.changed();
    return {
      message: d.links.length
        ? `New password set. Its servers get it at their next start.`
        : "New password set.",
    };
  }

  plugins({ server }: Params<"database_plugins">): Result<"database_plugins"> {
    const s = this.world.server(server);
    if (!s.egg.startsWith("minecraft/")) return [];
    const have = this.installed.get(server);
    const used = new Map<string, string>();
    for (const [id, d] of this.dbs)
      for (const l of d.links) if (l.server === server) for (const p of l.plugins) used.set(p, id);
    return PLUGINS.map((p) => ({
      ...p,
      installed: have?.has(p.id) ?? false,
      has_local_data: have?.get(p.id)?.local ?? false,
      database: used.get(p.id) ?? null,
    }));
  }

  usePlugin({
    id,
    server,
    plugin,
    confirm,
  }: Params<"database_use_plugin">): Result<"database_use_plugin"> {
    const d = this.db(id);
    const p = PLUGINS.find((x) => x.id === plugin);
    if (!p) throw failed(`Raptr doesn't know ${plugin}'s settings.`);
    const link = d.links.find((l) => l.server === server);
    if (!link) throw failed(`${d.name} isn't linked to ${this.serverName(server)}.`);
    this.needsConfirm(confirm, `Switch ${p.name} to ${d.name}?`);
    for (const other of this.dbs.values())
      for (const l of other.links)
        if (l.server === server) l.plugins = l.plugins.filter((x) => x !== plugin);
    link.plugins.push(plugin);
    const local = this.installed.get(server)?.get(plugin);
    const moved = local?.local && p.can_move_data;
    if (local) local.local = false;
    this.changed();
    return {
      message: moved
        ? `${p.name} uses ${d.name} now, with its data moved across.`
        : `${p.name} uses ${d.name} from the server's next start.`,
    };
  }
}
