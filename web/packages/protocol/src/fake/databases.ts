// The fake engine's databases: MariaDB, MySQL, PostgreSQL, Valkey and MongoDB hosts in made-up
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
    /** Its versions and their tested releases, oldest first (the first: new hosts'). */
    lines: { line: string; releases: string[] }[];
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
    lines: [
      { line: "11.4", releases: ["11.4.13", "11.4.14"] },
      { line: "11.8", releases: ["11.8.8", "11.8.9"] },
    ],
  },
  mysql: {
    name: "MySQL",
    version: "8.4",
    port: 3306,
    firstPort: 14306,
    memory: 512,
    scheme: "mysql",
    variables: ["DB_HOST", "DB_PORT", "DB_NAME", "DB_USER", "DB_PASSWORD", "DATABASE_URL"],
    ready: "/usr/sbin/mysqld: ready for connections.",
    // One line so far: no major moves.
    lines: [{ line: "8.4", releases: ["8.4.10", "8.4.11"] }],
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
    lines: [
      { line: "17", releases: ["17.11", "17.12"] },
      { line: "18", releases: ["18.6", "18.7"] },
    ],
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
    lines: [
      { line: "8.1", releases: ["8.1.10", "8.1.11"] },
      { line: "9.1", releases: ["9.1.2", "9.1.3"] },
    ],
  },
  mongodb: {
    name: "MongoDB",
    version: "8.0",
    port: 27017,
    firstPort: 19017,
    memory: 512,
    scheme: "mongodb",
    variables: [
      "DB_HOST",
      "DB_PORT",
      "DB_NAME",
      "DB_USER",
      "DB_PASSWORD",
      "DATABASE_URL",
      "MONGODB_URI",
    ],
    ready: "Waiting for connections",
    lines: [
      { line: "8.0", releases: ["8.0.34", "8.0.38"] },
      { line: "9.0", releases: ["9.0.4", "9.0.8"] },
    ],
  },
};
type Backup = Result<"db_host_backups">[number];
type Updates = Result<"db_host_updates">;
type Progress = NonNullable<Updates["progress"]>;
type Job = Result<"database_jobs">[number];
type Entry = Result<"db_host_activity">[number];
type Metrics = Result<"db_host_metrics">;
type HeldIn = Result<"database_backups">[number];

/** How long a finished import or export stays listed, like the engine. */
const KEEP_JOBS_MS = 10 * 60_000;

interface FakeHost extends Omit<Host, "databases" | "size_bytes" | "reach"> {
  backups: Backup[];
  logs: string[];
  /** Newest first, like the engine's. */
  activity: Entry[];
  /** When it last started (ms). */
  startedAt: number;
  /** Its latest update. */
  update?: Progress;
  /** What it ran before a major move, kept 7 days for Go back. */
  previous?: { version: string; release: string; until: string };
  access: FakeReach;
}

type Reach = Result<"db_host_reach">;
type ReachMode = Reach["mode"];

/** A host's setting for other computers, like the engine's (`databases::reach`). */
interface FakeReach {
  mode: ReachMode;
  port: number;
  allow: Reach["allow"];
  require_tls: boolean;
  upnp: boolean;
  names: string[];
  refused: number;
  has_ca: boolean;
  recent: Reach["recent"];
}

/** This computer's made-up address on its network. */
const LAN_IP = "192.168.1.20";

/** An allowlist entry read like the engine reads it: its normal form, whether it's on a
 *  local network, and whether it's everyone; or why it won't do. */
function readNet(
  text: string,
): { net: string; local: boolean; everyone: boolean; size: { v4: number; v6: number } } | string {
  const t = text.trim();
  const bad = `"${t}" isn't an address or a network. Write one like 192.168.1.20, 192.168.1.0/24 or 2001:db8::/32.`;
  const [addr, prefixText, more] = t.split("/");
  if (more !== undefined || !addr) return bad;
  const v4 = addr.match(/^(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/);
  if (v4) {
    const octets = v4.slice(1).map(Number);
    if (octets.some((o) => o > 255)) return bad;
    const prefix = prefixText === undefined ? 32 : Number(prefixText);
    if (!/^\d{1,2}$/.test(prefixText ?? "32") || prefix > 32) return bad;
    const n = octets.reduce((a, o) => a * 256 + o, 0);
    const base = Math.floor(n / 2 ** (32 - prefix)) * 2 ** (32 - prefix);
    const text4 = [24, 16, 8, 0].map((s) => Math.floor(base / 2 ** s) % 256).join(".");
    const net = prefix === 32 ? text4 : `${text4}/${prefix}`;
    if (base !== n)
      return `"${t}" has an address inside the network, not the network itself. Did you mean ${net}?`;
    const [a = 0, b = 0] = octets;
    const inLocal =
      a === 10 ||
      (a === 172 && b >= 16 && b < 32) ||
      (a === 192 && b === 168) ||
      (a === 100 && b >= 64 && b < 128) ||
      (a === 169 && b === 254) ||
      a === 127;
    const wideEnough = prefix >= (a === 10 || a === 127 ? 8 : a === 172 ? 12 : a === 100 ? 10 : 16);
    const local4 = inLocal && wideEnough;
    return {
      net,
      local: local4,
      everyone: prefix === 0,
      size: { v4: local4 ? 0 : 2 ** (32 - prefix), v6: 0 },
    };
  }
  if (/^[0-9a-f:]+$/i.test(addr) && addr.includes(":")) {
    const prefix = prefixText === undefined ? 128 : Number(prefixText);
    if (!/^\d{1,3}$/.test(prefixText ?? "128") || prefix > 128) return bad;
    const lower = addr.toLowerCase();
    const net = prefix === 128 ? lower : `${lower}/${prefix}`;
    const local = /^f[cd]/.test(lower) || /^fe[89ab]/.test(lower) || lower === "::1";
    const local6 = local && prefix >= 7;
    return {
      net,
      local: local6,
      everyone: prefix === 0,
      size: { v4: 0, v6: local6 ? 0 : 2 ** (128 - prefix) },
    };
  }
  return bad;
}

/** Compares dotted versions by their numbers: 11.4.9 < 11.4.10. */
function newer(a: string, b: string): boolean {
  const x = a.split(".").map(Number);
  const y = b.split(".").map(Number);
  for (let i = 0; i < Math.max(x.length, y.length); i++)
    if ((x[i] ?? 0) !== (y[i] ?? 0)) return (x[i] ?? 0) > (y[i] ?? 0);
  return false;
}

/** How long one db_host_metrics keeps a host watched, like the engine. */
const WATCH_MS = 60_000;
/** Watched hosts are sampled this often (the engine: every 5 s). */
const SAMPLE_MS = 2000;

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
  server(id: string): {
    name: string;
    egg: string;
    runtime: "native" | "container";
    state: string;
  };
  /** The servers' backups that hold a database (not skipped), newest first. */
  serverBackups(db: string): HeldIn[];
  emit(event: Event): void;
  later(ms: number, run: () => void): void;
}

