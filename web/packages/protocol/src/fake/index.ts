// A fake engine in the browser: the same methods and events as the real one, with
// believable servers, consoles, stats and players, so every screen can be built, tested
// and screenshotted without Rust. `new FakeEngine({ speed: 0 })` makes every delay
// immediate (tests).
import type { Event, MethodName, Methods, SubscribeParams } from "../gen/protocol";
import { ErrorCode, RpcError, type Transport, type Unsubscribe } from "../transport";
import { CATALOG } from "./catalog";

type Result<M extends MethodName> = Methods[M]["result"];
type Handler<M extends MethodName> = (
  params: Methods[M]["params"],
) => Result<M> | Promise<Result<M>>;
type State = Result<"list_servers">[number]["state"];
type Line = Result<"console_tail">["lines"][number];

interface FakeServer {
  id: string;
  name: string;
  egg: string;
  game: string;
  version: string;
  state: State;
  port: number;
  runtime: "native" | "container";
  memory: number;
  lines: Line[];
  seq: number;
  files: Map<string, string>;
  backups: Result<"backups_list">;
  online: string[];
  error: string | null;
  diagnosis: Result<"server_status">["diagnosis"];
  busy: string | null;
}

const CHAT = [
  "[Server thread/INFO]: Steve joined the game",
  "[Server thread/INFO]: <Steve> anyone want to go mining?",
  "[Server thread/INFO]: <Alex> sure, meet at spawn",
  "[Server thread/INFO]: Saving the game (this may take a moment!)",
  "[Server thread/INFO]: Saved the game",
  "[Server thread/INFO]: Alex has made the advancement [Stone Age]",
];

export interface FakeOptions {
  /** Multiplies every delay; 0 makes them immediate. */
  speed?: number;
}

export class FakeEngine implements Transport {
  private readonly servers = new Map<string, FakeServer>();
  private readonly listeners = new Set<{ filter: SubscribeParams; on: (e: Event) => void }>();
  private readonly timers = new Set<ReturnType<typeof setTimeout>>();
  private readonly speed: number;

  constructor(options: FakeOptions = {}) {
    this.speed = options.speed ?? 1;
    this.add("smp", "Survival SMP", "minecraft/paper", "Minecraft: Java Edition", "1.21.4", 25565);
    this.add("valheim", "Vikings", "steam/valheim", "Valheim", "", 2456, "container");
    this.add("kuma", "Uptime Kuma", "software/uptime-kuma", "Uptime Kuma", "", 3001, "container");
    const kuma = this.server("kuma");
    kuma.state = "crashed";
    kuma.error = "exited with code 1";
    kuma.diagnosis = {
      title: "The port is already in use",
      explanation:
        "Something else on this computer uses port 3001. Pick another port in Settings, or stop the other program.",
      fix: null,
      fix_label: null,
      details: ["Error: listen EADDRINUSE: address already in use :::3001"],
    };
    this.say("kuma", "Error: listen EADDRINUSE: address already in use :::3001");
    this.boot("smp");
  }

  /** Stops every timer (tests and hot reload). */
  dispose(): void {
    for (const t of this.timers) clearTimeout(t);
    this.timers.clear();
  }

