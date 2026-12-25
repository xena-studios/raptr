// A fake engine in the browser: the same methods and events as the real one, with
// believable servers, consoles, stats and players, so every screen can be built, tested
// and screenshotted without Rust. `new FakeEngine({ speed: 0 })` makes every delay
// immediate (tests).

import {
  type Event,
  type MethodName,
  type Methods,
  PERMISSIONS,
  type SubscribeParams,
} from "../gen/protocol";
import {
  allowed,
  type Caller,
  changesWhatRuns,
  NATIVE_REFUSAL,
  nativeLocked,
  OWNER_CALLER,
} from "../perms";
import { ErrorCode, RpcError, type Transport, type Unsubscribe } from "../transport";
import { FakeAddons } from "./addons";
import { CATALOG } from "./catalog";
import { FakeBrowser } from "./database-browser";
import { FakeDatabases } from "./databases";
import { filePlan, packPlan, packVersions, redactLog, searchPacks } from "./modpacks";
import {
  type EntryIn,
  fakeDomain,
  fakeHistory,
  fill,
  filterActivity,
  step,
  summarize,
} from "./network";
import {
  backupEveryHours,
  describe as describeWhen,
  nextBackup,
  problem as scheduleProblem,
  templates as scheduleTemplates,
  view as scheduleView,
  setBackupEvery,
  upcoming as upcomingRuns,
} from "./schedules";

type Result<M extends MethodName> = Methods[M]["result"];
type Handler<M extends MethodName> = (
  params: Methods[M]["params"],
) => Result<M> | Promise<Result<M>>;
type State = Result<"list_servers">[number]["state"];

/** On a protected server, these need `protected` in the caller's perms (owners, admins). */
const GUARDED = new Set([
  "kill",
  "delete_server",
  "backup_restore",
  "backup_restore_files",
  "change_version",
  "update_server",
  "reinstall",
]);
/** Power actions: on a protected server, a caller through Raptr Cloud says why. */
const POWER = new Set(["start", "start_without_databases", "stop", "restart", "kill"]);
type Line = Result<"console_tail">["lines"][number];

interface FakeServer {
  id: string;
  /** Another game's world setting (game_world_switch). */
  world?: string;
  name: string;
  egg: string;
  game: string;
  version: string;
  state: State;
  port: number;
  runtime: "native" | "container";
  memory: number;
  /** The Modrinth pack it was made from (modpack_create with a version). */
  modpack?: Result<"server_status">["modpack"];
  lines: Line[];
  seq: number;
  files: Map<string, string>;
  /** Sizes of files whose fake content is shorter than the real thing would be. */
  sizes: Map<string, number>;
  /** When each file last changed (ISO); unlisted files changed at {@link FILES_MODIFIED}. */
  modified: Map<string, string>;
  transfers: FakeTransfer[];
  backups: Result<"backups_list">;
  backupKeep: Retention;
  copyTo: string[];
  copyKeep: Record<string, Retention>;
  copies: Map<string, FakeCopy>;
  /** Backups hold dumps of its linked databases. */
  includeDatabases: boolean;
  online: string[];
  people: { whitelist: string[]; ops: string[]; banned: [string, string][]; whitelistOn: boolean };
  error: string | null;
  diagnosis: Result<"server_status">["diagnosis"];
  busy: string | null;
  settings: Omit<Result<"server_settings">, "id" | "name" | "runtime" | "version">;
  schedules: Result<"schedules_list">;
  addons: FakeAddons;
  activity: Result<"activity_list">;
  trash: Result<"trash_list">;
  shared: boolean;
  domain: string | null;
  /** The router forwards its ports (UPnP), while it runs. */
  forwarded: boolean;
  /** Its blueprint link, when linked. */
  blueprint?: Result<"blueprint_status">;
  blueprintSecrets?: Record<string, string>;
  /** Its syncs, newest first. */
  blueprintReleases?: Result<"blueprint_releases">;
  /** It runs in a container (made from a blueprint not trusted). */
  inContainer?: boolean;
}

/** The fake blueprint's branch: its newest commit and the ones before it. */
const BLUEPRINT_HEAD = "a1b2c3d4e5f6";

/** The fake blueprint's profiles: what differs on some machines. */
const BLUEPRINT_PROFILES = ["local", "production"];

/** A blueprint whose repo is called …network shares a LuckPerms database between its
 *  servers: `[databases.luckperms]` with `plugins = ["luckperms"]`, listed by each. */
function blueprintDatabases(
  repo: string | null | undefined,
): { label: string; plugins: string[] }[] {
  return repo?.toLowerCase().endsWith("network")
    ? [{ label: "luckperms", plugins: ["luckperms"] }]
    : [];
}

/** The blueprint's name, from its repo: `xena-studios/network` → `network`. */
function blueprintTitle(repo: string): string {
  return repo.split("/").pop() ?? "Blueprint";
}

/** "owner/repo", as opposed to a full Git link or a folder (/… or ~/…). */
function isGitHubShorthand(repo: string): boolean {
  return !(repo.includes("://") || repo.startsWith("/") || repo.startsWith("~"));
}
const BLUEPRINT_COMMITS: Record<string, string> = {
  a1b2c3d4e5f6: "Lower the view distance",
  f00dfeedbeef: "Try a bigger view distance",
  "0123456789ab": "First version",
};

const APP_SETTINGS = {
  theme: "system",
  theme_style: "standard",
  check_for_updates: true,
  update_channel: "stable",
  open_at_login: false,
  collapsed_groups: [] as string[],
  keep_running_in_menu_bar: true,
  notifications: true,
  text_size: 16,
  webhook_url: null as string | null,
  webhook_power_events: false,
  webhook_db_down: true,
  webhook_db_disk: true,
  webhook_db_connections: true,
  webhook_db_backups: true,
  preferred_editor: null as string | null,
  preferred_terminal: null as string | null,
  preferred_assistant: null as string | null,
  mcp_tools: [] as string[],
  prefer_containers: false,
  container_engine: null as string | null,
  keep_awake: true,
  look_up_internet_address: true,
};

/** A Minecraft server starts with EssentialsX (an update waiting) and a datapack. */
function fakeAddons(egg: string, version: string): FakeAddons {
  const addons = new FakeAddons(version);
  if (egg.startsWith("minecraft")) {
    addons.install("hXiIvTyT", "hXiIvTyT-5.4.1");
    addons.install("Graves01", null);
  }
  return addons;
}

const minutesAgo = (m: number) => new Date(Date.now() - m * 60_000).toISOString();

type FakeTransfer = Result<"transfers_list">[number] & { finished?: number };
type Retention = Result<"backups_overview">["keep"];
type FakeCopy = Omit<Result<"backups_overview">["copies"][number], "name" | "kind" | "keep">;
type FakeDestination = Omit<Result<"backup_destinations_list">[number], "servers"> & {
  secret: string;
};

type RetentionIn = { last: number; daily?: number; weekly?: number; monthly?: number };
const retention = (r: RetentionIn): Retention => ({
  last: r.last,
  daily: r.daily ?? 0,
  weekly: r.weekly ?? 0,
  monthly: r.monthly ?? 0,
});

const LOCAL_KEEP: Retention = { last: 6, daily: 7, weekly: 4, monthly: 0 };
const REMOTE_KEEP: Retention = { last: 3, daily: 14, weekly: 8, monthly: 6 };

/** A week of backups: automatic ones every 6 hours lately, daily before, a few manual. */
function fakeBackups(): Result<"backups_list"> {
  const at = (hours: number) => new Date(Date.now() - hours * 3_600_000);
  const name = (d: Date, auto: boolean) =>
    `${d.toISOString().slice(0, 19).replace("T", "_").replaceAll(":", "-")}${auto ? "-auto" : ""}`;
  const out: Result<"backups_list"> = [];
  const add = (hours: number, auto: boolean, where: string[], label: string | null = null) => {
    const d = at(hours);
    out.push({
      name: name(d, auto),
      created: d.toISOString(),
      size: 482_000_000 - hours * 90_000,
      automatic: auto,
      added: auto ? 3_400_000 + ((hours * 7919) % 9_000_000) : 41_000_000,
      label,
      locations: where,
      legacy: false,
    });
  };
  add(2, true, ["local"]);
  add(8, true, ["local", "b2"]);
  add(14, true, ["local", "b2"]);
  add(20, false, ["local", "b2"], "Before update to build 130");
  add(26, true, ["local", "b2"]);
  add(50, true, ["local", "b2"]);
  add(74, true, ["local", "b2"]);
  add(98, true, ["b2"]);
  add(170, true, ["b2"]);
  add(340, false, ["b2"], "Before the dragon fight");
  out.push({
    name: "old-spawn.zip",
    created: at(24 * 40).toISOString(),
    size: 182_452_224,
    automatic: false,
    added: 182_452_224,
    label: null,
    locations: ["local"],
    legacy: true,
  });
  return out;
}

/** When the fake files last changed, unless they were written since. */
const FILES_MODIFIED = "2026-12-07T10:00:00.000Z";
/** How long a finished transfer stays listed, like the engine. */
const KEEP_TRANSFERS_MS = 10 * 60_000;
const MAX_TEXT_BYTES = 4 * 1024 * 1024;
const MAX_BASE64_BYTES = 8 * 1024 * 1024;
/** The key the fake SFTP server shows. */
const SFTP_KEY = {
  algorithm: "ssh-ed25519",
  fingerprint: "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s",
};
/** A 1×1 PNG, for image previews. */
const TINY_PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
const BINARY = /\.(png|jpe?g|gif|webp|jar|zip|gz|tar|mca|dat|db)$/i;
const IMAGE = /\.(png|jpe?g|gif|webp)$/i;

/** Sizes of the fake files that stand for big binary ones. */
const FAKE_SIZES: [string, number][] = [
  ["server-icon.png", 5_432],
  ["paper.jar", 51_380_224],
  ["plugins/EssentialsX.jar", 3_211_264],
  ["plugins/LuckPerms.jar", 2_097_152],
  ["world/level.dat", 1_536],
  ["world/region/r.0.0.mca", 9_437_184],
  ["world/region/r.-1.0.mca", 7_340_032],
  ["world_nether/DIM-1/region/r.0.0.mca", 2_621_440],
  ["logs/2026-12-06-1.log.gz", 48_213],
  ["backups/old-spawn.zip", 182_452_224],
];

/** A vanilla server.properties, as Minecraft writes it. */
function properties(port: number, name: string): string {
  return `#Minecraft server properties
#Mon Dec 07 09:00:00 UTC 2026
accepts-transfers=false
allow-flight=false
allow-nether=true
broadcast-console-to-ops=true
difficulty=easy
enable-command-block=false
enable-query=false
enable-rcon=false
enable-status=true
enforce-secure-profile=true
enforce-whitelist=false
entity-broadcast-range-percentage=100
force-gamemode=false
gamemode=survival
generate-structures=true
hardcore=false
hide-online-players=false
level-name=world
level-seed=
level-type=minecraft\\:normal
max-players=20
max-tick-time=60000
motd=${name}
network-compression-threshold=256
online-mode=true
op-permission-level=4
pause-when-empty-seconds=60
player-idle-timeout=0
pvp=true
rcon.password=
rcon.port=25575
server-ip=
server-port=${port}
simulation-distance=10
spawn-protection=16
sync-chunk-writes=true
view-distance=10
white-list=true
`;
}

const BUKKIT_YML = `settings:
  allow-end: true
  warn-on-overload: true
spawn-limits:
  monsters: 70
  animals: 10
  water-animals: 5
  water-ambient: 20
  water-underground-creature: 5
  axolotls: 5
  ambient: 15
ticks-per:
  animal-spawns: 400
  monster-spawns: 1
  autosave: 6000
`;

const SPIGOT_YML = `# This is the main configuration file for Spigot.
settings:
  debug: false
  bungeecord: false
world-settings:
  default:
    view-distance: default
    simulation-distance: default
    mob-spawn-range: 8
    merge-radius:
      item: 0.5
      exp: -1.0
    entity-activation-range:
      animals: 32
      monsters: 32
      raiders: 64
      misc: 16
      water: 16
      villagers: 32
      flying-monsters: 32
      tick-inactive-villagers: true
    entity-tracking-range:
      players: 128
      animals: 96
`;

const PAPER_WORLD_YML = `# This is the world defaults configuration file for Paper.
_version: 31
anticheat:
  anti-xray:
    enabled: false
    engine-mode: 1
chunks:
  auto-save-interval: default
  delay-chunk-unloads-by: 10s
  entity-per-chunk-save-limit:
    arrow: -1
    ender_pearl: -1
    experience_orb: -1
    fireball: -1
    small_fireball: -1
    snowball: -1
  max-auto-save-chunks-per-tick: 24
  prevent-moving-into-unloaded-chunks: false
collisions:
  fix-climbing-bypassing-cramming-rule: false
  max-entity-collisions: 8
entities:
  armor-stands:
    do-collision-entity-lookups: true
    tick: true
  spawning:
    alt-item-despawn-rate:
      enabled: false
      items:
        cobblestone: 300
    despawn-ranges:
      ambient:
        hard: default
        soft: default
      monster:
        hard: default
        soft: default
    monster-spawn-max-light-level: default
    spawn-limits:
      ambient: -1
      axolotls: -1
      creature: -1
      monster: -1
      underground_water_creature: -1
      water_ambient: -1
      water_creature: -1
environment:
  optimize-explosions: false
  treasure-maps:
    enabled: true
    find-already-discovered:
      loot-tables: default
      villager-trade: false
lootables:
  auto-replenish: false
misc:
  redstone-implementation: VANILLA
  update-pathfinding-on-block-update: true
tick-rates:
  grass-spread: 1
  mob-spawner: 1
`;

const PAPER_GLOBAL_YML = `# This is the global configuration file for Paper.
_version: 29
chunk-loading-basic:
  player-max-chunk-load-rate: 100.0
item-validation:
  book-size:
    page-max: 2560
    total-multiplier: 0.98
`;

/** A believable server folder: nested folders, configs, jars, an image, logs and a zip. */
function fakeFiles(port: number, name: string): Map<string, string> {
  const log: string[] = [];
  for (let i = 0; i < 4000; i++) {
    const s = String(i % 60).padStart(2, "0");
    const m = String(Math.floor(i / 60) % 60).padStart(2, "0");
    log.push(
      i % 97 === 0
        ? `[10:${m}:${s}] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 2043ms or 40 ticks behind`
        : `[10:${m}:${s}] [Server thread/INFO]: ${CHAT[i % CHAT.length]?.replace(/^\[Server thread\/INFO\]: /, "")}`,
    );
  }
  const files = new Map<string, string>([
    ["server.properties", properties(port, name)],
    ["eula.txt", "eula=true\n"],
    [
      "ops.json",
      '[\n  { "uuid": "069a79f4-44e9-4726-a5be-fca90e38aaf5", "name": "Steve", "level": 4 }\n]\n',
    ],
    ["bukkit.yml", BUKKIT_YML],
    ["spigot.yml", SPIGOT_YML],
    ["config/paper-global.yml", PAPER_GLOBAL_YML],
    ["config/paper-world-defaults.yml", PAPER_WORLD_YML],
    ["plugins/LuckPerms/config.yml", "server: global\nstorage-method: h2\n"],
    ["plugins/Essentials/config.yml", "nickname-prefix: '~'\nteleport-cooldown: 0\n"],
    ["logs/latest.log", `${log.join("\n")}\n`],
    ["world/datapacks/README.txt", "Put datapacks here.\n"],
  ]);
  for (const [path] of FAKE_SIZES) files.set(path, "\0");
  return files;
}

/** Base64 of a string's UTF-8 bytes. */
function toBase64(text: string): string {
  let binary = "";
  for (const byte of new TextEncoder().encode(text)) binary += String.fromCharCode(byte);
  return btoa(binary);
}

const CHAT = [
  "[Server thread/INFO]: Steve joined the game",
  "[Server thread/INFO]: <Steve> anyone want to go mining?",
  "[Server thread/INFO]: <Alex> sure, meet at spawn",
  "[Server thread/INFO]: Saving the game (this may take a moment!)",
  "[Server thread/INFO]: Saved the game",
  "[Server thread/INFO]: Alex has made the advancement [Stone Age]",
];

export { FAKE_CLOUD_CODES, FAKE_TEAM, FakeCloud, type FakeCloudOptions } from "./cloud";
export { FAKE_SSH_HOSTS, FakeMachines, type FakeMachinesOptions } from "./machines";

export interface FakeOptions {
  /** Multiplies every delay; 0 makes them immediate. */
  speed?: number;
  /** Which made-up servers it starts with: this computer's (the default), the machine
   *  "box"'s, or none (a machine Raptr was just installed on). */
  seed?: "local" | "box" | "cloud" | "empty";
  /** The computer's name, in `hello`. */
  hostname?: string;
  /** Raptr's version, in `hello`. */
  version?: string;
}