/** Plugins whose database settings Raptr knows how to write (plugins-db.yaml), and the
 *  engines it can set each up for. */
const SQL: Engine[] = ["mariadb", "mysql", "postgres"];
const MYSQL_ONLY: Engine[] = ["mariadb", "mysql"];
const PLUGINS: Pick<
  Result<"database_plugins">[number],
  "id" | "name" | "can_move_data" | "notes" | "engines"
>[] = [
  // LuckPerms takes MongoDB too.
  {
    id: "luckperms",
    name: "LuckPerms",
    can_move_data: true,
    notes: null,
    engines: [...SQL, "mongodb"],
  },
  {
    id: "coreprotect",
    name: "CoreProtect",
    can_move_data: false,
    notes: "https://github.com/PlayPro/CoreProtect/blob/master/docs/database-migration.md",
    engines: MYSQL_ONLY,
  },
  {
    id: "litebans",
    name: "LiteBans",
    can_move_data: false,
    notes: "https://gitlab.com/ruany/LiteBans/-/wikis/Importing#litebans",
    engines: SQL,
  },
  {
    id: "plan",
    name: "Plan",
    can_move_data: true,
    notes: "https://github.com/plan-player-analytics/Plan/wiki/Database-management",
    engines: MYSQL_ONLY,
  },
  {
    id: "advancedban",
    name: "AdvancedBan",
    can_move_data: false,
    notes: "https://github.com/DevLeoko/AdvancedBan/wiki",
    engines: MYSQL_ONLY,
  },
  {
    id: "cmi",
    name: "CMI",
    can_move_data: false,
    notes: "https://www.zrips.net/cmi/first-run/",
    engines: MYSQL_ONLY,
  },
];