  async call(method: string, params: object): Promise<unknown> {
    const handler = (this.handlers as Record<string, (p: object) => unknown>)[method];
    if (!handler) throw new RpcError(ErrorCode.NoMethod, `no method "${method}"`);
    await this.wait(40);
    return handler(params);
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
      files: new Map([
        ["server.properties", `server-port=${port}\nmotd=${name}\nmax-players=20\n`],
        ["eula.txt", "eula=true\n"],
        ["logs/latest.log", ""],
        ["world/level.dat", ""],
        ["plugins/EssentialsX.jar", ""],
      ]),
      backups: [
        {
          name: "2026-12-06_21-30-05",
          created: "2026-12-06T21:30:05Z",
          size: 482_000_000,
          automatic: true,
        },
      ],
      online: [],
      error: null,
      diagnosis: null,
      busy: null,
    };
    this.servers.set(id, server);
    return server;
  }

  private server(id: string): FakeServer {
    const server = this.servers.get(id);
    if (!server)
      throw new RpcError(
        ErrorCode.Failed,
        `no server with id "${id}"; call list_servers to see them`,
      );
    return server;
  }

  private emit(event: Event): void {
    const id = "id" in event ? event.id : null;
    for (const { filter, on } of this.listeners) {
      if (event.type === "console" && !filter.console) continue;
      if ((event.type === "stats" || event.type === "players") && !filter.stats) continue;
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
    };
  }

  // Methods --------------------------------------------------------------------------

  private readonly handlers: { [M in MethodName]: Handler<M> } = {
    hello: () => ({
      app: "raptr",
      version: "0.1.0",
      protocol: 1,
      window: true,
      pid: 0,
      data_dir: "/fake",
      methods: Object.keys(this.handlers),
    }),
    show_window: () => ({ shown: true }),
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
        java_needed: null,
        diagnosis: s.diagnosis,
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
    create_server: ({ name, egg, preset, version }) => {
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
    egg_import: () => ({ egg: "egg-imported", name: "Imported egg", notes: [] }),
    egg_export: ({ egg }) => ({ name: egg, format: "PTDL_v2", json: "{}" }),
    delete_server: ({ id, confirm }) => {
      if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, `This deletes the server ${id}.`);
      this.server(id);
      this.servers.delete(id);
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
          size: rest.length ? 0 : text.length,
          modified: "2026-12-07T10:00:00Z",
        });
      }
      return [...seen.values()].sort(
        (a, b) => Number(b.is_dir) - Number(a.is_dir) || a.name.localeCompare(b.name),
      );
    },
    read_file: ({ id, path }) => {
      const text = this.server(id).files.get(path);
      if (text === undefined) throw new RpcError(ErrorCode.Failed, `${path} doesn't exist`);
      return { path, content: text };
    },
    write_file: ({ id, path, content }) => {
      this.server(id).files.set(path, content);
      return { path, bytes: content.length };
    },
    delete_file: ({ id, path, confirm }) => {
      if (!confirm) throw new RpcError(ErrorCode.NeedsConfirm, `This moves ${path} to the trash.`);
      const s = this.server(id);
      for (const file of [...s.files.keys()])
        if (file === path || file.startsWith(`${path}/`)) s.files.delete(file);
      return { trashed: path };
    },
    addons_search: ({ query }) =>
      [
        {
          project_id: "Vebnzrzj",
          slug: "luckperms",
          title: "LuckPerms",
          description: "A permissions plugin.",
          author: "Luck",
          downloads: 4_200_000,
        },
        {
          project_id: "hXiIvTyT",
          slug: "essentialsx",
          title: "EssentialsX",
          description: "The essential plugin suite.",
          author: "EssentialsX",
          downloads: 3_100_000,
        },
      ].filter((a) => !query || a.title.toLowerCase().includes(query.toLowerCase())),
    addons_install: ({ project }) => ({
      installed: [`${project}.jar`],
      note: "Add-ons load the next time the server starts.",
    }),
    addons_list: () => [
      {
        file: "EssentialsX.jar",
        name: "EssentialsX",
        enabled: true,
        project_id: "hXiIvTyT",
        version: "2.21.0",
        update: null,
      },
    ],
    backups_list: ({ id }) => this.server(id).backups,
    backup_create: ({ id }) => {
      const s = this.server(id);
      const now = new Date().toISOString();
      const backup = {
        name: now.slice(0, 19).replace("T", "_").replaceAll(":", "-"),
        created: now,
        size: 482_000_000,
        automatic: false,
      };
      s.backups.unshift(backup);
      this.emit({ type: "backups_changed", id });
      return backup;
    },
    backup_restore: ({ name, confirm }) => {
      if (!confirm)
        throw new RpcError(ErrorCode.NeedsConfirm, `This replaces the files with ${name}.`);
      return { restored: name };
    },
    update_check: ({ id }) => ({
      id,
      build: "build 130",
      new_build: "build 132",
      new_version: "1.21.5",
      next: "",
    }),
    update_server: ({ id }) => ({ id, updating: true, from: "build 130", to: "build 132" }),
    settings_get: () => ({
      data_dir: "/fake",
      settings: { keep_awake: true, prefer_containers: false },
    }),
    players_list: ({ id }) => {
      const s = this.server(id);
      return {
        edition: "java",
        running: s.state === "running",
        online: s.online,
        online_count: s.online.length,
        max: 20,
        whitelist_on: true,
        whitelist: [{ name: "Steve" }, { name: "Alex" }],
        ops: [{ name: "Steve", level: 4 }],
        banned: [],
      };
    },
    player_action: ({ action, player }) => ({
      outcome: "done",
      message: `${action} ${player ?? ""}`.trim(),
    }),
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
    world_seed: ({ seed }) => ({ seed, note: "The seed only affects worlds made from now on." }),
  };
}