export class FakeEngine implements Transport {
  private readonly servers = new Map<string, FakeServer>();
  private readonly listeners = new Set<{ filter: SubscribeParams; on: (e: Event) => void }>();
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();
  private readonly gameMods = new Map<string, Result<"game_mods_list">>();
  private readonly deletedWorlds = new Set<string>();
  private readonly speed: number;
  private readonly databases = new FakeDatabases({
    server: (id) => this.server(id),
    emit: (e) => this.emit(e),
    later: (ms, run) => this.later(ms, run),
    serverBackups: (db) =>
      [...this.servers.values()].flatMap((s) =>
        s.backups
          .filter((b) => b.databases?.some((x) => x.id === db && !x.skipped))
          .map((b) => ({
            name: b.name,
            server: s.id,
            source_name: s.name,
            created: b.created,
            automatic: b.automatic,
            label: b.label,
          })),
      ),
  });
  private readonly browser = new FakeBrowser({
    info: (id) => this.databases.browseInfo(id),
  });

  /** Raptr's version, in `hello` (a test can make a machine's older). */
  version: string;
  /** The Raptr Cloud machine this engine is linked as, in `hello` (FakeMachines sets it). */
  linkMachineId: string | null = null;
  private readonly hostname: string;

  constructor(options: FakeOptions = {}) {
    this.speed = options.speed ?? 1;
    this.version = options.version ?? "1.0.0";
    this.hostname = options.hostname ?? "studio";
    if (options.seed === "empty") return;
    if (options.seed === "box") {
      this.seedBox();
      return;
    }
    if (options.seed === "cloud") {
      this.add(
        "friends",
        "Friends SMP",
        "minecraft/paper",
        "Minecraft: Java Edition",
        "1.21.4",
        25565,
      );
      this.boot("friends");
      // One in a container too, so a team member's files and add-ons are theirs to change
      // there (not on Friends SMP, which runs on the computer itself).
      this.add("crew", "Crew Valheim", "steam/valheim", "Valheim", "", 2456, "container");
      return;
    }
    this.add("smp", "Survival SMP", "minecraft/paper", "Minecraft: Java Edition", "1.21.4", 25565);
    this.add("valheim", "Vikings", "steam/valheim", "Valheim", "", 2456, "container");
    this.add("kuma", "Uptime Kuma", "software/uptime-kuma", "Uptime Kuma", "", 3001, "container");
    const terraria = this.add(
      "terraria",
      "Terraria",
      "standalone/terraria",
      "Terraria",
      "",
      7777,
      "container",
    );
    terraria.files.set("serverconfig.txt", "worldname=World\nmaxplayers=8\nport=7777\n");
    const smp = this.server("smp");
    smp.activity = fakeHistory(smp.game, smp.version);
    smp.domain = "play.example.com";
    smp.backups = fakeBackups();
    // Its LuckPerms database is in the backups made since it was set up, bar one when
    // its host couldn't start.
    for (const [i, b] of smp.backups.entries()) {
      if (b.legacy || Date.now() - Date.parse(b.created) > 9 * 24 * 3_600_000) continue;
      b.databases = [
        {
          id: "mariadb/smp_luckperms",
          name: "smp_luckperms",
          label: "luckperms",
          engine: "mariadb",
          skipped:
            i === 2
              ? "its host didn't start: no container engine was running (start Docker, or pick one in Settings)"
              : null,
        },
      ];
    }
    smp.copyTo = ["b2"];
    smp.copyKeep = { b2: { ...REMOTE_KEEP } };
    smp.copies.set("b2", {
      destination: "b2",
      state: "idle",
      done: 0,
      total: 0,
      last_copied: minutesAgo(6 * 60),
      error: null,
      used_bytes: 1_310_000_000,
    });
    const kuma = this.server("kuma");
    // A sidebar group to show them off.
    kuma.settings.group = "Tools";
    kuma.state = "crashed";
    kuma.error = "exited with code 1";
    kuma.diagnosis = {
      title: "The port is already in use",
      explanation:
        "Something else on this computer uses port 3001. Pick another port in the Network tab, or stop the other program.",
      fix: null,
      fix_label: null,
      details: ["Error: listen EADDRINUSE: address already in use :::3001"],
    };
    this.say("kuma", "Error: listen EADDRINUSE: address already in use :::3001");
    this.boot("smp");
  }

  /** The machine "box": a Linux box in the cupboard with two servers of its own. */
  private seedBox(): void {
    this.add(
      "lobby",
      "Network Lobby",
      "minecraft/paper",
      "Minecraft: Java Edition",
      "1.21.4",
      25570,
    );
    const creative = this.add(
      "creative",
      "Creative World",
      "minecraft/fabric",
      "Minecraft: Java Edition",
      "1.21.1",
      25571,
    );
    creative.settings.motd = "Build anything";
    this.boot("lobby");
  }

  /** Prints `perSecond` console lines a second for `seconds` (performance tests). */
  flood(id: string, perSecond: number, seconds: number): void {
    const tick = 50;
    const batch = Math.max(1, Math.round((perSecond * tick) / 1000));
    const ticks = Math.round((seconds * 1000) / tick);
    let n = 0;
    for (let t = 0; t < ticks; t++) {
      this.later(t * tick, () => {
        for (let i = 0; i < batch; i++) {
          n++;
          this.say(
            id,
            `[Server thread/INFO]: line ${n} of the flood, with some text to make it a realistic length`,
          );
        }
      });
    }
  }

  /** Stops every timer (tests and hot reload). */
  dispose(): void {
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
  }

  /** The machines methods, when this is this computer's engine (FakeMachines). */
  machines?: {
    handles(method: string): boolean;
    handle(method: string, params: Record<string, unknown>): Promise<unknown>;
  };

  /** Sends an event to subscribers (FakeMachines' install output). */
  emitEvent(event: Event): void {
    this.emit(event);
  }

  async call(method: string, params: object): Promise<unknown> {
    if (this.machines?.handles(method)) {
      await this.wait(40);
      return wire(await this.machines.handle(method, params as Record<string, unknown>));
    }
    const handler = (this.handlers as Record<string, (p: object) => unknown>)[method];
    if (!handler) throw new RpcError(ErrorCode.NoMethod, `no method "${method}"`);
    await this.wait(40);
    return wire(await handler(params));
  }

  subscribe(filter: SubscribeParams, on: (event: Event) => void): Unsubscribe {
    const listener = { filter, on };
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  // Helpers ------------------------------------------------------------------------

  private add(
    id: string,
    name: string,
    egg: string,
    game: string,
    version: string,
    port: number,
    runtime: "native" | "container" = "native",
  ): FakeServer {
    const server: FakeServer = {
      id,
      name,
      egg,
      game,
      version,
      state: "stopped",
      port,
      runtime,
      memory: 2048,
      lines: [],
      seq: 0,
      files: fakeFiles(port, name),
      sizes: new Map(FAKE_SIZES),
      modified: new Map(),
      transfers: [],
      backups: [],
      backupKeep: { ...LOCAL_KEEP },
      copyTo: [],
      copyKeep: {},
      copies: new Map(),
      includeDatabases: true,
      online: [],
      people: {
        whitelist: ["Steve", "Alex", "Notch"],
        ops: ["Steve"],
        banned: [["Griefer42", "Burned down spawn"]],
        whitelistOn: true,
      },
      error: null,
      diagnosis: null,
      busy: null,
      settings: {
        protected: false,
        values: [
          {
            key: "MEMORY",
            label: "Memory (MB)",
            default: "2048",
            help: "How much memory the server may use.",
            value: "2048",
            kind: "number",
            min: 512,
            max: 32768,
          },
          {
            key: "SERVER_PORT",
            label: "Port",
            default: String(port),
            help: "The port players connect to.",
            value: String(port),
            kind: "port",
          },
          ...(egg.startsWith("minecraft")
            ? [
                {
                  key: "RCON_PORT",
                  label: "RCON port",
                  default: String(port + 10),
                  help: "For remote admin tools. Off unless RCON is on.",
                  value: String(port + 10),
                  kind: "port" as const,
                  advanced: true,
                },
              ]
            : []),
          {
            key: "MAX_PLAYERS",
            label: "Max players",
            default: "20",
            help: null,
            value: "20",
            kind: "number",
          },
          {
            key: "DIFFICULTY",
            label: "Difficulty",
            default: "normal",
            help: null,
            options: ["peaceful", "easy", "normal", "hard"],
            value: "normal",
            kind: "text",
          },
          {
            key: "JVM_FLAGS",
            label: "Extra Java flags",
            default: "",
            help: "Added to the java command line.",
            value: "",
            kind: "text",
            advanced: true,
          },
        ],
        autostart: false,
        auto_restart: true,
        upnp: false,
        stop_when_empty_minutes: null,
        counts_players: true,
        auto_update: false,
        // Both read from its schedules and backupKeep (see serverSettings).
        backup_every_hours: null,
        backups_keep: LOCAL_KEEP.last,
        group: null,
        runtimes: [runtime],
        java: runtime === "native" ? 21 : null,
        java_choices: runtime === "native" ? [8, 11, 17, 21, 25] : [],
        motd: egg.startsWith("minecraft") ? name : null,
        has_versions: Boolean(version),
        memory: egg.startsWith("minecraft")
          ? { recommended_mb: 4096, total_mb: 16384, others_mb: 0 }
          : { recommended_mb: 4096, total_mb: 16384, others_mb: 2048 },
      },
      addons: fakeAddons(egg, version),
      schedules: egg.startsWith("minecraft")
        ? [
            scheduleView(
              {
                id: "nightly",
                name: "Nightly restart",
                enabled: true,
                only_when_running: true,
                players: "any",
                when: {
                  type: "daily",
                  time: "04:00",
                  days: ["mon", "tue", "wed", "thu", "fri", "sat", "sun"],
                  more_times: [],
                },
                steps: [
                  { type: "warn", minutes: 5, about: "The server restarts" },
                  { type: "backup" },
                  { type: "restart" },
                ],
              },
              { last_run: minutesAgo(20 * 60), last_ok: true, last_message: "Done" },
            ),
            scheduleView(
              {
                id: "evening",
                name: "Evening announcement",
                enabled: true,
                only_when_running: true,
                players: "some",
                when: { type: "every", minutes: 60, from: "17:00", until: "22:00", days: null },
                steps: [{ type: "command", text: "say Vote for the server to get a reward!" }],
              },
              {
                last_run: minutesAgo(26 * 60),
                last_ok: false,
                last_message: "Stopped at step 1 (say …): the server isn't running.",
              },
            ),
            // What "every 6 hours" on the Backups tab is.
            scheduleView(
              {
                id: "auto-backup",
                name: "Automatic backup",
                enabled: true,
                only_when_running: true,
                players: "any",
                when: { type: "every", minutes: 360, from: null, until: null, days: null },
                steps: [{ type: "backup" }],
              },
              { last_run: minutesAgo(90), last_ok: true, last_message: "Done" },
            ),
          ]
        : [],
      activity: [
        { time: minutesAgo(3), kind: "power", text: "Started", actor: "you", event: "start" },
        {
          time: minutesAgo(90),
          kind: "backup",
          text: "Backed up automatically",
          actor: "auto",
          event: "backup",
          tab: "backups",
        },
        {
          time: minutesAgo(60 * 20),
          kind: "schedule",
          text: "Ran Nightly restart",
          actor: "schedule",
          tab: "schedules",
        },
        {
          time: minutesAgo(60 * 26),
          kind: "settings",
          text: "Changed settings",
          actor: "you",
          tab: "settings",
        },
        {
          time: minutesAgo(60 * 50),
          kind: "install",
          text: `Installed ${game} ${version}`.trim(),
          actor: "you",
        },
      ].map(fill),
      trash: [
        {
          entry: "t1",
          path: "plugins/OldPlugin.jar",
          is_dir: false,
          size: 182_000,
          deleted: minutesAgo(60 * 30),
          expires: "goes in 6 days",
        },
      ],
      shared: false,
      domain: null,
      forwarded: false,
    };
    this.servers.set(id, server);
    return server;
  }

  private appSettings: Record<string, unknown> = { ...APP_SETTINGS };
  /** The `raptr` arguments each AI tool was set up with (Claude Code from the start). */
  private aiSetUp: Record<string, string[]> = { "claude-code": ["mcp"] };

  /** `raptr mcp`'s arguments for the tool groups in the settings, as the engine makes them. */
  private mcpArgs(): string[] {
    const order = ["core", "games", "databases", "blueprints", "network", "advanced"];
    const picked = (this.appSettings.mcp_tools as string[] | undefined) ?? [];
    if (picked.includes("all")) return ["mcp", "--tools", "all"];
    const groups = order.filter((g) => g === "core" || picked.includes(g));
    if (groups.length === order.length) return ["mcp", "--tools", "all"];
    return groups.length > 1 ? ["mcp", "--tools", groups.join(",")] : ["mcp"];
  }

  /** Where servers are kept (Settings → Storage), and a move under way: it runs on the
   *  clock, about three seconds, so the progress can be seen. */
  private storage: {
    custom: string | null;
    move: { to: string; started: number; error: string | null; switched: boolean } | null;
  } = { custom: null, move: null };

  private storageView() {
    const dataDir = "/fake/Raptr";
    const total = 5_368_709_120;
    const m = this.storage.move;
    let moving = null;
    let running = false;
    if (m) {
      const t = Date.now() - m.started;
      const phase = m.error
        ? "failed"
        : t < 600
          ? "stopping"
          : t < 3000
            ? "copying"
            : t < 3400
              ? "cleaning"
              : "done";
      if ((phase === "cleaning" || phase === "done") && !m.switched) {
        m.switched = true;
        this.storage.custom = m.to === dataDir ? null : m.to;
      }
      running = phase !== "done" && phase !== "failed";
      const done =
        phase === "stopping"
          ? 0
          : phase === "copying"
            ? Math.round((total * (t - 600)) / 2400)
            : total;
      moving = {
        to: m.to,
        phase: phase as "stopping" | "copying" | "cleaning" | "done" | "failed",
        done_bytes: m.error ? 0 : done,
        total_bytes: total,
        error: m.error,
      };
    }
    return {
      data_dir: dataDir,
      servers_dir: this.storage.custom ?? dataDir,
      custom: this.storage.custom !== null,
      size_bytes: running ? null : total,
      free_bytes: 214_748_364_800,
      moving,
    };
  }
  private destinations: FakeDestination[] = [
    {
      id: "b2",
      name: "Backblaze B2",
      kind: "s3",
      folder: null,
      s3: {
        endpoint: "https://s3.us-west-004.backblazeb2.com",
        region: "us-west-004",
        bucket: "my-raptr-backups",
        prefix: "raptr",
        access_key_id: "004a1b2c3d4e5f60000000001",
        path_style: false,
      },
      encrypted: true,
      secret: "K004secret",
    },
    {
      id: "drive",
      name: "External drive",
      kind: "folder",
      folder: "/Volumes/Backup Drive/Raptr",
      s3: null,
      encrypted: false,
      secret: "",
    },
  ];

  private destinationView(d: FakeDestination): Result<"backup_destinations_list">[number] {
    const { secret: _, ...rest } = d;
    return {
      ...rest,
      servers: [...this.servers.values()].filter((s) => s.copyTo.includes(d.id)).map((s) => s.id),
    };
  }

  private destination(id: string): FakeDestination {
    const d = this.destinations.find((x) => x.id === id);
    if (!d)
      throw new RpcError(ErrorCode.Failed, `no destination "${id}"; call backup_destinations_list`);
    return d;
  }

  private overview(s: FakeServer): Result<"backups_overview"> {
    return {
      local_bytes: 913_000_000,
      local_free: 212_000_000_000,
      keep: s.backupKeep,
      // From its schedules, as the engine does.
      every_hours: backupEveryHours(this.liveSchedules(s)),
      next: nextBackup(this.liveSchedules(s)),
      copies: s.copyTo.flatMap((to) => {
        const d = this.destinations.find((x) => x.id === to);
        if (!d) return [];
        const c = s.copies.get(to) ?? {
          destination: to,
          state: "idle" as const,
          done: 0,
          total: 0,
          last_copied: null,
          error: null,
          used_bytes: null,
        };
        return [{ ...c, name: d.name, kind: d.kind, keep: s.copyKeep[to] ?? REMOTE_KEEP }];
      }),
      include_databases: s.includeDatabases,
    };
  }

  /** Copies a backup to a destination, a few seconds of progress. */
  private copyBackup(s: FakeServer, name: string, to: string): void {
    const backup = s.backups.find((b) => b.name === name);
    if (!backup) return;
    const total = Math.max(backup.added, 2_000_000);
    const copy: FakeCopy = {
      destination: to,
      state: "copying",
      done: 0,
      total,
      last_copied: s.copies.get(to)?.last_copied ?? null,
      error: null,
      used_bytes: s.copies.get(to)?.used_bytes ?? null,
    };
    s.copies.set(to, copy);
    this.emit({ type: "backups_changed", id: s.id });
    const step = (n: number) =>
      this.later(400, () => {
        copy.done = Math.min(total, Math.round((total * n) / 6));
        if (n < 6) {
          this.emit({ type: "backups_changed", id: s.id });
          step(n + 1);
          return;
        }
        copy.state = "idle";
        copy.last_copied = new Date().toISOString();
        copy.used_bytes = (copy.used_bytes ?? 0) + backup.added;
        if (!backup.locations.includes(to)) backup.locations.push(to);
        this.record(s.id, "backup", `Copied the backup to ${this.destination(to).name}`);
        this.emit({ type: "backups_changed", id: s.id });
      });
    step(1);
  }

  /** What's in a backup's folder: the server's files as they are (a fake's snapshot). */
  private backupFolder(s: FakeServer, dir: string): Result<"backup_files"> {
    const prefix = dir ? `${dir}/` : "";
    const seen = new Map<string, Result<"backup_files">[number]>();
    for (const [path, text] of s.files) {
      if (!path.startsWith(prefix)) continue;
      const rest = path.slice(prefix.length);
      const [head, ...more] = rest.split("/");
      if (!head) continue;
      const size = s.sizes.get(path) ?? new TextEncoder().encode(text).length;
      const child = `${prefix}${head}`;
      const entry = seen.get(child) ?? {
        path: child,
        name: head,
        is_dir: more.length > 0,
        size: 0,
        changed: more.length > 0 ? null : /region|latest\.log|\.json$/.test(child),
      };
      entry.size += size;
      seen.set(child, entry);
    }
    return [...seen.values()].sort(
      (a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name),
    );
  }
  private github: Result<"github_status"> = {
    machine: "This Mac",
    connected: false,
    login: null,
    expires: null,
    expired: false,
    can_write: false,
    other_token: false,
  };
  private playit: Result<"playit_account"> = { state: "not_linked", url: null, error: null };
  private link: Result<"link_status"> = {
    state: "not_linked",
    code: null,
    url: null,
    expires_at: null,
    cloud_url: null,
    machine_id: null,
    connection: null,
    sessions: 0,
    error: null,
    account: null,
  };

  private nextJob = 0;
  /** Finished exports kept for export_download, by what transfers_list's path says. */
  private readonly exports = new Map<string, string>();
  /** Logs waiting to be shared, by preview id. */
  private readonly logPreviews = new Map<string, { id: string; text: string }>();
  private sharedLogs = 0;

  private modpackPlan(version?: string | null, path?: string | null) {
    if (version && path)
      throw new RpcError(ErrorCode.InvalidParams, "pass a version or a path, not both");
    if (path) {
      try {
        return filePlan(path);
      } catch (e) {
        throw new RpcError(ErrorCode.Failed, (e as Error).message);
      }
    }
    const found = version ? packPlan(version) : null;
    if (!found) throw new RpcError(ErrorCode.Failed, "That isn't a Modrinth project.");
    return found;
  }

  /** A modpack server: made like create_server's, installing the pack's files. */
  private makeModpackServer(
    name: string,
    egg: string,
    plan: Result<"modpack_plan">,
    pack: Result<"server_status">["modpack"] = null,
  ): Result<"modpack_create"> {
    if (!name.trim()) throw new RpcError(ErrorCode.InvalidParams, "give the server a name");
    let id =
      name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, "-")
        .replace(/^-|-$/g, "") || "server";
    while (this.servers.has(id)) id += "-2";
    const server = this.add(id, name.trim(), egg, "Minecraft: Java Edition", plan.minecraft, 25566);
    server.state = "installing";
    server.memory = plan.memory;
    server.modpack = pack;
    const say = (text: string) => this.say(id, `[raptr] ${text}`, "raptr");
    say(`Installing ${plan.loader} ${plan.loader_version} for Minecraft ${plan.minecraft}…`);
    this.emit({ type: "servers_changed" });
    const total = plan.server_files;
    this.later(600, () => say(`Downloading the modpack ${plan.title}…`));
    this.later(900, () => say(`Downloading ${total} modpack files…`));
    for (let i = 1; i <= 4; i++)
      this.later(900 + i * 300, () =>
        say(`Modpack files: ${Math.round((total * i) / 4)} of ${total}`),
      );
    this.later(2400, () => say("Copying the modpack's settings…"));
    this.later(2600, () => {
      const label = plan.version_number ? `${plan.title} ${plan.version_number}` : plan.title;
      say(`Installed the modpack ${label}.`);
      this.record(id, "install", `Installed modpack ${label}`);
      this.setState(id, "stopped");
    });
    return {
      id,
      version: plan.minecraft,
      state: "installing",
      next: `It's installing ${plan.title}.`,
    };
  }