/** "MariaDB, MySQL or PostgreSQL", like the engine's `engine_names`. */
function engineNames(engines: Engine[]): string {
  const names = engines.map((e) => ENGINES[e].name);
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} or ${names.at(-1)}` : names.join("");
}

const ago = (hours: number) => new Date(Date.now() - hours * 3_600_000).toISOString();
const backupName = (iso: string, auto: boolean) =>
  `${iso.slice(0, 19).replace("T", "_").replaceAll(":", "-")}${auto ? "-auto" : ""}`;

function password(): string {
  const chars = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
  let out = "";
  for (let i = 0; i < 32; i++) out += chars[Math.floor(Math.random() * chars.length)];
  return out;
}

/** Names the engines keep for themselves (as the engine's `reserved_name`). */
const RESERVED = [
  "mysql",
  "sys",
  "information_schema",
  "performance_schema",
  "postgres",
  "template0",
  "template1",
  "public",
  "none",
  "root",
  "healthcheck",
  "default",
];

/** MongoDB's own databases: reserved for MongoDB databases only. */
const MONGODB_RESERVED = ["admin", "local", "config"];

/** A blueprint database's name: `network_luckperms`. */
function dbName(blueprint: string, label: string): string {
  const base = blueprint
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_|_$/g, "");
  return `${base}_${label}`.slice(0, 32);
}

function failed(text: string): RpcError {
  return new RpcError(ErrorCode.Failed, text);
}

export class FakeDatabases {
  private readonly hosts = new Map<string, FakeHost>();
  private readonly dbs = new Map<string, FakeDatabase>();
  /** Plugins installed on each server, and whether they have data of their own. */
  private readonly installed = new Map<string, Map<string, { local: boolean }>>();
  private readonly jobs: (Job & { finished?: number })[] = [];
  private nextJob = 1;
  /** Watched hosts, until when (ms). */
  private readonly watched = new Map<string, number>();
  /** Hosts whose samples are being sent. */
  private readonly sampling = new Set<string>();

  constructor(private readonly world: DatabaseWorld) {
    const host = this.makeHost("MariaDB", 512, "mariadb");
    // An older patch release, so the host page offers its update.
    host.release = "11.4.13";
    host.state = "running";
    host.created = ago(24 * 9);
    host.logs = [
      "2026-12-03 09:12:01 0 [Note] Starting MariaDB 11.4.4-MariaDB source revision as process 1",
      "2026-12-03 09:12:01 0 [Note] InnoDB: Number of transaction pools: 1",
      "2026-12-03 09:12:02 0 [Note] InnoDB: Buffer pool(s) load completed",
      "2026-12-03 09:12:02 0 [Note] mariadbd: ready for connections.",
      "Version: '11.4.4-MariaDB'  socket: '/run/mysqld/mysqld.sock'  port: 3306  mariadb.org binary distribution",
    ];
    host.startedAt = Date.now() - 26 * 3_600_000;
    host.activity = [
      this.entry("alert", "The disk its data is on has room again: 182 GB free of 494 GB.", {
        hours: 30,
        event: "recovered",
      }),
      this.entry(
        "alert",
        "The disk its data is on is nearly full: 900 MB free of 494 GB. Free some space, or move the container engine's disk somewhere roomier.",
        { hours: 31, event: "alert" },
      ),
    ];
    host.activity.unshift(this.entry("power", "Started", { hours: 26, event: "start" }));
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
    this.installed.set(
      "smp",
      new Map([
        ["luckperms", { local: false }],
        ["coreprotect", { local: true }],
        ["plan", { local: true }],
        ["litebans", { local: false }],
      ]),
    );
  }

  /** A blueprint's database (`<blueprint>_<label>`), by blueprint and label. */
  private readonly fromBlueprints = new Map<string, string>();

  /** What a sync would do about one of a blueprint's databases on a server. */
  blueprintPreview(
    blueprint: string,
    label: string,
    server: string,
    plugins: string[],
  ): Result<"blueprint_preview">["databases"] {
    const id = this.fromBlueprints.get(`${blueprint}/${label}`) ?? this.linkedAs(server, label);
    const d = id ? this.dbs.get(id) : undefined;
    const link = d?.links.find((l) => l.server === server);
    const out: Result<"blueprint_preview">["databases"] = [];
    if (d && link && !this.fromBlueprints.has(`${blueprint}/${label}`))
      out.push({
        label,
        kind: "keep",
        text: `Use ${d.name} (already linked as ${label}) as the blueprint's ${label} database`,
      });
    else if (!d)
      out.push({
        label,
        kind: "make",
        text: `Make the ${label} database (MariaDB, called ${dbName(blueprint, label)}), shared by the blueprint's servers`,
      });
    else if (!link)
      out.push({
        label,
        kind: "link",
        text: `Link the blueprint's ${label} database (${d.name})`,
      });
    for (const p of plugins)
      if (!link?.plugins.includes(p))
        out.push({
          label,
          kind: "plugin",
          text: `Set ${PLUGINS.find((x) => x.id === p)?.name ?? p} up to use the ${label} database`,
        });
    return out;
  }

  /** A sync's databases: made once for the blueprint, then linked with its plugins set up. */
  blueprintSync(blueprint: string, label: string, server: string, plugins: string[]): void {
    const key = `${blueprint}/${label}`;
    let id = this.fromBlueprints.get(key) ?? this.linkedAs(server, label);
    if (id) this.fromBlueprints.set(key, id);
    if (!id || !this.dbs.has(id)) {
      const made = this.create({ label: dbName(blueprint, label) });
      if (!made) return;
      id = made.id;
      this.fromBlueprints.set(key, id);
    }
    const d = this.db(id);
    let link = d.links.find((l) => l.server === server);
    if (!link) {
      link = { server, label, plugins: [] };
      d.links.push(link);
    }
    for (const p of plugins) if (!link.plugins.includes(p)) link.plugins.push(p);
    this.changed();
  }

  /** The database a server already uses as `label`. */
  private linkedAs(server: string, label: string): string | undefined {
    return [...this.dbs].find(([, d]) =>
      d.links.some((l) => l.server === server && l.label === label),
    )?.[0];
  }

  /** The blueprint databases a server uses, for its blueprint status. */
  blueprintDatabases(server: string): Result<"blueprint_status">["databases"] {
    return [...this.fromBlueprints.values()].flatMap((id) => {
      const d = this.dbs.get(id);
      const link = d?.links.find((l) => l.server === server);
      if (!d || !link) return [];
      return [
        {
          label: link.label,
          database: id,
          name: d.name,
          engine: "MariaDB",
          plugins: link.plugins,
          shared_with: d.links
            .filter((l) => l.server !== server)
            .map((l) => this.serverName(l.server)),
        },
      ];
    });
  }

  /** Forget a deleted server's links (its databases stay). */
  serverDeleted(id: string): void {
    for (const db of this.dbs.values()) db.links = db.links.filter((l) => l.server !== id);
    this.installed.delete(id);
  }

  private backup(hours: number, automatic: boolean, added: number, label: string | null = null) {
    // Named by the second, like the real ones: never two of the same name.
    const taken = (name: string) =>
      [...this.hosts.values()].some((h) => h.backups.some((b) => b.name === name));
    let at = Date.now() - hours * 3_600_000;
    while (taken(backupName(new Date(at).toISOString(), automatic))) at -= 1000;
    const created = new Date(at).toISOString();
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
      release: spec.lines[0]?.releases.at(-1) ?? spec.version,
      port: ports.length ? Math.max(...ports) + 1 : spec.firstPort,
      memory_mb: memory,
      keep_running: false,
      state: "stopped",
      last_error: null,
      created: new Date().toISOString(),
      backups: [],
      logs: [],
      activity: [],
      startedAt: 0,
      access: {
        mode: "off",
        port: 0,
        allow: [],
        require_tls: true,
        upnp: false,
        names: [],
        refused: 0,
        has_ca: false,
        recent: [],
      },
    };
    this.hosts.set(id, host);
    return host;
  }

  private entry(
    kind: string,
    text: string,
    {
      hours = 0,
      event = null,
      actor = null,
    }: { hours?: number; event?: string | null; actor?: string | null } = {},
  ): Entry {
    return {
      time: new Date(Date.now() - hours * 3_600_000).toISOString(),
      kind,
      text,
      actor,
      by: null,
      detail: null,
      event,
      subject: null,
      tab: null,
    };
  }

  private log(h: FakeHost, kind: string, text: string, event: string): void {
    h.activity.unshift(this.entry(kind, text, { event, actor: "you" }));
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
    const {
      backups: _,
      logs: __,
      activity: ___,
      startedAt: ____,
      update: _____,
      previous: ______,
      access,
      ...rest
    } = h;
    const mine = [...this.dbs.values()].filter((d) => d.host === h.id);
    return {
      ...rest,
      reach: access.mode,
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
    const before = h.state;
    h.state = state;
    const line = state === "running" ? ENGINES[h.engine].ready : `[raptr] state: ${state}`;
    h.logs.push(`${new Date().toISOString().slice(0, 19).replace("T", " ")} 0 [Note] ${line}`);
    if (state === "running" && before !== "running") {
      h.startedAt = Date.now();
      this.log(h, "power", "Started", "start");
      this.sample(h.id);
    } else if (state === "stopped" && before !== "stopped") this.log(h, "power", "Stopped", "stop");
    this.world.emit({ type: "db_host_state", id: h.id, state, error: h.last_error });
    this.changed();
  }

  /** Made-up but believable numbers for a host. */
  private metricsOf(h: FakeHost): Metrics {
    const running = h.state === "running";
    const mine = [...this.dbs.values()].filter((d) => d.host === h.id);
    const max =
      h.engine === "valkey" ? 10_000 : Math.min(500, Math.max(50, Math.floor(h.memory_mb / 5)));
    const wobble = (base: number, by: number) => Math.round((base + Math.random() * by) * 10) / 10;
    return {
      id: h.id,
      state: h.state,
      started_at: running ? new Date(h.startedAt).toISOString() : null,
      cpu_percent: running ? wobble(0.4, 2.2) : null,
      memory_mb: running ? Math.round(h.memory_mb * 0.38 + Math.random() * 12) : null,
      memory_limit_mb: h.memory_mb,
      volume_bytes: running ? mine.reduce((n, d) => n + d.size_bytes, 0) + 98_000_000 : null,
      disk_free_bytes: running ? 182_000_000_000 : null,
      disk_total_bytes: running ? 494_000_000_000 : null,
      connections: running
        ? mine.reduce((n, d) => n + d.links.length * 4, 2) + Math.floor(Math.random() * 3)
        : null,
      max_connections: running ? max : null,
      databases: mine.map((d) => ({ name: d.name, size_bytes: d.size_bytes })),
      at: new Date().toISOString(),
    };
  }

  /** Sends a watched, running host's numbers every couple of seconds, like the engine. */
  private sample(id: string): void {
    if (this.sampling.has(id)) return;
    const began = Date.now();
    let n = 0;
    const tick = () => {
      const h = this.hosts.get(id);
      // With delays off (tests), a few samples and no more.
      const quick = ++n > 3 && Date.now() - began < SAMPLE_MS;
      if (h?.state !== "running" || (this.watched.get(id) ?? 0) < Date.now() || quick) {
        this.sampling.delete(id);
        return;
      }
      this.world.emit({ type: "db_host_stats", id, metrics: this.metricsOf(h) });
      this.world.later(SAMPLE_MS, tick);
    };
    if ((this.watched.get(id) ?? 0) < Date.now()) return;
    this.sampling.add(id);
    this.world.later(SAMPLE_MS, tick);
  }

  private jobEvent(job: Job): void {
    const { finished: _, ...rest } = job as Job & { finished?: number };
    this.world.emit({ type: "database_job", job: { ...rest } });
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

  /** What the browser needs to know of a database. */
  browseInfo(id: string): { engine: Engine; name: string; user: string; port: number } {
    const d = this.db(id);
    const h = this.host(d.host);
    return { engine: h.engine, name: d.name, user: d.user, port: h.port };
  }

  // Methods ------------------------------------------------------------------------

  hostsList(): Result<"db_hosts_list"> {
    return [...this.hosts.values()].map((h) => this.view(h));
  }

  hostCreate({
    name,
    engine,
    memory_mb,
    version,
  }: Params<"db_host_create">): Result<"db_host_create"> {
    const e = engine ?? "mariadb";
    const line = version
      ? ENGINES[e].lines.find((l) => l.line === version || l.releases.includes(version))
      : ENGINES[e].lines[0];
    if (!line) throw failed(`Raptr hasn't tested ${ENGINES[e].name} ${version}.`);
    const host = this.makeHost(name?.trim() || ENGINES[e].name, memory_mb ?? ENGINES[e].memory, e);
    host.version = line.line;
    host.release = line.releases.includes(version ?? "")
      ? (version as string)
      : (line.releases.at(-1) ?? line.line);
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
    const job: Job & { finished?: number } = {
      job: this.nextJob++,
      database: h.id,
      kind: "backup",
      file: "Backup",
      step: `Backing up ${h.name}…`,
      done: 0,
      total: null,
      state: "running",
      error: null,
    };
    this.jobs.push(job);
    this.jobEvent(job);
    const b = this.backup(0, false, 96_000);
    h.backups.unshift(b);
    this.finish(job, "done");
    this.changed();
    return b;
  }

  metrics({ id }: Params<"db_host_metrics">): Result<"db_host_metrics"> {
    const h = this.host(id);
    this.watched.set(id, Date.now() + WATCH_MS);
    this.sample(id);
    return this.metricsOf(h);
  }

  /** The doctor's database checks: every host answers and keeps to this computer. */
  doctor(): Result<"doctor"> {
    const checks: Result<"doctor"> = [];
    if (this.hosts.size === 0) return checks;
    checks.push({ title: "Database passwords", status: "ok", detail: "Readable.", fix: null });
    for (const h of this.hosts.values()) {
      const running = h.state === "running";
      checks.push({
        title: `${h.name}: answers`,
        status: running || h.state === "stopped" ? "ok" : "fail",
        detail: running
          ? `Running on port ${h.port}.`
          : h.state === "stopped"
            ? "Stopped. It starts with the servers that use it."
            : (h.last_error ?? "It isn't running."),
        fix:
          running || h.state === "stopped"
            ? null
            : "Start it from Databases, or look at its logs there.",
      });
      checks.push(
        h.state === "data_gone"
          ? {
              title: `${h.name}: data`,
              status: "fail",
              detail:
                "Its volume is gone: the container engine was reset, or another one is in use.",
              fix: "Open it in Databases: restore its newest backup.",
            }
          : {
              title: `${h.name}: data`,
              status: "ok",
              detail: "Its volume is there, with its data.",
              fix: null,
            },
      );
      if (running) {
        checks.push({
          title: `${h.name}: disk`,
          status: "ok",
          detail: "182 GB free of 494 GB.",
          fix: null,
        });
        checks.push({
          title: `${h.name}: ports`,
          status: "ok",
          detail: "Only this computer can reach it (127.0.0.1).",
          fix: null,
        });
      }
    }
    return checks;
  }

  hostActivity({ id, limit }: Params<"db_host_activity">): Result<"db_host_activity"> {
    return this.host(id).activity.slice(0, limit ?? 100);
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

  hostUpdates({ id }: Params<"db_host_updates">): Result<"db_host_updates"> {
    const h = this.host(id);
    const lines = ENGINES[h.engine].lines;
    const own = lines.find((l) => l.line === h.version);
    const newest = own?.releases.at(-1);
    return {
      id,
      version: h.version,
      release: h.release,
      patch: newest && newer(newest, h.release) ? newest : null,
      majors: lines.filter((l) => newer(l.line, h.version)).map((l) => l.line),
      go_back: h.previous ? { version: h.previous.version, until: h.previous.until } : null,
      progress: h.update ? { ...h.update, steps: [...h.update.steps] } : null,
    };
  }

  hostUpdate({ id, to, confirm }: Params<"db_host_update">): Result<"db_host_update"> {
    const h = this.host(id);
    this.needsConfirm(
      confirm,
      `Update ${h.name}? Stop the servers using it first; it's backed up, then stops for a moment.`,
    );
    if (h.state === "data_gone") throw failed(`${h.name}'s data is gone: restore a backup first.`);
    if (h.update?.state === "running") throw failed(`${h.name} is updating already.`);
    const options = this.hostUpdates({ id });
    const lines = ENGINES[h.engine].lines;
    const line = to ? lines.find((l) => l.line === to || l.releases.includes(to)) : undefined;
    if (to && !line) throw failed(`Raptr hasn't tested ${ENGINES[h.engine].name} ${to}.`);
    const major = !!line && line.line !== h.version;
    const release = line
      ? to && line.releases.includes(to)
        ? to
        : (line.releases.at(-1) as string)
      : options.patch;
    if (!release) throw failed("It's up to date: no newer release of its version is out.");
    if (!major && !newer(release, h.release)) throw failed(`It already runs ${release} or newer.`);
    if (major && line && !newer(line.line, h.version))
      throw failed(`${ENGINES[h.engine].name} can't go back to an older version.`);
    // Every update needs the servers stopped: what they'd write during it would be lost if
    // it goes back to the backup from before.
    for (const d of this.dbs.values())
      if (d.host === id)
        this.needsStopped(
          d,
          major
            ? `move it to ${ENGINES[h.engine].name} ${line?.line}`
            : `update it to ${ENGINES[h.engine].name} ${release}`,
        );
    if (major) {
      if (h.previous)
        throw failed(`${h.name} still keeps its ${h.previous.version} data. Go back first.`);
    }
    const from = h.release;
    const steps = major
      ? [
          `Backing up ${h.name}`,
          `Stopping ${from}`,
          `Setting up ${release} on a new volume`,
          "Putting the databases and their users in",
          `Checking ${release}`,
        ]
      : [`Backing up ${h.name}`, `Stopping ${from}`, `Starting ${release}`, `Checking ${release}`];
    const update: Progress = {
      from,
      to: release,
      major,
      state: "running",
      steps: [],
      detail: null,
      message: null,
    };
    h.update = update;
    h.backups.unshift(
      this.backup(
        0,
        false,
        12_000,
        major ? `Before moving to ${release}` : `Before update to ${release}`,
      ),
    );
    this.changed();
    for (const [i, text] of steps.entries())
      this.world.later(400 * (i + 1), () => {
        update.steps.push(text);
        this.changed();
      });
    this.world.later(400 * (steps.length + 1), () => {
      const oldVersion = h.version;
      h.release = release;
      if (major && line) {
        h.version = line.line;
        const until = new Date(Date.now() + 7 * 86_400_000).toISOString();
        h.previous = { version: oldVersion, release: from, until };
        update.message = `${h.name} moved from ${from} to ${release}. Its ${from} data is kept for 7 days for Go back.`;
      } else update.message = `${h.name} updated from ${from} to ${release}.`;
      update.steps.push(major ? `Moved to ${release}` : `Updated to ${release}`);
      update.state = "done";
      this.changed();
    });
    return {
      id,
      from,
      to: release,
      major,
      next: "Follow it with db_host_updates.",
    };
  }

  hostGoBack({ id, confirm }: Params<"db_host_go_back">): Result<"db_host_go_back"> {
    const h = this.host(id);
    const p = h.previous;
    if (!p) throw failed(`${h.name} has no older version to go back to.`);
    this.needsConfirm(confirm, `Put ${h.name} back on ${p.version}?`);
    for (const d of this.dbs.values())
      if (d.host === id) this.needsStopped(d, `go back to ${ENGINES[h.engine].name} ${p.version}`);
    const from = h.release;
    h.backups.unshift(this.backup(0, false, 12_000, `Before going back to ${p.version}`));
    h.version = p.version;
    h.release = p.release;
    h.previous = undefined;
    this.changed();
    return {
      message: `${h.name} is back on ${p.release}. What was written on ${from} is in the backup "Before going back to ${p.version}".`,
    };
  }

  hostKeepData({ id }: Params<"db_host_keep_data">): Result<"db_host_keep_data"> {
    const h = this.host(id);
    if (h.state !== "data_gone") throw failed(`${h.name}'s data isn't gone.`);
    h.state = "stopped";
    this.start(h);
    this.changed();
    return { message: "Kept its data, and it's running." };
  }

  reach({ id }: Params<"db_host_reach">): Result<"db_host_reach"> {
    const h = this.host(id);
    const a = h.access;
    const open = a.mode !== "off" && a.port !== 0;
    const port = a.port || ENGINES[h.engine].firstPort + 20_000;
    const address = a.names[0] ?? (a.mode === "internet" ? "203.0.113.9" : LAN_IP);
    const caFile = `raptr-${h.id}-ca.pem`;
    const addresses = [...a.names, ...(a.mode === "internet" ? ["203.0.113.9"] : []), LAN_IP].map(
      (x) => `${x}:${port}`,
    );
    return {
      id,
      mode: a.mode,
      port: a.port,
      allow: a.allow.map((e) => ({ ...e })),
      require_tls: a.require_tls,
      upnp: a.upnp,
      names: [...a.names],
      listening: open && h.state === "running",
      problem:
        open && h.state !== "running"
          ? `${h.name} isn't running, so other computers can't connect until it starts.`
          : null,
      router:
        open && a.mode === "internet" && a.upnp
          ? `Port ${port} is forwarded on your router.`
          : null,
      refused: a.refused,
      passed: open ? 3 : 0,
      addresses,
      suggested: "192.168.1.0/24",
      has_ca: a.has_ca,
      ca_file: caFile,
      connections: [...this.dbs.values()]
        .filter((d) => d.host === id)
        .map((d) =>
          remoteConnection(h.engine, address, port, d.name, d.user, a.require_tls, caFile),
        ),
      recent: a.recent.map((r) => ({ ...r })),
    };
  }

  reachSet(p: Params<"db_host_reach_set">): Result<"db_host_reach_set"> {
    const h = this.host(p.id);
    const old = h.access;
    let allow = old.allow;
    if (p.allow) {
      allow = [];
      for (const e of p.allow) {
        const n = readNet(e.address);
        if (typeof n === "string") throw failed(n);
        const note = (e.note ?? "").trim().slice(0, 100);
        if (!allow.some((x) => x.address === n.net)) allow.push({ address: n.net, note });
      }
    }
    if (p.mode === "internet" && p.require_tls === false)
      throw failed(
        "Over the internet, connections must use TLS. Turn TLS off only for the local network.",
      );
    const requireTls = p.mode === "internet" ? true : (p.require_tls ?? old.require_tls);
    const names = p.names
      ? [...new Set(p.names.map((n) => n.trim().toLowerCase().replace(/\.$/, "")).filter(Boolean))]
      : old.names;
    for (const n of names)
      if (!/^(\*\.)?[a-z0-9-]+(\.[a-z0-9-]+)*$|^[0-9a-f:.]+$/.test(n))
        throw failed(`"${n}" isn't a name or address a certificate can have.`);
    if (p.port != null && p.port < 1024) throw failed("Pick a port from 1024 to 65535.");
    const port =
      p.port ?? (p.mode === "off" || old.port ? old.port : ENGINES[h.engine].firstPort + 20_000);
    const next: FakeReach = {
      ...old,
      mode: p.mode,
      port,
      allow,
      require_tls: requireTls,
      upnp: p.upnp ?? old.upnp,
      names,
    };
    if (p.mode !== "off") {
      const nets = allow.map((e) => readNet(e.address)).filter((n) => typeof n !== "string");
      if (nets.length === 0)
        throw failed(
          "Add who may connect first: an address like 192.168.1.20 or a network like 192.168.1.0/24.",
        );
      const outside = nets.find((n) => !n.local);
      if (p.mode === "lan" && outside)
        throw failed(
          `${outside.net} isn't on a local network, so it can't connect over the local network. Choose the internet for it, or allow local addresses only.`,
        );
      const v4 = nets.reduce((a, n) => a + n.size.v4, 0);
      const v6 = nets.reduce((a, n) => a + n.size.v6, 0);
      const wide = v4 >= 2 ** 24 || v6 >= 2 ** 96;
      if (p.mode === "internet" && wide && !p.everyone)
        throw failed(
          "That list lets a large part of the internet (or all of it: 0.0.0.0/0, ::/0) try to sign in to these databases, with only the password in the way. Allow just the addresses that need it, or confirm opening to everyone.",
        );
      const rank = { off: 0, lan: 1, internet: 2 } as const;
      const wider =
        rank[p.mode] > rank[old.mode] ||
        allow.some((e) => !old.allow.some((o) => o.address === e.address)) ||
        (old.require_tls && !requireTls) ||
        (p.mode === "internet" && next.upnp && !old.upnp);
      if (wider)
        this.needsConfirm(
          p.confirm,
          `This lets more computers connect to the database host ${h.name}. Ask the user first.`,
        );
      if (requireTls) next.has_ca = true;
    }
    const who = allow.map((e) => e.address).join(", ");
    const text =
      p.mode === "off"
        ? `${h.name} closed to other computers`
        : p.mode === "lan"
          ? `${h.name} open to the local network on port ${port} for ${who}${requireTls ? "" : ", without TLS"}`
          : `${h.name} open to the internet on port ${port} for ${who}`;
    next.recent = [{ time: new Date().toISOString(), text, detail: null }, ...old.recent].slice(
      0,
      20,
    );
    h.access = next;
    // Someone not on the list tries a moment later, as happens.
    if (p.mode !== "off" && h.state === "running")
      this.world.later(1500, () => {
        if (h.access.mode === "off") return;
        h.access.refused += 1;
        h.access.recent.unshift({
          time: new Date().toISOString(),
          text: "Refused a connection from 192.168.1.77: not on the list",
          detail: null,
        });
        this.changed();
      });
    this.changed();
    let message = p.mode === "off" ? "Closed to other computers." : "Saved.";
    if (p.mode !== "off" && h.state !== "running")
      message += ` Other computers can connect once ${h.name} is running.`;
    return { message, reach: this.reach({ id: p.id }) };
  }

  ca({ id, save_to }: Params<"db_host_ca">): Result<"db_host_ca"> {
    const h = this.host(id);
    h.access.has_ca = true;
    if (save_to != null && !/\.(pem|crt)$/i.test(save_to))
      throw new RpcError(
        ErrorCode.InvalidParams,
        "save_to must be a full path ending in .pem or .crt",
      );
    return {
      pem: `-----BEGIN CERTIFICATE-----\nMIIBfake${h.id}CA\n-----END CERTIFICATE-----\n`,
      file_name: `raptr-${h.id}-ca.pem`,
      saved_to: save_to ?? null,
    };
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
    const wanted = host ? this.host(host).engine : (engine ?? "mariadb");
    if (
      RESERVED.includes(name) ||
      name.startsWith("pg_") ||
      (wanted === "mongodb" && MONGODB_RESERVED.includes(name))
    )
      throw failed(`"${name}" is a name the database engines keep for themselves. Choose another.`);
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
        // The first of its family (SQL, Valkey or MongoDB) also gets them unprefixed:
        // MongoDB only MONGODB_URI, since its DB_* names are an SQL database's.
        const family = (e: Engine) => (e === "valkey" || e === "mongodb" ? e : "sql");
        if (links.find((l) => family(l.engine) === family(h.engine))?.id === id)
          variables.push(...(h.engine === "mongodb" ? ["MONGODB_URI"] : spec.variables));
      }
    }
    const at = `${d.user}@${address}:${port}`;
    return {
      host: address,
      port,
      database: d.name,
      user: d.user,
      url:
        h.engine === "valkey"
          ? `redis://${at}`
          : h.engine === "mongodb"
            ? `mongodb://${at}/${d.name}?authSource=${d.name}`
            : `${spec.scheme}://${at}/${d.name}`,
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
    start_empty,
    confirm,
  }: Params<"database_use_plugin">): Result<"database_use_plugin"> {
    const d = this.db(id);
    const p = PLUGINS.find((x) => x.id === plugin);
    if (!p) throw failed(`Raptr doesn't know ${plugin}'s settings.`);
    const link = d.links.find((l) => l.server === server);
    if (!link) throw failed(`${d.name} isn't linked to ${this.serverName(server)}.`);
    const engine = this.host(d.host).engine;
    if (!p.engines.includes(engine))
      throw failed(
        `${p.name} works with ${engineNames(p.engines)} databases, and ${id} is a ${ENGINES[engine].name} one. Make a ${ENGINES[p.engines[0] ?? "mariadb"].name} database for it.`,
      );
    const local = this.installed.get(server)?.get(plugin);
    const leftBehind = local?.local && !p.can_move_data;
    if (leftBehind && !start_empty)
      throw failed(
        `${p.name} has data in its own files, which Raptr can't move across. Move it with its own tools (how: ${p.notes}), or switch anyway: it starts empty in the database and its old files stay.`,
      );
    this.needsConfirm(confirm, `Switch ${p.name} to ${d.name}?`);
    for (const other of this.dbs.values())
      for (const l of other.links)
        if (l.server === server) l.plugins = l.plugins.filter((x) => x !== plugin);
    link.plugins.push(plugin);
    const moved = local?.local && p.can_move_data;
    if (local) local.local = false;
    this.changed();
    return {
      message: moved
        ? `${p.name} uses ${d.name} now, with its data moved across.`
        : `${p.name} uses ${d.name} from the server's next start.${leftBehind ? " Its old data stays in its own files." : ""}`,
    };
  }

  /** Restores and imports need the servers using a database stopped. */
  private needsStopped(d: FakeDatabase, then: string): void {
    const running = d.links
      .filter((l) => {
        try {
          const state = this.world.server(l.server).state;
          return state !== "stopped" && state !== "crashed";
        } catch {
          return false;
        }
      })
      .map((l) => this.serverName(l.server));
    if (running.length)
      throw failed(`Stop ${running.join(" and ")} first (they use this database), then ${then}.`);
  }

  /** The host's own backups, before something that could lose data. */
  private backUpFirst(d: FakeDatabase): void {
    this.host(d.host).backups.unshift(this.backup(0, true, 12_000, `Before changing ${d.name}`));
  }

  backups({ id }: Params<"database_backups">): Result<"database_backups"> {
    const d = this.db(id);
    const h = this.host(d.host);
    const own: HeldIn[] = h.backups.map((b) => ({
      name: b.name,
      server: null,
      source_name: h.name,
      created: b.created,
      automatic: b.automatic,
      label: b.label,
    }));
    return [...own, ...this.world.serverBackups(id)].sort((a, b) =>
      b.created.localeCompare(a.created),
    );
  }

  restore({ id, backup, server, confirm }: Params<"database_restore">): Result<"database_restore"> {
    const d = this.db(id);
    const b = this.backups({ id }).find(
      (x) => x.name === backup && (x.server ?? null) === (server ?? null),
    );
    if (!b) throw failed(`no backup "${backup}" holds ${d.name}; call database_backups`);
    this.needsConfirm(confirm, `Put ${d.name} back as it was in ${b.name}?`);
    this.needsStopped(d, "restore it");
    this.backUpFirst(d);
    this.changed();
    return {
      message: `Put ${d.name} back as it was ${new Date(b.created).toLocaleString()}. Its host was backed up first.`,
    };
  }

  /** Valkey's files are its snapshots (.rdb); MongoDB's mongodump archives (exported
   *  gzipped) or a collection's JSON; the others' are SQL (exported gzipped). */
  private files(d: FakeDatabase): { ext: string; takes: RegExp; pick: string } {
    const engine = this.host(d.host).engine;
    if (engine === "valkey")
      return { ext: ".rdb", takes: /\.rdb$/i, pick: "Choose a .rdb file to import." };
    if (engine === "mongodb")
      return {
        ext: ".archive.gz",
        takes: /\.(archive|archive\.gz|json|json\.gz|gz)$/i,
        pick: "Pick a mongodump archive (.archive or .archive.gz) or a collection's documents as JSON (.json or .json.gz).",
      };
    return { ext: ".sql.gz", takes: /\.(sql|sql\.gz|gz)$/i, pick: "Pick a .sql or .sql.gz file." };
  }

  import({ id, file, confirm }: Params<"database_import">): Result<"database_import"> {
    const d = this.db(id);
    const files = this.files(d);
    if (!file.startsWith("/")) throw failed("Give the file's full path, starting with /.");
    if (!files.takes.test(file)) throw failed(files.pick);
    // A file named like "notes.rdb" isn't a snapshot, as Raptr finds from its first bytes.
    if (files.ext === ".rdb" && /notes/i.test(file))
      throw failed(
        `${file} isn't a Valkey or Redis snapshot (it doesn't start with REDIS or VALKEY and a version).`,
      );
    this.needsConfirm(confirm, `Run ${file} in ${d.name}?`);
    this.needsStopped(d, "import into it");
    // A file named like "broken.sql" fails halfway, to show what that looks like.
    return { job: this.run(id, "import", file, 46_000_000, /broken/i.test(file)) };
  }

  export({ id, to }: Params<"database_export">): Result<"database_export"> {
    const d = this.db(id);
    const { ext } = this.files(d);
    if (!to.startsWith("/")) throw failed("Give the folder's full path, starting with /.");
    let file: string;
    if (to.toLowerCase().endsWith(ext)) file = to;
    else if (/\.[a-z0-9]+$/i.test(to))
      throw failed(`Give a folder, or a file name ending in ${ext}.`);
    else
      file = `${to.replace(/\/+$/, "")}/${d.name}-${new Date().toISOString().slice(0, 10)}${ext}`;
    return { job: this.run(id, "export", file, null, false) };
  }

  /** An import or export: a few steps over a few seconds. */
  private run(
    database: string,
    kind: Job["kind"],
    file: string,
    total: number | null,
    breaks: boolean,
  ): number {
    const job: Job & { finished?: number } = {
      job: this.nextJob++,
      database,
      kind,
      file,
      step: kind === "import" ? "Backing up first…" : "Exporting…",
      done: 0,
      total,
      state: "running",
      error: null,
    };
    this.jobs.push(job);
    this.jobEvent(job);
    const d = this.db(database);
    if (kind === "import") this.backUpFirst(d);
    const size = total ?? 1_800_000;
    const steps = 10;
    const tick = (n: number) => {
      if (job.state !== "running") return;
      if (kind === "import" && n > 0) job.step = "Importing…";
      job.done = Math.round((size * n) / steps);
      this.jobEvent(job);
      if (breaks && n === steps / 2) {
        this.finish(
          job,
          "failed",
          "ERROR 1064 at line 212: You have an error in your SQL syntax. The database was put back as it was.",
        );
        return;
      }
      if (n >= steps) {
        if (kind === "import") d.size_bytes = Math.round(size * 0.6);
        this.finish(job, "done");
        return;
      }
      this.world.later(400, () => tick(n + 1));
    };
    this.world.later(400, () => tick(0));
    return job.job;
  }

  private finish(job: Job & { finished?: number }, state: Job["state"], error?: string): void {
    job.state = state;
    job.error = error ?? null;
    job.step = { running: job.step, done: "Done", failed: "Failed", cancelled: "Cancelled" }[state];
    job.finished = Date.now();
    this.jobEvent(job);
    if (job.kind === "import") this.changed();
  }

  jobsList({ id }: Params<"database_jobs">): Result<"database_jobs"> {
    const now = Date.now();
    return this.jobs
      .filter((j) => !j.finished || now - j.finished < KEEP_JOBS_MS)
      .filter((j) => !id || j.database === id)
      .map(({ finished: _, ...j }) => ({ ...j }))
      .sort((a, b) => b.job - a.job);
  }

  jobCancel({ job }: Params<"database_job_cancel">): Result<"database_job_cancel"> {
    const j = this.jobs.find((x) => x.job === job);
    if (j?.state !== "running") return { cancelled: false };
    this.finish(
      j,
      "cancelled",
      j.kind === "import"
        ? "The database was put back as it was."
        : "The unfinished file was removed.",
    );
    return { cancelled: true };
  }
}