  /** Lists a new running transfer. */
  private transfer(
    s: FakeServer,
    t: Pick<FakeTransfer, "kind" | "label" | "dir" | "total" | "current">,
  ): FakeTransfer {
    const job: FakeTransfer = {
      job: ++this.nextJob,
      id: s.id,
      done: 0,
      files: null,
      state: "running",
      error: null,
      path: null,
      skipped: null,
      ...t,
    };
    s.transfers.push(job);
    return job;
  }

  private finishTransfer(t: FakeTransfer, state: "done" | "failed" | "cancelled", error?: string) {
    t.state = state;
    t.error = error ?? null;
    t.finished = Date.now();
  }

  /** `path`, or "name (2).ext", … if it's taken. */
  private freePath(s: FakeServer, path: string): string {
    if (!s.files.has(path)) return path;
    const slash = path.lastIndexOf("/");
    const dot = path.lastIndexOf(".");
    const [stem, ext] = dot > slash + 1 ? [path.slice(0, dot), path.slice(dot)] : [path, ""];
    for (let n = 2; ; n++) if (!s.files.has(`${stem} (${n})${ext}`)) return `${stem} (${n})${ext}`;
  }

  private recordFull(id: string, entry: Omit<EntryIn, "time">): void {
    this.server(id).activity.unshift(fill({ time: new Date().toISOString(), ...entry }));
    this.emit({ type: "activity", id });
  }

  private playitShare(s: FakeServer): Result<"network_info">["playit"] {
    if (!s.shared) return { phase: "off", address: null, message: null };
    return s.state === "running"
      ? { phase: "online", address: "lucky-fox.joinmc.link", message: null }
      : { phase: "waiting", address: null, message: "It goes online when the server starts." };
  }

  private networkCheck(s: FakeServer): Result<"network_check"> {
    const steps: Result<"network_check">["steps"] = [];
    const running = s.state === "running";
    steps.push(
      running
        ? step("running", "The server is running", "ok", "It's running.")
        : step(
            "running",
            "The server is running",
            "fail",
            "It's stopped, so nothing can join.",
            "start",
          ),
    );
    const go = running;
    steps.push(
      go
        ? step(
            "local",
            "Answers on this computer",
            "ok",
            `It answered on 127.0.0.1:${s.port} in 2 ms.`,
          )
        : step("local", "Answers on this computer", "skipped", "Start it first."),
    );
    steps.push(
      go
        ? step("lan", "Answers on your network", "ok", `It answered on 192.168.1.24:${s.port}.`)
        : step("lan", "Answers on your network", "skipped", "Start it first."),
    );
    steps.push(step("firewall", "The firewall lets it in", "ok", "The macOS firewall is off."));
    steps.push(
      step(
        "router",
        "The router can forward",
        "ok",
        "The router answers UPnP and has a public address (203.0.113.9).",
      ),
    );
    steps.push(
      !go
        ? step("forwarded", "The port is forwarded", "skipped", "Start it first.")
        : s.forwarded
          ? step(
              "forwarded",
              "The port is forwarded",
              "ok",
              `The router forwards ${s.port} to this computer.`,
            )
          : step(
              "forwarded",
              "The port is forwarded",
              "fail",
              `The router doesn't forward port ${s.port} to this computer.`,
              s.settings.upnp ? "forward_now" : "upnp_on",
            ),
    );
    steps.push(
      !go || !s.forwarded
        ? step(
            "internet",
            "Reachable from the internet",
            "skipped",
            "Needs the port forwarded first.",
          )
        : step(
            "internet",
            "Reachable from the internet",
            "ok",
            `It answered at 203.0.113.9:${s.port}.`,
          ),
    );
    const share = this.playitShare(s);
    steps.push(
      share.phase === "off"
        ? step("playit", "playit.gg tunnel", "skipped", "Not shared through playit.gg.", "playit")
        : share.phase === "online"
          ? step("playit", "playit.gg tunnel", "ok", `Online at ${share.address}.`)
          : step("playit", "playit.gg tunnel", "warn", share.message ?? "Not online yet."),
    );
    const join_address =
      share.address ??
      (go && s.forwarded ? `203.0.113.9${s.port === 25565 ? "" : `:${s.port}`}` : null);
    return { steps, join_address };
  }

  private record(id: string, kind: string, text: string): void {
    this.server(id).activity.unshift(
      fill({ time: new Date().toISOString(), kind, text, actor: "you" }),
    );
    this.emit({ type: "activity", id });
  }

  private serverSettings(s: FakeServer): Result<"server_settings"> {
    return {
      id: s.id,
      name: s.name,
      runtime: s.runtime,
      version: s.version,
      ...s.settings,
      backup_every_hours: backupEveryHours(this.liveSchedules(s)),
      backups_keep: s.backupKeep.last,
    };
  }

  /** The server's schedules with their next runs worked out afresh. */
  private liveSchedules(s: FakeServer): Result<"schedules_list"> {
    return s.schedules.map((v) => scheduleView({ ...v, id: v.id ?? "" }, v));
  }

  private needsConfirm(confirm: boolean | undefined, what: string): void {
    if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, what);
  }

  private blueprintStatus(s: FakeServer): Result<"blueprint_status"> {
    if (s.blueprint) {
      const synced = s.blueprint.synced?.commit;
      return {
        ...s.blueprint,
        latest: BLUEPRINT_HEAD,
        behind: !!synced && synced !== BLUEPRINT_HEAD,
        databases: this.databases.blueprintDatabases(s.id),
      };
    }
    return {
      linked: false,
      repo: null,
      ref: null,
      path: null,
      server: null,
      sync_before_start: false,
      sync_at_next_start: false,
      synced: null,
      pinned: null,
      auto: "notify",
      latest: null,
      behind: false,
      dev: false,
      trusted: false,
      profile: null,
      problem: null,
      databases: [],
    };
  }

  /** A sync's databases: the blueprint's made once and linked to this server. */
  private syncDatabases(s: FakeServer): void {
    const repo = s.blueprint?.repo;
    if (!repo) return;
    for (const d of blueprintDatabases(repo))
      this.databases.blueprintSync(blueprintTitle(repo), d.label, s.id, d.plugins);
  }

  private linked(id: string): FakeServer {
    const s = this.server(id);
    if (!s.blueprint)
      throw new RpcError(ErrorCode.Failed, "This server isn't linked to a blueprint.");
    return s;
  }

  private blueprintPreview(s: FakeServer): Result<"blueprint_preview"> {
    const synced = s.blueprint?.synced?.commit ?? null;
    const set = !!s.blueprintSecrets?.DB_PASSWORD;
    const commit = s.blueprint?.pinned ?? BLUEPRINT_HEAD;
    return {
      commit,
      subject: BLUEPRINT_COMMITS[commit] ?? "A pinned release",
      synced,
      changes:
        synced === commit
          ? []
          : [
              {
                path: "server.properties",
                change: "update",
                from: "merge",
                plugin: null,
                version: null,
              },
              {
                path: "plugins/ViaVersion-5.12.3.jar",
                change: "add",
                from: "plugin",
                plugin: "viaversion",
                version: "5.12.3",
              },
              {
                path: "plugins/LuckPerms/config.yml",
                change: "add",
                from: "template",
                plugin: null,
                version: null,
              },
              {
                path: "bukkit.yml",
                change: "changed_on_server",
                from: "copy",
                plugin: null,
                version: null,
              },
              {
                path: "plugins/OldThing.jar",
                change: "remove",
                from: "remove",
                plugin: null,
                version: null,
              },
            ],
      notes: set ? [] : ["Fill in the secrets it needs; files that use them are made then."],
      secrets: [
        {
          name: "DB_PASSWORD",
          ask: "The database password",
          optional: false,
          generate: false,
          set,
        },
        { name: "FORWARDING_SECRET", ask: null, optional: false, generate: true, set: true },
      ],
      settings: synced === commit ? [] : ["Memory: 4096 → 6144 MB"],
      once: synced === commit ? [] : ["lp group default permission set essentials.home true"],
      trusted: s.blueprint?.trusted ?? false,
      runs_here: !s.inContainer,
      profiles: BLUEPRINT_PROFILES,
      databases: blueprintDatabases(s.blueprint?.repo).flatMap((d) =>
        this.databases.blueprintPreview(
          blueprintTitle(s.blueprint?.repo ?? ""),
          d.label,
          s.id,
          d.plugins,
        ),
      ),
    };
  }
  private uploadSeq = 0;
  private readonly uploads = new Map<
    string,
    { id: string | null; path: string; size: number; data: string }
  >();

  private upload(upload: string) {
    const up = this.uploads.get(upload);
    if (!up) throw new RpcError(ErrorCode.Failed, "That upload isn't going on.");
    return up;
  }

  private server(id: string): FakeServer {
    const server = this.servers.get(id);
    if (!server)
      throw new RpcError(
        ErrorCode.NotFound,
        `no server with id "${id}"; call list_servers to see them`,
      );
    return server;
  }

  private emit(event: Event): void {
    // Database hosts' events aren't a server's.
    const id = "id" in event && !event.type.startsWith("db_") ? event.id : null;
    for (const { filter, on } of this.listeners) {
      if (event.type === "console" && !filter.console) continue;
      const chatty = ["stats", "players", "db_host_stats"].includes(event.type);
      if (chatty && !filter.stats) continue;
      if (id && filter.servers && !filter.servers.includes(id)) continue;
      on(event);
    }
  }

  private say(id: string, text: string, source = "server"): void {
    const server = this.server(id);
    const line = { seq: ++server.seq, source, text };
    server.lines.push(line);
    if (server.lines.length > 2000) server.lines.shift();
    this.emit({ type: "console", id, line });
  }

  private setState(id: string, state: State, error: string | null = null): void {
    const server = this.server(id);
    server.state = state;
    server.error = error;
    this.say(id, `[raptr] state: ${state}`, "raptr");
    this.emit({ type: "state", id, state, error });
  }

  private wait(ms: number): Promise<void> {
    return new Promise((resolve) => this.later(ms, resolve));
  }

  private later(ms: number, run: () => void): void {
    const timer = setTimeout(() => {
      this.timers.delete(timer);
      run();
    }, ms * this.speed);
    this.timers.add(timer);
  }

  private boot(id: string): void {
    const server = this.server(id);
    server.diagnosis = null;
    this.setState(id, "starting");
    const boot = [
      `Starting minecraft server version ${server.version || "1.0"}`,
      "Loading properties",
      `Starting Minecraft server on *:${server.port}`,
      'Preparing level "world"',
      "Preparing spawn area: 84%",
      'Done (3.214s)! For help, type "help"',
    ];
    boot.forEach((text, i) => {
      this.later(150 * (i + 1), () => this.say(id, `[Server thread/INFO]: ${text}`));
    });
    this.later(150 * (boot.length + 1), () => {
      if (server.state !== "starting") return;
      this.setState(id, "running");
      if (server.settings.upnp) server.forwarded = true;
      this.recordFull(id, { kind: "power", text: "Started", actor: "you", event: "start" });
      this.tick(id, 0);
    });
  }

  private tick(id: string, n: number): void {
    const server = this.servers.get(id);
    if (server?.state !== "running") return;
    if (this.speed === 0 && n > 3) return;
    const cpu = Math.round((8 + Math.random() * 18) * 10) / 10;
    this.emit({
      type: "stats",
      id,
      cpu_percent: cpu,
      memory_mb: 1100 + Math.round(Math.random() * 400),
    });
    if (n % 3 === 1) {
      this.say(id, CHAT[n % CHAT.length] as string);
      server.online = n % 2 ? ["Steve", "Alex"] : ["Steve"];
      this.emit({
        type: "players",
        id,
        players: { online: server.online.length, max: 20, names: server.online },
      });
    }
    this.later(2000, () => this.tick(id, n + 1));
  }

  private stopNow(id: string, killed: boolean): void {
    const server = this.server(id);
    server.online = [];
    server.forwarded = false;
    this.recordFull(id, {
      kind: "power",
      text: killed ? "Killed" : "Stopped",
      actor: "you",
      event: "stop",
    });
    if (killed) {
      this.setState(id, "stopped");
    } else {
      this.setState(id, "stopping");
      this.say(id, "[Server thread/INFO]: Stopping the server");
      this.later(600, () => this.setState(id, "stopped"));
    }
    this.emit({ type: "stats", id, cpu_percent: null, memory_mb: null });
    this.emit({ type: "players", id, players: null });
  }

  private summary(s: FakeServer): Result<"list_servers">[number] {
    return {
      id: s.id,
      name: s.name,
      game: s.game,
      recipe: s.egg.replace("/", "-"),
      version: s.version,
      state: s.state,
      port: s.port,
      players: s.state === "running" ? { online: s.online.length, max: 20 } : null,
      group: s.settings.group ?? null,
      protected: s.settings.protected,
      native: s.runtime === "native",
    };
  }

  // Callers through Raptr Cloud (the fake relay hands their token's perms) ---------------

  /** Calls a method as `caller`, checked as the engine checks it: their permissions, a
   *  protected server's guarded actions, and the reason its power actions need. */
  async callAs(caller: Caller, method: string, params: object): Promise<unknown> {
    if (caller.kind === "owner") return this.call(method, params);
    const p = params as { id?: unknown; reason?: unknown };
    const perm = PERMISSIONS[method as MethodName];
    if (!perm) throw new RpcError(ErrorCode.NoMethod, `no method "${method}"`);
    const id = typeof p.id === "string" && p.id ? p.id : null;
    const server = id && perm !== "admin" ? this.servers.get(id) : undefined;
    const ref = server ? { id: server.id, group: server.settings.group } : id ? { id } : null;
    const ok =
      perm === "admin"
        ? allowed(caller.perms, "admin")
        : allowed(caller.perms, perm, id ? ref : null);
    if (!ok)
      throw new RpcError(
        ErrorCode.Forbidden,
        "You don't have permission to do that here. Ask an owner or admin of this machine's organisation.",
      );
    // On a server that runs on the computer itself, changing what runs is for admins.
    if (
      server &&
      nativeLocked(caller, { native: server.runtime === "native" }) &&
      changesWhatRuns(method, params)
    )
      throw new RpcError(ErrorCode.Forbidden, NATIVE_REFUSAL);
    if (
      method === "server_settings_set" &&
      "protected" in params &&
      !allowed(caller.perms, "admin")
    )
      throw new RpcError(ErrorCode.Forbidden, "Only an owner or admin can protect a server.");
    if (server?.settings.protected) {
      if (GUARDED.has(method) && !caller.perms.protected)
        throw new RpcError(
          ErrorCode.Forbidden,
          "This server is protected: only an owner or admin can do that.",
        );
      if (POWER.has(method)) {
        const reason = typeof p.reason === "string" ? p.reason.trim() : "";
        if (!reason || reason.length > 200)
          throw new RpcError(
            ErrorCode.ReasonRequired,
            "This server is protected: say why you're doing this.",
          );
      }
    }
    if (method === "list_servers") {
      const all = (await this.call(method, params)) as Result<"list_servers">;
      return all.filter((s) => this.visible(caller, s.id));
    }
    const result = await this.call(method, params);
    if (method === "hello") return { ...(result as object), caller };
    if (server && POWER.has(method)) {
      const reason = typeof p.reason === "string" ? p.reason.trim() : "";
      const done: Record<string, string> = {
        start: "Started",
        start_without_databases: "Started",
        stop: "Stopped",
        restart: "Restarted",
        kill: "Force stopped",
      };
      const credit = {
        actor: "cloud",
        by: `${caller.name ?? "Someone"}${caller.role ? ` (${caller.role})` : ""} via Raptr Cloud`,
        detail: reason ? `Reason: ${reason}` : null,
      };
      // The entry the action just wrote gets the credit; else one of its own.
      const last = server.activity[0];
      if (
        last?.kind === "power" &&
        last.actor === "you" &&
        Date.now() - Date.parse(last.time) < 2000
      ) {
        Object.assign(last, credit);
        this.emit({ type: "activity", id: server.id });
      } else
        this.recordFull(server.id, {
          kind: "power",
          text: done[method] ?? method,
          event: method === "start_without_databases" ? "start" : method,
          ...credit,
        });
    }
    return result;
  }

  /** Whether `caller` sees this server (status on it). */
  visible(caller: Caller, id: string): boolean {
    const s = this.servers.get(id);
    return allowed(caller.perms, "status", { id, group: s?.settings.group });
  }

  /** Whether `caller` hears this event: a server's needs status or console.read on it. */
  hears(caller: Caller, event: Event): boolean {
    if (caller.kind === "owner") return true;
    const id = "id" in event && !event.type.startsWith("db_") ? event.id : null;
    if (!id) return allowed(caller.perms, "status");
    const s = this.servers.get(id);
    const ref = { id, group: s?.settings.group };
    if (event.type === "console") return allowed(caller.perms, "console.read", ref);
    return allowed(caller.perms, "status", ref);
  }

  // Methods --------------------------------------------------------------------------

  private readonly handlers: { [M in MethodName]: Handler<M> } = {
    hello: () => ({
      app: "raptr",
      version: this.version,
      protocol: 1,
      window: true,
      guest: null,
      pid: 0,
      data_dir: "/fake",
      methods: Object.keys(this.handlers),
      machine: {
        name: this.hostname,
        os: this.hostname === "studio" ? "macos" : "linux",
        arch: "aarch64",
      },
      link_machine_id: this.linkMachineId,
      caller: OWNER_CALLER,
    }),
    show_window: () => ({ shown: true }),
    handoff: () => {
      throw new RpcError(
        ErrorCode.Failed,
        "this Raptr isn't a guest engine: it doesn't hand its servers over",
      );
    },
    list_servers: () => [...this.servers.values()].map((s) => this.summary(s)),
    server_status: ({ id }) => {
      const s = this.server(id);
      const running = s.state === "running";
      return {
        ...this.summary(s),
        players: running ? { online: s.online.length, max: 20, names: s.online } : null,
        recipe_name: s.name,
        runtime: s.runtime,
        last_error: s.error,
        busy: s.busy,
        address: `192.168.1.24:${s.port}`,
        memory_mb: running ? 1240 : null,
        cpu_percent: running ? 12.5 : null,
        folder: `/fake/servers/${s.id}`,
        auto_restart: true,
        autostart: false,
        addon_kinds: s.egg.startsWith("minecraft/") ? ["plugin", "datapack"] : [],
        takes_commands: s.egg !== "steam/valheim",
        config_files: configFilesOf(s.egg),
        backup_skip: s.egg.startsWith("steam/")
          ? ["valheim_server_Data", "steamcmd", "steamapps"]
          : [],
        features: featuresOf(s.egg),
        mods:
          s.egg === "steam/valheim"
            ? { source: "thunderstore", site: "Thunderstore", ready: true, note: null }
            : null,
        workshop: null,
        game_worlds: s.egg === "standalone/terraria",
        java_needed: null,
        diagnosis: s.diagnosis,
        modpack: s.modpack ?? null,
      };
    },
    eggs_search: ({ query, category, limit }) => {
      const words = (query ?? "").toLowerCase().split(/\s+/).filter(Boolean);
      const entries = CATALOG.filter(
        (e) =>
          (!category || e.category === category) &&
          words.every((w) => `${e.name} ${e.description} ${e.category}`.toLowerCase().includes(w)),
      );
      return {
        total: entries.length,
        entries: entries.slice(0, limit ?? 20),
        presets: [
          {
            preset: "survival-with-friends",
            name: "Survival with friends",
            description: "Paper with a whitelist, normal difficulty and a daily backup.",
            egg: "minecraft/paper",
            addons: [],
            whitelist: true,
          },
          {
            preset: "valheim-with-friends",
            name: "Valheim with friends",
            description:
              "A private Valheim world for your group, with crossplay, a daily backup and a nightly restart.",
            egg: "steam/valheim",
            addons: [],
            whitelist: false,
          },
        ].filter((p) => words.every((w) => p.name.toLowerCase().includes(w))),
      };
    },
    versions: () => [
      { id: "1.21.4", stable: true },
      { id: "1.21.3", stable: true },
      { id: "1.21.1", stable: true },
      { id: "1.20.6", stable: true },
    ],
    create_server: ({ name, egg, preset, version, whitelist, operators }) => {
      const entry = CATALOG.find((e) => e.egg === (egg ?? "minecraft/paper"));
      if (!entry && !preset)
        throw new RpcError(ErrorCode.InvalidParams, `There's no egg called ${egg}`);
      let id =
        name
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "-")
          .replace(/^-|-$/g, "") || "server";
      while (this.servers.has(id)) id += "-2";
      const server = this.add(
        id,
        name,
        entry?.egg ?? "minecraft/paper",
        entry?.name ?? "Paper",
        version ?? "1.21.4",
        25566,
      );
      server.state = "installing";
      // A new server starts with nobody on its lists; "Survival with friends" turns the
      // whitelist on, with the players the New server form asked for.
      const ops = (operators ?? []).map((n) => n.trim()).filter(Boolean);
      const allowed = [...ops, ...(whitelist ?? []).map((n) => n.trim()).filter(Boolean)];
      server.people = {
        whitelist: allowed.filter(
          (n, i) => allowed.findIndex((m) => m.toLowerCase() === n.toLowerCase()) === i,
        ),
        ops,
        banned: [],
        whitelistOn: preset === "survival-with-friends",
      };
      this.say(id, "[raptr] Downloading the server…", "raptr");
      this.emit({ type: "servers_changed" });
      this.later(900, () =>
        this.say(id, "[raptr] Checking it against the published checksum…", "raptr"),
      );
      this.later(1800, () => this.setState(id, "stopped"));
      return { id, version: server.version, state: "installing", next: "It's installing now." };
    },
    import_server: ({ path }) => {
      const id = path.split("/").filter(Boolean).pop() ?? "imported";
      this.add(id, id, "minecraft/paper", "Minecraft: Java Edition", "1.21.4", 25567);
      this.emit({ type: "servers_changed" });
      return {
        id,
        detected: "Paper 1.21.4",
        recipe: "minecraft-paper",
        notes: [],
        state: "installing",
        next: "",
      };
    },
    modpacks_search: ({ query, sort }) => searchPacks(query ?? "", sort),
    modpack_versions: ({ project }) => {
      const versions = packVersions(project);
      if (!versions) throw new RpcError(ErrorCode.Failed, "That isn't a Modrinth project.");
      return versions;
    },
    modpack_plan: ({ version, path }) => this.modpackPlan(version, path).plan,
    modpack_create: ({ name, version, path, memory }) => {
      const { plan, egg, project } = this.modpackPlan(version, path);
      // Only a pack from Modrinth is in server_status, as the engine does.
      const pack =
        version && project
          ? {
              project_id: project,
              version_id: version,
              title: plan.title,
              version_number: plan.version_number,
            }
          : null;
      return this.makeModpackServer(name, egg, { ...plan, memory: memory ?? plan.memory }, pack);
    },
    egg_import: () => ({ egg: "egg-imported", name: "Imported egg", notes: [] }),
    egg_export: ({ egg }) => ({ name: egg, format: "PTDL_v2", json: "{}" }),
    delete_server: ({ id, confirm }) => {
      if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, `This deletes the server ${id}.`);
      this.server(id);
      this.servers.delete(id);
      this.databases.serverDeleted(id);
      this.emit({ type: "server_deleted", id });
      this.emit({ type: "servers_changed" });
      return { deleted: id };
    },
    start: ({ id }) => {
      const s = this.server(id);
      if (s.state === "running" || s.state === "starting") return this.summary(s);
      this.boot(id);
      return this.summary(s);
    },
    start_without_databases: ({ id }) => {
      const s = this.server(id);
      if (s.state === "running" || s.state === "starting") return this.summary(s);
      this.boot(id);
      return this.summary(s);
    },
    stop: ({ id }) => {
      this.stopNow(id, false);
      return this.summary(this.server(id));
    },
    restart: ({ id }) => {
      this.stopNow(id, false);
      this.later(700, () => this.boot(id));
      return this.summary(this.server(id));
    },
    kill: ({ id }) => {
      this.stopNow(id, true);
      return this.summary(this.server(id));
    },
    send_command: ({ id, command }) => {
      const cursor = this.server(id).seq;
      this.say(id, `> ${command}`, "raptr");
      this.later(120, () =>
        this.say(
          id,
          `[Server thread/INFO]: ${command.startsWith("say ") ? `[Server] ${command.slice(4)}` : "Done."}`,
        ),
      );
      return { sent: command, cursor };
    },
    console_tail: ({ id, lines, since }) => {
      const s = this.server(id);
      const limit = lines ?? 100;
      if (since !== undefined && since !== null) {
        const newer = s.lines.filter((l) => l.seq > since);
        const page = newer.slice(0, limit);
        return {
          lines: page,
          cursor: page.at(-1)?.seq ?? since,
          more: newer.length > limit,
          missed: 0,
        };
      }
      return { lines: s.lines.slice(-limit), cursor: s.seq, more: false };
    },
    list_files: ({ id, path }) => {
      const s = this.server(id);
      const dir = (path ?? "").replace(/^\/|\/$/g, "");
      const prefix = dir ? `${dir}/` : "";
      const seen = new Map<string, Result<"list_files">[number]>();
      for (const [file, text] of s.files) {
        if (!file.startsWith(prefix)) continue;
        const [first, ...rest] = file.slice(prefix.length).split("/");
        if (!first) continue;
        seen.set(first, {
          name: first,
          path: prefix + first,
          is_dir: rest.length > 0,
          size: rest.length ? 0 : (s.sizes.get(file) ?? text.length),
          modified: rest.length ? FILES_MODIFIED : (s.modified.get(file) ?? FILES_MODIFIED),
        });
      }
      return [...seen.values()].sort(
        (a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name),
      );
    },
    read_file: ({ id, path, as_base64 }) => {
      const s = this.server(id);
      const text = s.files.get(path);
      if (text === undefined) throw new RpcError(ErrorCode.Failed, `${path} doesn't exist`);
      const size = s.sizes.get(path) ?? new TextEncoder().encode(text).length;
      const limit = as_base64 ? MAX_BASE64_BYTES : MAX_TEXT_BYTES;
      if (size > limit) {
        throw new RpcError(
          ErrorCode.Failed,
          `${path} is ${Math.floor(size / 1024)} KB; read_file returns ${as_base64 ? "files as base64" : "text files"} up to ${limit / 1024} KB`,
        );
      }
      const binary = BINARY.test(path) || text.includes("\0");
      const modified = s.modified.get(path) ?? FILES_MODIFIED;
      if (as_base64) {
        const content = IMAGE.test(path) ? TINY_PNG : toBase64(text);
        return { path, content, encoding: "base64", size, modified, binary };
      }
      return { path, content: binary ? "" : text, encoding: "text", size, modified, binary };
    },
    write_file: ({ id, path, content, expected_modified }) => {
      const s = this.server(id);
      const before = s.modified.get(path) ?? FILES_MODIFIED;
      if (expected_modified && !s.files.has(path))
        throw new RpcError(
          ErrorCode.Conflict,
          "It was renamed, moved or deleted since you opened it. Save again to put it back.",
        );
      if (expected_modified && before !== expected_modified) {
        throw new RpcError(
          ErrorCode.Conflict,
          "It changed since you opened it. Reload it, or save again to replace it.",
        );
      }
      // Always later than before, even within the same millisecond.
      const now = Math.max(Date.now(), Date.parse(before) + 1);
      const modified = new Date(now).toISOString();
      s.files.set(path, content);
      s.sizes.delete(path);
      s.modified.set(path, modified);
      return { path, bytes: new TextEncoder().encode(content).length, modified };
    },
    delete_file: ({ id, path, confirm }) => {
      if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, `This moves ${path} to the trash.`);
      const s = this.server(id);
      for (const file of [...s.files.keys()])
        if (file === path || file.startsWith(`${path}/`)) s.files.delete(file);
      return { trashed: path };
    },
    addons_search: (p) => this.server(p.id).addons.search(p),
    addon_categories: ({ id, kind }) => this.server(id).addons.categories(kind ?? "plugin"),
    addon_project: ({ id, project }) => this.server(id).addons.project(project),
    addons_install: ({ id, project, version }) => {
      const r = this.server(id).addons.install(project, version);
      this.record(id, "addons", `Installed ${r.installed.join(", ")}`);
      return r;
    },
    addons_list: ({ id, kind }) => this.server(id).addons.list(kind),
    game_mods_search: ({ query }) =>
      FAKE_MODS.filter((m) =>
        `${m.name} ${m.description}`.toLowerCase().includes((query ?? "").toLowerCase()),
      ),
    game_mods_list: ({ id }) => [...(this.gameMods.get(id) ?? [])],
    game_mods_install: ({ id, mod }) => {
      const hit = FAKE_MODS.find((m) => m.id === mod);
      if (!hit) throw new RpcError(ErrorCode.Failed, `No mod called ${mod}`);
      const list = this.gameMods.get(id) ?? [];
      list.push({
        id: hit.id,
        name: hit.name,
        version: hit.version ?? "1.0.0",
        path: `BepInEx/plugins/${hit.id}`,
      });
      this.gameMods.set(id, list);
      return { installed: [hit.id], note: "Mods load the next time the server starts." };
    },
    game_mods_remove: ({ id, mod }) => {
      this.gameMods.set(
        id,
        (this.gameMods.get(id) ?? []).filter((m) => m.id !== mod),
      );
      return { message: "Removed. It's gone from the next start." };
    },
    game_worlds_list: ({ id }) => {
      const s = this.server(id);
      const active = s.world ?? "World";
      // A new name has no files until the server starts.
      const names = ["World", "Hardmode"];
      return {
        worlds: names
          .filter((n) => !this.deletedWorlds.has(`${id}/${n}`))
          .map((n) => ({
            name: n,
            files: [`saves/Worlds/${n}.wld`],
            size: 4_200_000,
            modified: new Date(Date.now() - 3_600_000).toISOString(),
            active: n === active,
          })),
        setting: "World name",
        active,
      };
    },
    game_world_switch: ({ id, name }) => {
      this.server(id).world = name.trim();
      return { message: `It plays ${name.trim()} from its next start.` };
    },
    game_world_delete: ({ id, name }) => {
      this.deletedWorlds.add(`${id}/${name}`);
      return { message: `Deleted ${name}. It's in the server's trash for 7 days.` };
    },
    workshop_list: () => ({ items: [], collection: false, apply: "restart" }),
    workshop_set: ({ items }) => ({ items, note: "Saved. They're downloaded at the next start." }),
    db_hosts_list: () => this.databases.hostsList(),
    db_host_create: (p) => this.databases.hostCreate(p),
    db_host_power: (p) => this.databases.hostPower(p),
    db_host_settings: (p) => this.databases.hostSettings(p),
    db_host_delete: (p) => this.databases.hostDelete(p),
    db_host_logs: (p) => this.databases.hostLogs(p),
    db_host_backups: (p) => this.databases.hostBackups(p),
    db_host_backup: (p) => this.databases.hostBackup(p),
    db_host_restore: (p) => this.databases.hostRestore(p),
    db_host_keep_data: (p) => this.databases.hostKeepData(p),
    db_host_updates: (p) => this.databases.hostUpdates(p),
    db_host_update: (p) => this.databases.hostUpdate(p),
    db_host_go_back: (p) => this.databases.hostGoBack(p),
    db_host_reach: (p) => this.databases.reach(p),
    db_host_reach_set: (p) => this.databases.reachSet(p),
    db_host_ca: (p) => this.databases.ca(p),
    databases_list: (p) => this.databases.list(p),
    database_create: (p) => this.databases.create(p),
    database_delete: (p) => this.databases.delete(p),
    database_link: (p) => this.databases.link(p),
    database_unlink: (p) => this.databases.unlink(p),
    database_connection: (p) => this.databases.connection(p),
    database_password: (p) => this.databases.password(p),
    database_password_rotate: (p) => this.databases.rotate(p),
    database_plugins: (p) => this.databases.plugins(p),
    database_use_plugin: (p) => this.databases.usePlugin(p),
    database_backups: (p) => this.databases.backups(p),
    database_restore: (p) => this.databases.restore(p),
    database_import: (p) => this.databases.import(p),
    database_export: (p) => this.databases.export(p),
    database_jobs: (p) => this.databases.jobsList(p),
    database_job_cancel: (p) => this.databases.jobCancel(p),
    db_host_metrics: (p) => this.databases.metrics(p),
    db_host_activity: (p) => this.databases.hostActivity(p),
    database_tables: (p) => this.browser.tablesList(p),
    database_table: (p) => this.browser.structure(p),
    database_rows: (p) => this.browser.rows(p),
    database_row_save: (p) => this.browser.rowSave(p),
    database_row_delete: (p) => this.browser.rowDelete(p),
    database_query: (p) => this.browser.query(p),
    database_queries: (p) => this.browser.queries(p),
    database_query_kill: (p) => this.browser.kill(p),
    database_keys: (p) => this.browser.keysList(p),
    database_key: (p) => this.browser.key(p),
    database_key_set: (p) => this.browser.keySet(p),
    database_key_delete: (p) => this.browser.keyDelete(p),
    database_documents: (p) => this.browser.documents(p),
    database_document_save: (p) => this.browser.documentSave(p),
    database_document_delete: (p) => this.browser.documentDelete(p),
    database_find: (p) => this.browser.find(p),
    database_reader: (p) => this.browser.readerView(p),
    database_reader_add: (p) => this.browser.readerAdd(p),
    database_reader_password: (p) => this.browser.readerPassword(p),
    database_reader_rotate: (p) => this.browser.readerRotate(p),
    database_reader_remove: (p) => this.browser.readerRemove(p),
    backups_list: ({ id }) => this.server(id).backups,
    backup_create: ({ id, label }) => {
      const s = this.server(id);
      const now = new Date().toISOString();
      const backup = {
        name: now.slice(0, 19).replace("T", "_").replaceAll(":", "-"),
        created: now,
        size: 482_000_000,
        automatic: false,
        added: 6_300_000,
        label: label?.trim() || null,
        locations: ["local"],
        legacy: false,
        databases: s.includeDatabases
          ? this.databases.list({ server: id }).map((d) => ({
              id: d.id,
              name: d.name,
              label: d.links.find((l) => l.server === id)?.label ?? d.name,
              engine: d.engine,
              skipped: null,
            }))
          : [],
      };
      s.backups.unshift(backup);
      this.record(id, "backup", "Manual backup made (460 MB, 6 MB new)");
      this.emit({ type: "backups_changed", id });
      for (const to of s.copyTo) this.copyBackup(s, backup.name, to);
      return backup;
    },
    backup_restore: ({ id, name, databases, confirm }) => {
      if (!confirm)
        throw new RpcError(ErrorCode.NeedsConfirm, `This replaces the files with ${name}.`);
      const backup = this.server(id).backups.find((b) => b.name === name);
      if (backup && !backup.locations.includes("local")) backup.locations.unshift("local");
      const held = (backup?.databases ?? []).filter((d) => !d.skipped).map((d) => d.id);
      const back = databases == null ? held : held.filter((d) => databases.includes(d));
      this.emit({ type: "backups_changed", id });
      if (back.length) this.emit({ type: "databases_changed" });
      return { restored: name, databases: back };
    },
    backup_files: ({ id, name, path }) => {
      const s = this.server(id);
      if (!s.backups.some((b) => b.name === name))
        throw new RpcError(ErrorCode.Failed, "That backup doesn't exist any more.");
      return this.backupFolder(s, (path ?? "").replace(/^\/+|\/+$/g, ""));
    },
    backup_restore_files: ({ id, paths, confirm }) => {
      this.needsConfirm(confirm, "What's at those paths now goes to the trash.");
      const s = this.server(id);
      if (s.state !== "stopped" && s.state !== "crashed")
        throw new RpcError(ErrorCode.Failed, "Stop the server to restore files.");
      const n = paths.length;
      this.record(id, "backup", `Restored ${n} ${n === 1 ? "item" : "items"} from a backup`);
      return {
        restored: n,
        message: `Restored ${n === 1 ? paths[0] : `${n} items`}. What was there is in the trash.`,
      };
    },
    backups_overview: ({ id }) => this.overview(this.server(id)),
    backup_settings_set: ({ id, keep, copy_to, copy_keep, include_databases }) => {
      const s = this.server(id);
      if (keep) s.backupKeep = retention(keep);
      if (include_databases != null) s.includeDatabases = include_databases;
      if (copy_to) {
        for (const to of copy_to) this.destination(to);
        const added = copy_to.filter((to) => !s.copyTo.includes(to));
        s.copyTo = copy_to;
        for (const to of added) {
          s.copyKeep[to] ??= { ...REMOTE_KEEP };
          const newest = s.backups.find((b) => !b.legacy);
          if (newest) this.copyBackup(s, newest.name, to);
        }
      }
      if (copy_keep)
        for (const [to, r] of Object.entries(copy_keep)) if (r) s.copyKeep[to] = retention(r);
      this.emit({ type: "backups_changed", id });
      return this.overview(s);
    },
    backup_copy: ({ id, name, to }) => {
      const s = this.server(id);
      const d = this.destination(to);
      const b = s.backups.find((x) => x.name === name);
      if (!b) throw new RpcError(ErrorCode.Failed, "That backup doesn't exist any more.");
      if (b.legacy)
        throw new RpcError(
          ErrorCode.Failed,
          "Backups from older versions of Raptr stay on this computer; make a new backup to copy.",
        );
      this.copyBackup(s, name, to);
      return { message: `Copying it to ${d.name}.` };
    },
    backup_label: ({ id, name, label }) => {
      const b = this.server(id).backups.find((x) => x.name === name);
      if (!b) throw new RpcError(ErrorCode.Failed, "That backup doesn't exist any more.");
      b.label = label.trim() || null;
      this.emit({ type: "backups_changed", id });
      return { message: label.trim() ? "Note saved." : "Note removed." };
    },
    backup_destinations_list: () => this.destinations.map((d) => this.destinationView(d)),
    backup_destination_test: (input) => {
      if (input.kind === "folder") {
        if (!input.folder?.startsWith("/"))
          return { ok: false, message: "Pick a folder on this computer.", found: [] };
        return { ok: true, message: "Raptr can write there.", found: [] };
      }
      const s3 = input.s3;
      if (!s3?.bucket) return { ok: false, message: "Enter the bucket's name.", found: [] };
      if (s3.bucket === "wrong" || s3.access_key_id === "wrong")
        return {
          ok: false,
          message:
            "The keys were refused. Check the key ID and secret, and that the key may use this bucket.",
          found: [],
        };
      return {
        ok: true,
        message: "Connected: Raptr can write, read and delete there.",
        found: ["smp"],
      };
    },
    backup_destination_save: (input) => {
      const test = this.handlers.backup_destination_test?.(input as never) as
        | Result<"backup_destination_test">
        | undefined;
      if (test && !test.ok) throw new RpcError(ErrorCode.Failed, test.message);
      const existing = input.id ? this.destination(input.id) : null;
      const d: FakeDestination = {
        id:
          existing?.id ??
          input.name
            .toLowerCase()
            .replace(/[^a-z0-9]+/g, "-")
            .replace(/^-|-$/g, "") ??
          "dest",
        name: input.name.trim(),
        kind: input.kind,
        folder: input.kind === "folder" ? (input.folder ?? null) : null,
        s3:
          input.kind === "s3" && input.s3
            ? {
                endpoint: input.s3.endpoint,
                region: input.s3.region || "us-east-1",
                bucket: input.s3.bucket,
                prefix: input.s3.prefix || "raptr",
                access_key_id: input.s3.access_key_id,
                path_style: input.s3.path_style ?? false,
              }
            : null,
        encrypted: existing ? existing.encrypted : Boolean(input.password),
        secret: input.s3?.secret_access_key ?? existing?.secret ?? "",
      };
      if (existing) Object.assign(existing, d);
      else {
        while (this.destinations.some((x) => x.id === d.id)) d.id += "-2";
        this.destinations.push(d);
      }
      return this.destinationView(existing ?? d);
    },
    backup_destination_delete: ({ id, delete_backups, confirm }) => {
      this.needsConfirm(confirm, "This removes the destination.");
      const d = this.destination(id);
      this.destinations = this.destinations.filter((x) => x.id !== id);
      for (const s of this.servers.values()) {
        s.copyTo = s.copyTo.filter((x) => x !== id);
        s.copies.delete(id);
        for (const b of s.backups) b.locations = b.locations.filter((l) => l !== id);
        s.backups = s.backups.filter((b) => b.locations.length);
        this.emit({ type: "backups_changed", id: s.id });
      }
      return {
        message: delete_backups
          ? `Removed ${d.name} and deleted the backups there.`
          : `Removed ${d.name}; the backups there stay.`,
      };
    },
    update_check: ({ id }) => {
      const steam = this.server(id).egg.startsWith("steam/");
      return {
        id,
        build: steam ? "build 20221240" : "build 130",
        new_build: steam ? "build 27032955" : "build 132",
        new_version: steam ? null : "1.21.5",
        steam,
        next: "",
      };
    },
    update_server: ({ id }) => ({ id, updating: true, from: "build 130", to: "build 132" }),
    settings_get: () => ({ data_dir: "/fake/Raptr", settings: { ...this.appSettings } }),
    players_list: ({ id }) => {
      const s = this.server(id);
      const p = s.people;
      return {
        edition: "java",
        running: s.state === "running",
        online: s.online,
        online_count: s.online.length,
        max: 20,
        whitelist_on: p.whitelistOn,
        whitelist: p.whitelist.map((name) => ({ name })),
        ops: p.ops.map((name) => ({ name, level: 4 })),
        banned: p.banned.map(([name, reason]) => ({ name, reason })),
      };
    },
    player_action: ({ id, action, player, reason }) => {
      const p = this.server(id).people;
      const name = player ?? "";
      const drop = (list: string[]) => list.filter((n) => n.toLowerCase() !== name.toLowerCase());
      if (action === "whitelist_on" || action === "whitelist_off")
        p.whitelistOn = action === "whitelist_on";
      else if (action === "whitelist_add") p.whitelist = [...drop(p.whitelist), name];
      else if (action === "whitelist_remove") p.whitelist = drop(p.whitelist);
      else if (action === "op") p.ops = [...drop(p.ops), name];
      else if (action === "deop") p.ops = drop(p.ops);
      else if (action === "ban")
        p.banned = [...p.banned.filter(([n]) => n !== name), [name, reason ?? "Banned"]];
      else if (action === "unban") p.banned = p.banned.filter(([n]) => n !== name);
      const words: Record<string, string> = {
        whitelist_on: "Whitelist turned on",
        whitelist_off: "Whitelist turned off",
        whitelist_add: `Added ${name} to the whitelist`,
        whitelist_remove: `Removed ${name} from the whitelist`,
        op: `Made ${name} a server operator`,
        deop: `Made ${name} no longer a server operator`,
        ban: `Banned ${name}: ${reason ?? "Banned"}`,
        unban: `Unbanned ${name}`,
        kick: `Kicked ${name}`,
      };
      return { outcome: "done", message: words[action] ?? action };
    },
    worlds_list: ({ id }) => ({
      edition: "java",
      active: "world",
      seed: "",
      running: this.server(id).state === "running",
      worlds: [
        {
          name: "world",
          folders: ["world", "world_nether", "world_the_end"],
          active: true,
          size: 312_000_000,
          last_played: "2026-12-07T09:00:00Z",
        },
        {
          name: "creative_build",
          folders: ["creative_build"],
          active: false,
          size: 48_000_000,
          last_played: "2026-11-21T18:30:00Z",
        },
      ],
    }),
    world_switch: ({ world }) => ({
      active: world,
      note: "The server plays this world from its next start.",
    }),
    world_reset: ({ world, confirm }) => {
      if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, "This deletes the world.");
      return { reset: world ?? "world", note: "A backup was made first." };
    },
    subscribe: () => ({ subscribed: true, method: "event" }),
    unsubscribe: () => ({ subscribed: false, method: "event" }),
    world_seed: ({ seed }) => ({ seed, note: "The seed only affects worlds made from now on." }),

    // Server settings
    server_settings: ({ id }) => this.serverSettings(this.server(id)),
    server_settings_set: ({ id, name, values, ...rest }) => {
      const s = this.server(id);
      if (name) s.name = name.trim();
      if (values) {
        if (s.state === "running" || s.state === "starting")
          throw new RpcError(ErrorCode.Failed, "stop the server before changing its settings");
        for (const v of s.settings.values)
          if (values[v.key] !== undefined) v.value = values[v.key] ?? "";
        const port = Number(values.SERVER_PORT);
        if (values.SERVER_PORT !== undefined && port > 0) s.port = port;
      }
      if (rest.domain !== undefined) {
        s.domain = rest.domain?.trim() || null;
        delete rest.domain;
      }
      // Like the engine: the frequency is the "Automatic backup" schedule, and the old
      // single number is the "newest N" rule.
      if (rest.backup_every_hours != null)
        s.schedules = setBackupEvery(
          s.schedules,
          rest.backup_every_hours,
          `s${Date.now().toString(36)}`,
        );
      if (rest.backups_keep != null) s.backupKeep = { ...s.backupKeep, last: rest.backups_keep };
      delete rest.backup_every_hours;
      delete rest.backups_keep;
      const set = s.settings as Record<string, unknown>;
      for (const [key, value] of Object.entries(rest)) {
        if (value === undefined || value === null) continue;
        if (key === "group") set.group = String(value).trim() || null;
        else if (key === "stop_when_empty_minutes" && value === 0) set[key] = null;
        else set[key] = value;
      }
      this.record(id, "settings", "Changed settings");
      this.emit({ type: "servers_changed" });
      return this.serverSettings(s);
    },
    change_version: ({ id, version }) => {
      const s = this.server(id);
      s.version = version;
      this.record(id, "install", `Moved to ${version}`);
      this.emit({ type: "servers_changed" });
      return { message: `It's moving to ${version} now: backed up first, then reinstalled.` };
    },
    reinstall: ({ id }) => {
      this.record(id, "install", "Reinstalled");
      return { message: "It's reinstalling now; worlds and settings stay." };
    },
    disk_usage: () => ({ used: 1_240_000_000, free: 182_000_000_000 }),

    // Files
    file_create: ({ id, dir, name, folder }) => {
      const path = [dir, name].filter(Boolean).join("/");
      this.server(id).files.set(folder ? `${path}/.keep` : path, "");
      return { path };
    },
    file_rename: ({ id, path, name }) => {
      const s = this.server(id);
      const to = [...path.split("/").slice(0, -1), name].join("/");
      for (const [file, text] of [...s.files]) {
        if (file === path || file.startsWith(`${path}/`)) {
          s.files.delete(file);
          s.files.set(to + file.slice(path.length), text);
        }
      }
      return { path: to };
    },
    files_move: ({ id, paths, to }) => {
      const s = this.server(id);
      for (const path of paths) {
        const name = path.split("/").at(-1) ?? path;
        for (const [file, text] of [...s.files]) {
          if (file === path || file.startsWith(`${path}/`)) {
            s.files.delete(file);
            s.files.set([to, name].filter(Boolean).join("/") + file.slice(path.length), text);
          }
        }
      }
      return { count: paths.length };
    },
    file_duplicate: ({ id, path }) => {
      const s = this.server(id);
      const dot = path.lastIndexOf(".");
      const copy =
        dot > path.lastIndexOf("/")
          ? `${path.slice(0, dot)} copy${path.slice(dot)}`
          : `${path} copy`;
      s.files.set(copy, s.files.get(path) ?? "");
      return { path: copy };
    },
    files_compress: ({ id, dir, names, format, name }) => {
      const ext = format === "tar_gz" ? ".tar.gz" : ".zip";
      const path = [dir, `${name ?? names[0] ?? "archive"}${ext}`].filter(Boolean).join("/");
      this.server(id).files.set(path, "PK");
      return { path };
    },
    file_extract: () => ({ count: 3 }),
    files_import: ({ id, dir, sources }) => {
      const s = this.server(id);
      const paths = sources.map((src) =>
        [dir, src.split(/[\\/]/).at(-1)].filter(Boolean).join("/"),
      );
      for (const p of paths) s.files.set(p, "");
      return { paths };
    },
    files_export: ({ id, paths, to }) => {
      const s = this.server(id);
      if (!/^([a-zA-Z]:[\\/]|\/)/.test(to))
        throw new RpcError(ErrorCode.InvalidParams, `${to} isn't an absolute path`);
      if (paths.length === 0)
        throw new RpcError(ErrorCode.InvalidParams, "pick something to export");
      const sep = to.includes("\\") ? "\\" : "/";
      return {
        paths: paths.map((path) => {
          if (![...s.files.keys()].some((f) => f === path || f.startsWith(`${path}/`)))
            throw new RpcError(ErrorCode.Failed, `${path} doesn't exist`);
          return `${to.replace(/[\\/]$/, "")}${sep}${path.split("/").at(-1)}`;
        }),
      };
    },
    server_export: ({ id, path }) => {
      const s = this.server(id);
      const running = s.state === "running" || s.state === "starting" || s.state === "stopping";
      if (running && (!s.egg.startsWith("minecraft/") || s.state !== "running"))
        throw new RpcError(
          ErrorCode.Failed,
          "Stop the server before exporting it: its files change while it runs.",
        );
      if (s.busy) throw new RpcError(ErrorCode.Failed, `Wait until it's done: ${s.busy}`);
      const label = `${s.name.replace(/[^\p{L}\p{N} ._()-]/gu, "-").trim() || "server"}.zip`;
      const content = [...s.files.entries()].map(([file, text]) => `${file}\n${text}`).join("\n");
      const total = [...s.files.keys()].reduce(
        (sum, f) => sum + (s.sizes.get(f) ?? s.files.get(f)?.length ?? 0),
        0,
      );
      const job = this.transfer(s, { kind: "export", label, dir: "", total, current: null });
      s.busy = "Exporting…";
      this.emit({ type: "busy", id, busy: s.busy });
      if (running)
        this.say(id, "[raptr] Exporting: saving is paused while the files are copied.", "raptr");
      const steps = 8;
      for (let i = 1; i <= steps; i++) {
        this.later(i * 250, () => {
          if (job.state !== "running") return;
          job.done = Math.round((total * i) / steps);
          job.current = [...s.files.keys()][i % s.files.size] ?? null;
          if (i < steps) return;
          const reference = path ?? `staged-${job.job}/${label}`;
          this.exports.set(reference, `PK${content}`);
          job.path = reference;
          job.current = null;
          this.finishTransfer(job, "done");
          s.busy = null;
          this.emit({ type: "busy", id, busy: null });
          this.say(id, "[raptr] Exported the server.", "raptr");
          this.record(id, "files", "Exported the server");
        });
      }
      return { job: job.job };
    },
    export_download: ({ id, export: reference, offset, length }) => {
      this.server(id);
      const text = this.exports.get(reference);
      if (text === undefined)
        throw new RpcError(
          ErrorCode.Failed,
          "That export isn't there any more (exports are kept for a day). Export it again.",
        );
      const start = offset ?? 0;
      const piece = text.slice(start, start + Math.min(length ?? 1024 * 1024, 1024 * 1024));
      return { data: btoa(piece), size: text.length, eof: start + piece.length >= text.length };
    },
    files_pull: ({ id, dir, url, name }) => {
      const s = this.server(id);
      if (!/^https?:\/\/[^/\s]+/.test(url.trim()))
        throw new RpcError(ErrorCode.Failed, "Addresses must start with http:// or https://");
      const file =
        name?.trim() || decodeURIComponent(url.trim().split(/[?#]/)[0]?.split("/").at(-1) ?? "");
      if (!file)
        throw new RpcError(
          ErrorCode.Failed,
          "That address doesn't end in a file name. Give it a name.",
        );
      const total = 24_117_248;
      const job = this.transfer(s, {
        kind: "link",
        label: url.trim(),
        dir: dir ?? "",
        total,
        current: file,
      });
      const steps = 10;
      for (let i = 1; i <= steps; i++) {
        this.later(i * 300, () => {
          if (job.state !== "running") return;
          job.done = Math.round((total * i) / steps);
          if (i < steps) return;
          const path = this.freePath(s, [dir, file].filter(Boolean).join("/"));
          s.files.set(path, "\0");
          s.sizes.set(path, total);
          s.modified.set(path, new Date().toISOString());
          job.path = path;
          job.current = null;
          this.finishTransfer(job, "done");
          const host = url
            .trim()
            .replace(/^https?:\/\//, "")
            .split(/[/:]/)[0];
          this.record(id, "files", `Downloaded ${path} from ${host}`);
        });
      }
      return { job: job.job };
    },
    transfers_list: ({ id }) => {
      const s = this.server(id);
      const now = Date.now();
      s.transfers = s.transfers.filter((t) => !t.finished || now - t.finished < KEEP_TRANSFERS_MS);
      return s.transfers.map(({ finished: _, ...t }) => ({ ...t })).sort((a, b) => b.job - a.job);
    },
    transfer_cancel: ({ id, job }) => {
      const t = this.server(id).transfers.find((t) => t.job === job);
      if (t?.state !== "running") return { cancelled: false };
      t.current = null;
      this.finishTransfer(t, "cancelled");
      return { cancelled: true };
    },
    sftp_host_key: ({ host }) => {
      if (!host.trim()) throw new RpcError(ErrorCode.Failed, "Enter the server's address.");
      return { ...SFTP_KEY };
    },
    files_sftp_import: ({
      id,
      dir,
      host,
      port,
      user,
      password,
      private_key,
      remote_path,
      fingerprint,
    }) => {
      const s = this.server(id);
      if (!user.trim()) throw new RpcError(ErrorCode.Failed, "Enter a user name.");
      if (!password && !private_key?.trim())
        throw new RpcError(ErrorCode.Failed, "Enter a password or a private key.");
      if (!remote_path.trim()) throw new RpcError(ErrorCode.Failed, "Enter the path to copy from.");
      const job = this.transfer(s, {
        kind: "sftp",
        label: `${user}@${host}${port && port !== 22 ? `:${port}` : ""}:${remote_path}`,
        dir: dir ?? "",
        total: 0,
        current: null,
      });
      job.files = 0;
      job.skipped = 0;
      const root = remote_path.replace(/\/+$/, "").split("/").at(-1) || "import";
      const base = [dir, root].filter(Boolean).join("/");
      const incoming: [string, string, number][] = [
        ["server.properties", "server-port=25565\nmotd=Imported over SFTP\n", 512],
        ["world/level.dat", "\0", 1_536],
        ["world/region/r.0.0.mca", "\0", 8_388_608],
        ["plugins/ViaVersion.jar", "\0", 4_194_304],
        ["ops.json", "[]\n", 3],
      ];
      job.total = incoming.reduce((sum, [, , size]) => sum + size, 0);
      this.later(400, () => {
        if (job.state !== "running") return;
        if (fingerprint.trim() !== SFTP_KEY.fingerprint) {
          this.finishTransfer(
            job,
            "failed",
            `${host}'s key is ${SFTP_KEY.fingerprint}, not the one you accepted. Something may be in the way: check with whoever runs it.`,
          );
        }
      });
      incoming.forEach(([rel, text, size], i) => {
        this.later(600 + i * 550, () => {
          if (job.state !== "running") return;
          const path = `${base}/${rel}`;
          job.current = rel;
          if (s.files.has(path)) {
            job.skipped = (job.skipped ?? 0) + 1;
          } else {
            s.files.set(path, text);
            if (text === "\0") s.sizes.set(path, size);
            s.modified.set(path, new Date().toISOString());
            job.files = (job.files ?? 0) + 1;
          }
          job.done += size;
          if (i === incoming.length - 1) {
            job.current = null;
            this.finishTransfer(job, "done");
            this.record(id, "files", `Imported ${job.files} files from ${host} over SFTP`);
          }
        });
      });
      return { job: job.job };
    },
    trash_list: ({ id }) => this.server(id).trash,
    trash_restore: ({ id, entry }) => {
      const s = this.server(id);
      const item = s.trash.find((t) => t.entry === entry);
      if (!item) throw new RpcError(ErrorCode.Failed, "It isn't in the trash any more.");
      s.trash = s.trash.filter((t) => t !== item);
      s.files.set(item.path, "");
      return { path: item.path };
    },
    trash_purge: ({ id, entry, confirm }) => {
      this.needsConfirm(confirm, "This deletes it for good.");
      const s = this.server(id);
      s.trash = s.trash.filter((t) => t.entry !== entry);
      return { message: "Deleted for good." };
    },
    trash_empty: ({ id, confirm }) => {
      this.needsConfirm(confirm, "This deletes everything in the trash for good.");
      this.server(id).trash = [];
      return { message: "The trash is empty." };
    },
    open_path: ({ with: w }) => ({
      opened: w === "editor" ? "Visual Studio Code" : w === "terminal" ? "Terminal" : "Finder",
    }),

    // Backups and add-ons
    backup_delete: ({ id, name, from, confirm }) => {
      this.needsConfirm(confirm, `This deletes the backup ${name}.`);
      const s = this.server(id);
      const b = s.backups.find((x) => x.name === name);
      if (!b) throw new RpcError(ErrorCode.Failed, "That backup doesn't exist any more.");
      b.locations = from ? b.locations.filter((l) => !from.includes(l)) : [];
      if (!b.locations.length) s.backups = s.backups.filter((x) => x !== b);
      this.emit({ type: "backups_changed", id });
      return { message: "Deleted the backup." };
    },
    addon_update: ({ id, file }) => {
      const name = this.server(id).addons.update(file);
      return { message: `Updated ${name}. It loads at the next start.` };
    },
    addon_set_enabled: ({ id, file, enabled }) => {
      this.server(id).addons.setEnabled(file, enabled);
      return {
        message: enabled
          ? "Turned on; it loads at the next start."
          : "Turned off from the next start.",
      };
    },
    addon_remove: ({ id, file, confirm }) => {
      this.needsConfirm(confirm, `This removes ${file}.`);
      this.server(id).addons.remove(file);
      return { message: `Moved ${file} to the trash.` };
    },

    // Schedules
    // Times move on: work out the next runs afresh.
    schedules_list: ({ id }) => this.liveSchedules(this.server(id)),
    schedule_templates: ({ id }) => {
      const s = this.server(id);
      const minecraft = s.egg.startsWith("minecraft");
      return scheduleTemplates(minecraft, minecraft);
    },
    schedule_preview: ({ when }) => {
      const problem = scheduleProblem(when);
      return {
        describe: describeWhen(when),
        upcoming: problem ? [] : upcomingRuns(when, new Date(), 400 * 86_400_000, 5),
        problem,
      };
    },
    schedule_save: ({ id, schedule }) => {
      // Like the engine: a schedule takes only its own fields.
      const allowed = ["id", "name", "enabled", "only_when_running", "players", "when", "steps"];
      const extra = Object.keys(schedule).find((k) => !allowed.includes(k));
      if (extra) throw new RpcError(ErrorCode.InvalidParams, `"schedule.${extra}": unknown field`);
      const wrong =
        (!schedule.name.trim() && "Give the schedule a name.") ||
        scheduleProblem(schedule.when) ||
        (schedule.steps.length === 0 && "Add at least one step.");
      if (wrong) throw new RpcError(ErrorCode.InvalidParams, wrong);
      const s = this.server(id);
      const sid = schedule.id ?? `s${Date.now().toString(36)}`;
      const before = s.schedules.find((x) => x.id === sid);
      const view = scheduleView({ ...schedule, id: sid }, before ?? {});
      s.schedules = before
        ? s.schedules.map((x) => (x.id === sid ? view : x))
        : [...s.schedules, view];
      this.record(id, "schedule", `Saved the schedule ${schedule.name}`);
      return view;
    },
    schedule_set_enabled: ({ id, schedule, enabled }) => {
      const found = this.server(id).schedules.find((x) => x.id === schedule);
      if (found) found.enabled = enabled;
      return { message: enabled ? "It's on." : "It's off." };
    },
    schedule_delete: ({ id, schedule, confirm }) => {
      this.needsConfirm(confirm, "This deletes the schedule.");
      const s = this.server(id);
      s.schedules = s.schedules.filter((x) => x.id !== schedule);
      return { message: "Deleted the schedule." };
    },
    schedule_run: ({ id, schedule }) => {
      const found = this.server(id).schedules.find((x) => x.id === schedule);
      this.say(id, `[raptr] running the schedule ${found?.name ?? schedule}`, "raptr");
      if (found) {
        found.last_run = new Date().toISOString();
        found.last_ok = true;
        found.last_message = "Done";
      }
      return { message: "It's running now; the console shows its steps." };
    },

    // Activity, fixes and Ask AI
    activity_list: ({ id, ...q }) => filterActivity(this.server(id).activity, q),
    activity_export: ({ id, since, format }) => {
      const list = id ? [this.server(id)] : [...this.servers.values()];
      const rows = list
        .flatMap((s) => s.activity.map((e) => ({ ...e, server: s.id })))
        .filter((e) => !since || e.time >= since)
        .sort((a, b) => (a.time < b.time ? 1 : -1));
      const stamp = new Date().toISOString().slice(0, 10);
      const name = `${id ?? "raptr"}-activity-${stamp}.${format}`;
      if (format === "json")
        return {
          format,
          filename: name,
          content: JSON.stringify(rows, null, 2),
          count: rows.length,
          truncated: false,
        };
      const cols = [
        "time",
        "server",
        "kind",
        "event",
        "text",
        "actor",
        "by",
        "detail",
        "subject",
      ] as const;
      const cell = (v: unknown) => {
        const t = v == null ? "" : String(v);
        return /[",\n\r]/.test(t) ? `"${t.replaceAll('"', '""')}"` : t;
      };
      const content = [
        cols.join(","),
        ...rows.map((r) => cols.map((c) => cell((r as Record<string, unknown>)[c])).join(",")),
      ].join("\n");
      return {
        format,
        filename: name,
        content: `${content}\n`,
        count: rows.length,
        truncated: false,
      };
    },
    activity_summary: ({ id, days }) => {
      const s = this.server(id);
      return summarize(s.activity, s.state === "running", Math.min(days ?? 7, 90), (date) =>
        s.activity.some((e) => e.event === "join" && e.time.startsWith(date))
          ? 1 + (date.charCodeAt(9) % 4)
          : null,
      );
    },
    share_log_preview: ({ id, lines }) => {
      const s = this.server(id);
      const all = s.lines.map((l) => l.text);
      if (all.length === 0)
        throw new RpcError(
          ErrorCode.Failed,
          "There's nothing in the log yet. Start the server first.",
        );
      const want = Math.min(Math.max(lines ?? 1000, 1), 5000);
      const shown = all.slice(-want);
      const preview = `preview-${++this.sharedLogs}`;
      const text = redactLog(shown.join("\n"));
      this.logPreviews.set(preview, { id, text });
      return {
        preview,
        text,
        lines: shown.length,
        source: s.egg.startsWith("minecraft/") ? "logs/latest.log" : "console",
        cut: all.length > shown.length,
      };
    },
    share_log: async ({ id, preview }) => {
      const kept = this.logPreviews.get(preview);
      if (!kept || kept.id !== id)
        throw new RpcError(
          ErrorCode.Failed,
          "That preview has expired. Look at the log again, then share it.",
        );
      await this.wait(400);
      this.logPreviews.delete(preview);
      const url = `https://mclo.gs/fAk3${preview.replace(/\D/g, "")}`;
      this.record(id, "files", `Shared the log on mclo.gs: ${url}`);
      return { url };
    },
    apply_fix: ({ id }) => {
      const s = this.server(id);
      if (!s.diagnosis?.fix) throw new RpcError(ErrorCode.Failed, "there's no fix to apply");
      s.diagnosis = null;
      this.emit({ type: "diagnosis", id, diagnosis: null });
      return { message: "Done. Start the server to try again." };
    },
    ask_ai: () => ({ opened: "Claude Code" }),

    // Network
    network_info: ({ id }) => {
      const s = this.server(id);
      const minecraft = s.egg.startsWith("minecraft");
      return {
        lan_address: `192.168.1.24:${s.port}`,
        lan_ip: "192.168.1.24",
        ports: s.settings.values
          .filter((v) => v.kind === "port")
          .map((v) => ({
            key: v.key,
            label: v.key === "SERVER_PORT" ? "Game" : v.label.replace(/ port$/i, ""),
            port: Number(v.value),
            protocol: s.egg.startsWith("steam") ? "udp" : "tcp",
          })),
        upnp: Boolean(s.settings.upnp),
        playit: this.playitShare(s),
        domain: s.domain,
        minecraft,
        bedrock_port: minecraft && s.files.has("plugins/Geyser-Spigot.jar") ? 19132 : null,
      };
    },
    connection_test: ({ id }) => {
      const s = this.server(id);
      return s.forwarded
        ? {
            reachable: true,
            address: `203.0.113.9:${s.port}`,
            detail: "It answered from the internet.",
          }
        : {
            reachable: false,
            address: `203.0.113.9:${s.port}`,
            detail:
              "Nothing answered from the internet. Forward the port on your router, or use playit.gg.",
          };
    },
    router_info: () => ({ public_ip: "203.0.113.9", behind_cgnat: false, gateway: "192.168.1.1" }),
    network_check: ({ id }) => this.networkCheck(this.server(id)),
    port_check: ({ id, port, key }) => {
      const taken = (p: number): string | null => {
        for (const other of this.servers.values())
          for (const v of other.settings.values)
            if (v.kind === "port" && Number(v.value) === p && !(other.id === id && v.key === key))
              return `${other.name} (${v.label.toLowerCase()})`;
        return [3000, 5432, 8080].includes(p) ? "another app" : null;
      };
      const used_by = taken(port);
      let suggestion: number | null = null;
      if (used_by)
        for (let p = port + 1; p < 65536; p++)
          if (!taken(p)) {
            suggestion = p;
            break;
          }
      return { port, free: !used_by, used_by, suggestion };
    },
    upnp_mappings: () => [
      ...[...this.servers.values()]
        .filter((s) => s.forwarded)
        .map((s) => ({
          external_port: s.port,
          protocol: s.egg.startsWith("steam") ? "udp" : "tcp",
          internal_client: "192.168.1.24",
          internal_port: s.port,
          description: `Raptr ${s.name}`,
          lease_secs: 3120,
          this_computer: true,
          server: s.id,
        })),
      {
        external_port: 3074,
        protocol: "udp",
        internal_client: "192.168.1.31",
        internal_port: 3074,
        description: "Xbox",
        lease_secs: 0,
        this_computer: false,
        server: null,
      },
    ],
    upnp_forward: ({ id }) => {
      const s = this.server(id);
      if (s.state !== "running")
        throw new RpcError(
          ErrorCode.Failed,
          "Start the server first; ports are forwarded while it runs.",
        );
      s.forwarded = true;
      this.recordFull(id, {
        kind: "network",
        text: `Forwarded port ${s.port} on the router`,
        actor: "you",
        event: "forward",
        tab: "network",
      });
      return { message: `Port ${s.port} is forwarded to this computer.` };
    },
    upnp_unforward: ({ id }) => {
      const s = this.server(id);
      s.forwarded = false;
      this.recordFull(id, {
        kind: "network",
        text: "Removed the port forward",
        actor: "you",
        event: "unforward",
        tab: "network",
      });
      return { message: "The router no longer forwards its ports." };
    },
    domain_check: ({ id, domain }) => {
      const s = this.server(id);
      if (!/^[a-z0-9-]+(\.[a-z0-9-]+)+\.?$/i.test(domain.trim()))
        throw new RpcError(
          ErrorCode.Failed,
          "That doesn't look like a domain (like play.example.com).",
        );
      return fakeDomain(domain, s.port, "203.0.113.9", this.playitShare(s).address);
    },
    server_list_ping: ({ id }) => {
      const s = this.server(id);
      if (s.state !== "running") throw new RpcError(ErrorCode.Failed, "Start the server first.");
      return {
        motd: `§a${s.settings.motd ?? s.name}§r\n§7Survival · ${s.version}`,
        online: s.online.length,
        max: 20,
        version: `Paper ${s.version}`,
        favicon: null,
        latency_ms: 2,
      };
    },
    playit_share: ({ id }) => {
      if (this.playit.state !== "linked")
        throw new RpcError(ErrorCode.Failed, "Link a playit.gg account first.");
      this.server(id).shared = true;
      return { message: "Shared: it gets its playit.gg address when it runs." };
    },
    playit_unshare: ({ id }) => {
      this.server(id).shared = false;
      return { message: "It's no longer shared through playit.gg." };
    },
    playit_account: () => this.playit,
    playit_link: () => {
      this.playit = { state: "linking", url: "https://playit.gg/claim/abc123", error: null };
      this.later(4000, () => {
        this.playit = { state: "linked", url: null, error: null };
      });
      return this.playit;
    },
    playit_cancel_link: () => {
      this.playit = { state: "not_linked", url: null, error: null };
      return this.playit;
    },
    playit_unlink: () => {
      this.playit = { state: "not_linked", url: null, error: null };
      return this.playit;
    },

    // App
    settings_set: (changes) => {
      for (const [key, value] of Object.entries(changes)) {
        if (value === undefined) continue;
        this.appSettings[key] = value === "" ? null : value;
      }
      if (Array.isArray(changes.mcp_tools)) {
        const groups = ["games", "databases", "blueprints", "network", "advanced"];
        const all = changes.mcp_tools.includes("all");
        this.appSettings.mcp_tools = groups.filter((g) => all || changes.mcp_tools?.includes(g));
      }
      return { data_dir: "/fake/Raptr", settings: { ...this.appSettings } };
    },
    tools_list: () => ({
      editors: [
        { id: "vscode", name: "Visual Studio Code", installed: true },
        { id: "zed", name: "Zed", installed: true },
        { id: "cursor", name: "Cursor", installed: false },
        { id: "sublime", name: "Sublime Text", installed: false },
      ],
      terminals: [
        { id: "terminal", name: "Terminal", installed: true },
        { id: "ghostty", name: "Ghostty", installed: true },
        { id: "iterm", name: "iTerm2", installed: false },
      ],
      assistants: [
        { id: "claude", name: "Claude Code", installed: true },
        { id: "codex", name: "Codex", installed: true },
        { id: "gemini", name: "Gemini CLI", installed: false },
      ],
      file_manager: "Finder",
    }),
    ai_tools_list: () => {
      const args = this.mcpArgs();
      const json = JSON.stringify({ mcpServers: { raptr: { command: "raptr", args } } });
      const state = (id: string) => {
        const had = this.aiSetUp[id];
        return {
          registered: had != null,
          outdated: had != null && had.join(" ") !== args.join(" "),
        };
      };
      return [
        {
          id: "claude-code",
          name: "Claude Code",
          installed: true,
          ...state("claude-code"),
          config: null,
          snippet: `claude mcp add raptr -- raptr ${args.join(" ")}`,
          can_set_up: true,
          note: null,
        },
        {
          id: "codex",
          name: "Codex",
          installed: true,
          ...state("codex"),
          config: "~/.codex/config.toml",
          snippet: `[mcp_servers.raptr]\ncommand = "raptr"\nargs = ${JSON.stringify(args)}`,
          can_set_up: true,
          note: null,
        },
        {
          id: "gemini",
          name: "Gemini CLI",
          installed: false,
          ...state("gemini"),
          config: "~/.gemini/settings.json",
          snippet: json,
          can_set_up: false,
          note: null,
        },
        {
          id: "cursor",
          name: "Cursor",
          installed: false,
          ...state("cursor"),
          config: "~/.cursor/mcp.json",
          snippet: json,
          can_set_up: false,
          note: null,
        },
      ];
    },
    ai_tool_setup: ({ tool }) => {
      this.aiSetUp[tool] = this.mcpArgs();
      return { message: `Done. Start a new ${tool} session and ask it about your servers.` };
    },
    container_engines: () => ({
      engines: [
        { id: "orbstack", name: "OrbStack", version: "28.5.1", in_use: true },
        { id: "podman", name: "Podman", version: "5.6.0", in_use: false },
      ],
      problem: null,
    }),
    crash_report: () => null,
    storage_get: () => this.storageView(),
    storage_move: ({ to }) => {
      const dataDir = "/fake/Raptr";
      const target = to.trim() || dataDir;
      const now = this.storageView();
      if (now.moving && now.moving.phase !== "done" && now.moving.phase !== "failed")
        throw new RpcError(ErrorCode.Failed, "Your servers are already moving.");
      if (target === now.servers_dir)
        throw new RpcError(ErrorCode.Failed, "Your servers are already there.");
      if (target !== dataDir && !target.startsWith("/"))
        throw new RpcError(ErrorCode.Failed, "Pick a folder by its full path.");
      if (target !== dataDir && target.startsWith(`${dataDir}/`))
        throw new RpcError(
          ErrorCode.Failed,
          "That folder is inside Raptr's data folder. Pick one outside it.",
        );
      const synced = /(Mobile Documents|iCloud|OneDrive|Dropbox|Google Drive|My Drive)/i.exec(
        target,
      );
      if (synced)
        throw new RpcError(
          ErrorCode.Failed,
          `That folder is synced by ${synced[1]}. Syncing would upload every world and backup and can damage running servers; pick a folder outside it.`,
        );
      if (target.endsWith("/full"))
        throw new RpcError(
          ErrorCode.Failed,
          "That folder isn't empty. Pick an empty folder, or make a new one.",
        );
      this.storage.move = {
        to: target,
        started: Date.now(),
        error: target.endsWith("/broken")
          ? "the copy of servers/smp/world/region/r.0.0.mca doesn't match the original (the new disk may be failing); nothing was moved"
          : null,
        switched: false,
      };
      return this.storageView();
    },
    storage_open: () => ({ opened: "Finder" }),
    uninstall_plan: () => {
      const running = [...this.servers.values()].filter(
        (s) => s.state === "running" || s.state === "starting",
      ).length;
      const view = this.storageView();
      const remove: Result<"uninstall_plan">["remove"] = [];
      if (running)
        remove.push({
          kind: "servers",
          what:
            running === 1
              ? "Stop the running server (it saves first)"
              : `Stop the ${running} running servers (they save first)`,
          path: null,
          bytes: null,
        });
      if (this.link.state === "linked")
        remove.push({
          kind: "cloud",
          what: `This machine's link to Raptr Cloud (${this.link.cloud_url ?? "https://cloud.raptr.dev"})`,
          path: null,
          bytes: null,
        });
      remove.push(
        {
          kind: "login_item",
          what: "Opening at login",
          path: "/Users/me/Library/LaunchAgents/Raptr.plist",
          bytes: null,
        },
        ...Object.keys(this.aiSetUp).map((tool) => ({
          kind: "ai_tool" as const,
          what: `Raptr in ${tool === "claude-code" ? "Claude Code" : tool}`,
          path: tool === "claude-code" ? "/Users/me/.claude.json" : null,
          bytes: null,
        })),
        {
          kind: "app_data",
          what: "The app's window data and caches",
          path: "/Users/me/Library/WebKit/dev.raptr.desktop",
          bytes: null,
        },
      );
      const data: Result<"uninstall_plan">["data"] = [
        {
          kind: "data_folder",
          what: view.custom
            ? "The data folder: settings, keys and logs"
            : "The data folder: servers, backups, settings, keys and logs",
          path: view.data_dir,
          bytes: view.custom ? 52_428_800 : 5_421_137_920,
        },
      ];
      if (view.custom)
        data.push({
          kind: "servers_folder",
          what: "Servers, their backups and the trash",
          path: view.servers_dir,
          bytes: 5_368_709_120,
        });
      data.push({
        kind: "containers",
        what: "Raptr's containers: 1 container, 1 volume (database data), 1 network",
        path: null,
        bytes: null,
      });
      return {
        remove,
        data,
        data_bytes: 5_421_137_920,
        app: "Drag Raptr from Applications to the Trash.",
      };
    },
    uninstall: ({ delete_data, confirm }) => {
      this.needsConfirm(confirm, "This removes Raptr from this computer.");
      for (const s of this.servers.values()) {
        if (s.state === "running" || s.state === "starting") s.state = "stopped";
      }
      const steps: Result<"uninstall">["steps"] = [];
      if (this.link.state === "linked") {
        this.link = { ...this.link, state: "not_linked", machine_id: null, connection: null };
        steps.push({ what: "Unlinked from Raptr Cloud", ok: true, error: null });
      }
      steps.push({ what: "Stopped opening at login", ok: true, error: null });
      for (const tool of Object.keys(this.aiSetUp)) {
        steps.push({
          what: `Removed Raptr from ${tool === "claude-code" ? "Claude Code" : tool}`,
          ok: true,
          error: null,
        });
      }
      this.aiSetUp = {};
      const view = this.storageView();
      if (delete_data)
        steps.push({
          what: "Deleted Raptr's containers: 1 container, 1 volume (database data), 1 network",
          ok: true,
          error: null,
        });
      return {
        steps,
        kept: delete_data ? [] : [view.data_dir, ...(view.custom ? [view.servers_dir] : [])],
        notes: [],
        app: "Drag Raptr from Applications to the Trash.",
      };
    },
    crash_dismiss: () => ({ message: "Dismissed." }),
    github_status: () => this.github,
    github_connect: ({ access_token: token }) => {
      if (!/^(github_pat_|ghp_)/.test(token))
        throw new RpcError(ErrorCode.Failed, "GitHub doesn't accept that token.");
      this.github = {
        ...this.github,
        connected: true,
        login: "ada",
        expires: new Date(Date.now() + 90 * 24 * 60 * 60_000).toISOString(),
        can_write: token.startsWith("ghp_"),
      };
      return this.github;
    },
    github_disconnect: () => {
      this.github = {
        ...this.github,
        connected: false,
        login: null,
        expires: null,
        can_write: false,
      };
      return this.github;
    },
    blueprint_servers: ({ repo }) => {
      if (repo.includes("missing"))
        throw new RpcError(ErrorCode.Failed, "Git: repository not found");
      // A repo called …private needs GitHub connected.
      if (repo.endsWith("private") && !this.github.connected)
        throw new RpcError(
          ErrorCode.Failed,
          `${this.github.machine} can't read ${repo}. Check the name. If it's private, connect GitHub where you link the blueprint, or run \`raptr github login\` there.`,
        );
      return {
        servers: ["game", "proxy"],
        plugins: ["viaversion", "luckperms"],
        repo_eggs: [],
        once: true,
        local: repo.startsWith("/") || repo.startsWith("~"),
        containers: true,
        profiles: BLUEPRINT_PROFILES,
      };
    },
    blueprint_link: ({ id, repo, ref, path, server, sync_before_start, trusted, profile }) => {
      if (profile && !BLUEPRINT_PROFILES.includes(profile))
        throw new RpcError(
          ErrorCode.Failed,
          `The blueprint has no profile "${profile}"; it has ${BLUEPRINT_PROFILES.join(", ")}.`,
        );
      const s = this.server(id);
      if (!["game", "proxy"].includes(server))
        throw new RpcError(
          ErrorCode.Failed,
          `The blueprint has no server "${server}"; it has game, proxy.`,
        );
      s.blueprint = {
        linked: true,
        repo: isGitHubShorthand(repo) ? `https://github.com/${repo}` : repo,
        ref: ref ?? null,
        path: path ?? null,
        server,
        sync_before_start: sync_before_start ?? false,
        sync_at_next_start: false,
        synced: null,
        pinned: null,
        auto: "notify",
        latest: null,
        behind: false,
        dev: false,
        trusted: trusted ?? false,
        profile: profile || null,
        problem: null,
        databases: [],
      };
      return this.blueprintPreview(s);
    },
    blueprint_unlink: ({ id }) => {
      const s = this.server(id);
      s.blueprint = undefined;
      s.blueprintReleases = undefined;
      return { message: "Unlinked. Its files stay as they are." };
    },
    blueprint_status: ({ id }) => this.blueprintStatus(this.server(id)),
    blueprint_preview: ({ id }) => this.blueprintPreview(this.linked(id)),
    blueprint_sync: ({ id, restart }) => {
      const s = this.linked(id);
      const link = s.blueprint as NonNullable<FakeServer["blueprint"]>;
      if (!link.trusted && !s.inContainer)
        throw new RpcError(
          ErrorCode.Failed,
          "This server runs on this computer, and its blueprint isn't trusted: its jars and plugins would run as you. Trust the blueprint (Settings → Blueprint) if it's yours or you trust whoever made it.",
        );
      if (!s.blueprintSecrets?.DB_PASSWORD)
        throw new RpcError(ErrorCode.Failed, "Fill in its secrets first: DB_PASSWORD.");
      if (s.state === "running" && !restart) {
        link.sync_at_next_start = true;
        return { commit: "", changed: 0, checked: false, message: "It syncs when it next starts." };
      }
      const commit = link.pinned ?? BLUEPRINT_HEAD;
      const at = new Date().toISOString();
      const subject = BLUEPRINT_COMMITS[commit] ?? "A pinned release";
      const message = `Synced ${commit} (4 changes).`;
      // The first sync comes with a little history: an older release and a failed one.
      s.blueprintReleases ??= [
        {
          commit: "f00dfeedbeef",
          subject: "Try a bigger view distance",
          at: new Date(Date.now() - 86_400_000).toISOString(),
          changed: 1,
          ok: false,
          message:
            "It crashed soon after starting. The sync was undone and the server runs as before.",
        },
        {
          commit: "0123456789ab",
          subject: "First version",
          at: new Date(Date.now() - 3 * 86_400_000).toISOString(),
          changed: 9,
          ok: true,
          message: "Synced 0123456789ab (9 changes).",
        },
      ];
      s.blueprintReleases.unshift({ commit, subject, at, changed: 4, ok: true, message });
      this.syncDatabases(s);
      link.synced = { commit, subject, at };
      link.sync_at_next_start = false;
      return { commit, changed: 4, checked: s.state === "running", message };
    },
    blueprint_secret_set: ({ id, name, value }) => {
      const s = this.linked(id);
      s.blueprintSecrets = { ...s.blueprintSecrets, [name]: value };
      if (!value) delete s.blueprintSecrets[name];
      return { message: value ? `Set ${name}.` : `Cleared ${name}.` };
    },
    blueprint_save: ({ id, folder, link }) => {
      const s = this.server(id);
      if (!folder.trim()) throw new RpcError(ErrorCode.InvalidParams, "Pick a folder.");
      if (link)
        s.blueprint = {
          linked: true,
          repo: folder,
          ref: null,
          path: null,
          server: s.name.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
          sync_before_start: false,
          sync_at_next_start: false,
          synced: null,
          pinned: null,
          auto: "notify",
          latest: null,
          behind: false,
          dev: false,
          trusted: true,
          profile: null,
          problem: null,
          databases: [],
        };
      if (link) s.blueprintSecrets = { ...s.blueprintSecrets, DB_PASSWORD: "kept" };
      return {
        file: `${folder}/raptr-blueprint.toml`,
        server: s.name.toLowerCase().replace(/[^a-z0-9]+/g, "-"),
        files: [
          "server.properties",
          "bukkit.yml",
          "spigot.yml",
          "plugins/LuckPerms/config.yml.tmpl",
        ],
        plugins: ["luckperms v5.5.95-bukkit", "viaversion 5.12.3"],
        jars: ["OurOwn.jar"],
        secrets: ["LUCKPERMS_PASSWORD (password in plugins/LuckPerms/config.yml)"],
        left_out: [],
        linked: !!link,
      };
    },
    blueprint_settings: ({ id, sync_before_start, auto, profile }) => {
      const s = this.linked(id);
      const link = s.blueprint as NonNullable<FakeServer["blueprint"]>;
      if (profile != null) link.profile = profile.trim() || null;
      if ((auto === "next_start" || sync_before_start) && !link.trusted)
        throw new RpcError(
          ErrorCode.Failed,
          "Syncing new commits by itself skips the preview, so it's only for a blueprint you trust.",
        );
      if (sync_before_start != null) link.sync_before_start = sync_before_start;
      if (auto) link.auto = auto;
      return this.blueprintStatus(s);
    },
    blueprint_trust: ({ id, trusted }) => {
      const s = this.linked(id);
      const link = s.blueprint as NonNullable<FakeServer["blueprint"]>;
      link.trusted = trusted;
      if (!trusted) {
        if (link.auto === "next_start") link.auto = "notify";
        link.sync_before_start = false;
        link.dev = false;
      }
      return this.blueprintStatus(s);
    },
    blueprint_create: ({ repo, ref, path, servers, accept_eula, trusted, profile }) => {
      if (repo.includes("missing"))
        throw new RpcError(ErrorCode.Failed, "Git: repository not found");
      if (!accept_eula)
        throw new RpcError(
          ErrorCode.Failed,
          "game has a EULA to accept first (Minecraft's: https://aka.ms/MinecraftEULA).",
        );
      const names = ["game", "proxy"].filter((n) => !servers?.length || servers.includes(n));
      const title = blueprintTitle(repo);
      const ids = names.map((name, i) => {
        let id = `${title}-${name}`.toLowerCase().replace(/[^a-z0-9]+/g, "-");
        while (this.servers.has(id)) id += "-2";
        const s = this.add(
          id,
          `${title} ${name}`,
          name === "proxy" ? "minecraft/velocity" : "minecraft/paper",
          name === "proxy" ? "Velocity" : "Paper",
          "1.21.4",
          25570 + i,
        );
        s.settings.group = title;
        s.state = "installing";
        s.blueprint = {
          linked: true,
          repo: isGitHubShorthand(repo) ? `https://github.com/${repo}` : repo,
          ref: ref ?? null,
          path: path ?? null,
          server: name,
          sync_before_start: false,
          sync_at_next_start: true,
          synced: null,
          pinned: null,
          auto: "notify",
          latest: null,
          behind: false,
          dev: false,
          trusted: trusted ?? false,
          profile: profile || null,
          problem: null,
          databases: [],
        };
        s.inContainer = !trusted;
        // Installed, then synced: the blueprint's databases are made and linked.
        this.later(1200, () => {
          this.setState(id, "stopped");
          this.syncDatabases(s);
          this.emit({ type: "servers_changed" });
        });
        return id;
      });
      this.emit({ type: "servers_changed" });
      return { ids };
    },
    blueprint_network: ({ id }) => {
      const me = this.linked(id).blueprint;
      const order = ["game", "limbo", "proxy"];
      return [...this.servers.values()]
        .filter((s) => s.blueprint?.repo === me?.repo && s.blueprint?.path === me?.path)
        .sort(
          (a, b) =>
            order.indexOf(a.blueprint?.server ?? "") - order.indexOf(b.blueprint?.server ?? ""),
        )
        .map((s) => ({
          id: s.id,
          server: s.blueprint?.server ?? "",
          name: s.name,
          state: s.state,
        }));
    },
    blueprint_network_power: ({ id, action }) => {
      const me = this.linked(id).blueprint;
      const peers = [...this.servers.values()].filter(
        (s) => s.blueprint?.repo === me?.repo && s.blueprint?.path === me?.path,
      );
      for (const s of peers) {
        if (action === "stop") this.setState(s.id, "stopped");
        else if (action === "start" || action === "restart") this.setState(s.id, "running");
        else if (action === "sync" && s.blueprint)
          s.blueprint.synced = {
            commit: "a1b2c3d4e5f6",
            subject: "Lower the view distance",
            at: new Date().toISOString(),
          };
      }
      const word = { start: "Started", stop: "Stopped", restart: "Restarted", sync: "Synced" }[
        action
      ];
      return { message: `${word} ${peers.length} server(s).` };
    },
    blueprint_dev: ({ id, on }) => {
      const s = this.linked(id);
      const link = s.blueprint as NonNullable<FakeServer["blueprint"]>;
      if (on && !(link.repo?.startsWith("/") || link.repo?.startsWith("~")))
        throw new RpcError(
          ErrorCode.Failed,
          "Dev mode is for a blueprint in a folder on this computer (your checkout).",
        );
      if (on && !link.trusted)
        throw new RpcError(
          ErrorCode.Failed,
          "Dev mode syncs your changes without the preview, so trust the blueprint first.",
        );
      link.dev = on;
      return this.blueprintStatus(s);
    },
    blueprint_releases: ({ id }) => this.linked(id).blueprintReleases ?? [],
    blueprint_pin: ({ id, commit }) => {
      const s = this.linked(id);
      (s.blueprint as NonNullable<FakeServer["blueprint"]>).pinned = commit || null;
      return this.blueprintStatus(s);
    },
    blueprint_promote: ({ id, from }) => {
      const s = this.linked(id);
      const source = this.linked(from).blueprint?.synced;
      if (!source) throw new RpcError(ErrorCode.Failed, "That server hasn't synced yet.");
      (s.blueprint as NonNullable<FakeServer["blueprint"]>).pinned = source.commit;
      return this.blueprintStatus(s);
    },
    doctor: () => [
      { title: "Containers", status: "ok", detail: "OrbStack 28.5.1 answers.", fix: null },
      {
        title: "Java",
        status: "ok",
        detail: "Raptr downloads the Java each server needs.",
        fix: null,
      },
      {
        title: "Router",
        status: "warn",
        detail: "The router doesn't do UPnP, so ports can't be forwarded automatically.",
        fix: "Forward the ports by hand in the router's settings, or use playit.gg.",
      },
      { title: "Disk space", status: "ok", detail: "182 GB free.", fix: null },
      ...this.databases.doctor(),
    ],
    // Chunked files: uploads land in the fake server's files as text.
    file_upload_begin: ({ id, path, size, overwrite }) => {
      if (this.server(id).files.has(path) && !overwrite)
        throw new RpcError(
          ErrorCode.Failed,
          "There's already a file there. Upload again to replace it.",
        );
      const upload = `up-${++this.uploadSeq}`;
      this.uploads.set(upload, { id, path, size, data: "" });
      return { upload, chunk_size: 1024 * 1024, path };
    },
    staging_upload_begin: ({ name, size }) => {
      const upload = `up-${++this.uploadSeq}`;
      const path = `/fake/tmp/staged-${upload}/${name}`;
      this.uploads.set(upload, { id: null, path, size, data: "" });
      return { upload, chunk_size: 1024 * 1024, path };
    },
    file_upload_chunk: ({ upload, offset, data }) => {
      const up = this.upload(upload);
      // An empty chunk only asks how much has arrived (to resume).
      if (!data) return { received: up.data.length };
      const bytes = atob(data);
      if (offset > up.data.length)
        throw new RpcError(ErrorCode.Failed, `only ${up.data.length} bytes have arrived`);
      up.data = up.data.slice(0, offset) + bytes;
      return { received: up.data.length };
    },
    file_upload_end: ({ upload }) => {
      const up = this.upload(upload);
      if (up.data.length !== up.size)
        throw new RpcError(
          ErrorCode.Failed,
          `Only ${up.data.length} of ${up.size} bytes have arrived.`,
        );
      this.uploads.delete(upload);
      if (up.id) {
        const s = this.server(up.id);
        s.files.set(up.path, up.data);
        s.modified.set(up.path, new Date().toISOString());
      }
      return { path: up.path };
    },
    file_upload_abort: ({ upload }) => ({ aborted: this.uploads.delete(upload) }),
    file_download: ({ id, path, offset, length }) => {
      const text = this.server(id).files.get(path);
      if (text === undefined) throw new RpcError(ErrorCode.Failed, "That file isn't there.");
      const start = offset ?? 0;
      const piece = text.slice(start, start + Math.min(length ?? 1024 * 1024, 1024 * 1024));
      return { data: btoa(piece), size: text.length, eof: start + piece.length >= text.length };
    },
    // Machines: just this computer.
    machines_list: () => [{ id: "local", name: "fake-mac", local: true, ssh: null }],
    machine_add: () => {
      throw new RpcError(ErrorCode.Failed, "The fake engine can't reach other machines.");
    },
    machine_rename: ({ id }) => {
      throw new RpcError(ErrorCode.Failed, `no machine with id "${id}"`);
    },
    machine_remove: () => ({ removed: false }),
    machine_install: () => ({
      ok: false,
      code: null,
      error: "No such machine.",
      output: [],
      root: false,
      warning: null,
    }),
    machine_start: () => ({
      ok: false,
      code: null,
      error: "No such machine.",
      output: [],
      root: false,
      warning: null,
    }),
    machine_update: () => ({
      ok: false,
      code: null,
      error: "No such machine.",
      output: [],
      root: false,
      warning: null,
    }),

    // Raptr Cloud: a few seconds after the code, "Ada" claims it; link_confirm answers.
    link_status: () => this.link,
    link_start: ({ cloud_url }) => {
      if (this.link.state === "linked") {
        throw new RpcError(
          ErrorCode.Failed,
          "this machine is already linked to Raptr Cloud; unlink it first (raptr unlink)",
        );
      }
      const cloud = cloud_url ?? "https://cloud.raptr.dev";
      this.link = {
        ...this.link,
        state: "pairing",
        code: "ABCD-EFGH",
        url: "https://cloud.raptr.dev/pair?code=ABCD-EFGH",
        expires_at: Math.floor(Date.now() / 1000) + 600,
        cloud_url: cloud,
        error: null,
      };
      this.later(4000, () => {
        if (this.link.state !== "pairing") return;
        this.link = {
          ...this.link,
          state: "confirm",
          code: null,
          url: null,
          machine_id: "mch_fakefakefakefakefakefake",
          account: { id: "usr_fakeada", name: "Ada", email: null },
        };
        this.emit({ type: "link_changed" });
      });
      return this.link;
    },
    link_confirm: ({ accept }) => {
      if (this.link.state !== "confirm")
        throw new RpcError(ErrorCode.Failed, "nobody has claimed this machine's code");
      this.link = accept
        ? { ...this.link, state: "linked", expires_at: null, connection: "connected" }
        : { ...this.link, ...NOT_LINKED };
      this.emit({ type: "link_changed" });
      return this.link;
    },
    link_cancel: () => {
      if (this.link.state === "pairing") this.link = { ...this.link, ...NOT_LINKED };
      return this.link;
    },
    unlink: () => {
      this.link = { ...this.link, ...NOT_LINKED };
      return this.link;
    },
  };
}

const NOT_LINKED = {
  account: null,
  state: "not_linked",
  code: null,
  url: null,
  expires_at: null,
  cloud_url: null,
  machine_id: null,
  connection: null,
  sessions: 0,
  error: null,
} as const;

/** What a server of this egg has besides the basics, as the engine says: players and
 *  worlds for Minecraft servers (not proxies), the optimizer for Java ones. */
/** Thunderstore packages for the fake Valheim server. */
const FAKE_MODS: Result<"game_mods_search"> = [
  {
    id: "RandyKnapp-EpicLoot",
    name: "EpicLoot",
    author: "RandyKnapp",
    description: "Adds loot drops, magic items, and enchanting to Valheim.",
    icon: null,
    downloads: 2_506_383,
    version: "0.16.2",
    url: "https://thunderstore.io/c/valheim/p/RandyKnapp/EpicLoot/",
  },
  {
    id: "ValheimModding-Jotunn",
    name: "Jotunn",
    author: "ValheimModding",
    description: "Jötunn, the Valheim Library.",
    icon: null,
    downloads: 9_120_000,
    version: "2.30.3",
    url: "https://thunderstore.io/c/valheim/p/ValheimModding/Jotunn/",
  },
];

/** The config files each fake server's egg names, as the real eggs do. */
function configFilesOf(egg: string): Result<"server_status">["config_files"] {
  if (egg === "standalone/terraria")
    return [
      {
        path: "serverconfig.txt",
        format: "properties",
        managed: [
          { key: "worldname", setting: "World name" },
          { key: "maxplayers", setting: "Max players" },
          { key: "port", setting: "Port" },
        ],
      },
    ];
  if (egg.startsWith("minecraft/"))
    return [
      {
        path: "server.properties",
        format: "properties",
        managed: [{ key: "server-port", setting: "Port" }],
      },
    ];
  return [];
}

function featuresOf(egg: string): ("players" | "worlds" | "properties" | "tuning")[] {
  if (!egg.startsWith("minecraft/") || /velocity|bungeecord|waterfall|geyser/.test(egg)) return [];
  if (egg === "minecraft/bedrock") return ["players", "worlds", "properties"];
  return ["players", "worlds", "properties", "tuning"];
}

/** A copy of a result, as it would arrive over the wire. Handing out the fake's own
 *  objects lets a later change to them (a copy finishing, a backup deleted) alter what
 *  the app already holds, so a refetch looks unchanged and the screen keeps the old view. */
function wire<T>(result: T): T {
  return result === undefined ? result : structuredClone(result);
}