/** How another computer connects to one database, like the engine's. */
function remoteConnection(
  engine: Engine,
  address: string,
  port: number,
  database: string,
  user: string,
  tls: boolean,
  caFile: string,
): Reach["connections"][number] {
  const at = address.includes(":") ? `[${address}]` : address;
  if (engine === "mariadb")
    return {
      database,
      user,
      url: tls
        ? `jdbc:mariadb://${at}:${port}/${database}?sslMode=verify-full&serverSslCert=${caFile}`
        : `mysql://${user}@${at}:${port}/${database}`,
      command: tls
        ? `mariadb --host=${address} --port=${port} --user=${user} --password --ssl-ca=${caFile} --ssl-verify-server-cert ${database}`
        : `mariadb --host=${address} --port=${port} --user=${user} --password ${database}`,
    };
  // Connector/J wants a Java trust store, not a PEM file: MySQL's own URI form.
  if (engine === "mysql")
    return {
      database,
      user,
      url: tls
        ? `mysql://${user}@${at}:${port}/${database}?ssl-mode=VERIFY_IDENTITY&ssl-ca=${caFile}`
        : `mysql://${user}@${at}:${port}/${database}`,
      command: tls
        ? `mysql --host=${address} --port=${port} --user=${user} --password --ssl-ca=${caFile} --ssl-mode=VERIFY_IDENTITY ${database}`
        : `mysql --host=${address} --port=${port} --user=${user} --password ${database}`,
    };
  if (engine === "postgres")
    return {
      database,
      user,
      url: tls
        ? `postgres://${user}@${at}:${port}/${database}?sslmode=verify-full&sslrootcert=${caFile}`
        : `postgres://${user}@${at}:${port}/${database}`,
      command: tls
        ? `psql "host=${address} port=${port} user=${user} dbname=${database} sslmode=verify-full sslrootcert=${caFile}"`
        : `psql "host=${address} port=${port} user=${user} dbname=${database}"`,
    };
  if (engine === "mongodb")
    return {
      database,
      user,
      url: tls
        ? `mongodb://${user}@${at}:${port}/${database}?authSource=${database}&tls=true&tlsCAFile=${caFile}`
        : `mongodb://${user}@${at}:${port}/${database}?authSource=${database}`,
      command: tls
        ? `mongosh "mongodb://${at}:${port}/${database}?authSource=${database}" --tls --tlsCAFile ${caFile} --username ${user}`
        : `mongosh "mongodb://${at}:${port}/${database}?authSource=${database}" --username ${user}`,
    };
  return {
    database,
    user,
    url: `${tls ? "rediss" : "redis"}://${user}@${at}:${port}`,
    command: tls
      ? `valkey-cli --tls --cacert ${caFile} -h ${address} -p ${port} --user ${user} --askpass`
      : `valkey-cli -h ${address} -p ${port} --user ${user} --askpass`,
  };
}
