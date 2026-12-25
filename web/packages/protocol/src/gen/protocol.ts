// Generated from protocol.json by scripts/gen.mjs: don't edit by hand.
/* eslint-disable */

/** The protocol version this client speaks (`hello`'s `protocol`). */
export const PROTOCOL_VERSION = 1;

/** Who's answering: Raptr's version, the protocol version, whether it has a window, and every method. */
/**
 * No parameters.
 */
export interface HelloParams {}

export interface HelloResult {
  /**
   * Always `raptr`.
   */
  app: string;
  /**
   * Raptr's version.
   */
  version: string;
  /**
   * The protocol's version ([`crate::protocol::VERSION`]).
   */
  protocol: number;
  /**
   * The desktop app answers (it has a window); `raptr serve` doesn't.
   */
  window: boolean;
  /**
   * The app that started this engine for itself (`raptr serve --guest swoop`), when
   * one did. A guest engine hands its servers over (`handoff`) when the Raptr app opens.
   */
  guest: string | null;
  pid: number;
  data_dir: string;
  methods: string[];
  /**
   * The computer this engine runs on.
   */
  machine: {
    /**
     * Its host name.
     */
    name: string;
    /**
     * `macos`, `linux` or `windows`.
     */
    os: string;
    /**
     * `aarch64` or `x86_64`.
     */
    arch: string;
  };
  /**
   * Its id in Raptr Cloud when it's linked (so an app that also reaches it over SSH
   * can tell they're the same engine).
   */
  link_machine_id: string | null;
  /**
   * Who this connection is and what it may do, so apps hide what it can't.
   */
  caller: {
    kind: "owner" | "link";
    /**
     * What a caller may do: permissions on every server (`machine`), on single servers, and
     * on servers in a group (`group` in list_servers). `admin` is only ever in `machine`.
     */
    perms: {
      /**
       * Items: What a caller may do: decision 0005's per-server permissions, plus `admin` for
       * what belongs to the whole app (its settings, eggs, databases, machines).
       *
       * Granting these to someone else (steps 2 and 3): `files.write`, `addons` and
       * `settings` amount to running code on the machine as its user (a plugin, a changed
       * start command or JVM flag is code), so give them only to people trusted that far.
       * Anything that reads or writes a path outside a server's folder (files_import,
       * files_export), or decides what code a blueprint may bring in (blueprint_dev,
       * blueprint_trust), is `admin`.
       */
      machine: (
        | "status"
        | "console.read"
        | "console.send"
        | "power"
        | "kill"
        | "files.read"
        | "files.write"
        | "backups"
        | "backups.restore"
        | "addons"
        | "settings"
        | "delete"
        | "admin"
      )[];
      servers: {
        /**
         * Items: What a caller may do: decision 0005's per-server permissions, plus `admin` for
         * what belongs to the whole app (its settings, eggs, databases, machines).
         *
         * Granting these to someone else (steps 2 and 3): `files.write`, `addons` and
         * `settings` amount to running code on the machine as its user (a plugin, a changed
         * start command or JVM flag is code), so give them only to people trusted that far.
         * Anything that reads or writes a path outside a server's folder (files_import,
         * files_export), or decides what code a blueprint may bring in (blueprint_dev,
         * blueprint_trust), is `admin`.
         */
        [k: string]:
          | (
              | "status"
              | "console.read"
              | "console.send"
              | "power"
              | "kill"
              | "files.read"
              | "files.write"
              | "backups"
              | "backups.restore"
              | "addons"
              | "settings"
              | "delete"
              | "admin"
            )[]
          | undefined;
      };
      groups: {
        /**
         * Items: What a caller may do: decision 0005's per-server permissions, plus `admin` for
         * what belongs to the whole app (its settings, eggs, databases, machines).
         *
         * Granting these to someone else (steps 2 and 3): `files.write`, `addons` and
         * `settings` amount to running code on the machine as its user (a plugin, a changed
         * start command or JVM flag is code), so give them only to people trusted that far.
         * Anything that reads or writes a path outside a server's folder (files_import,
         * files_export), or decides what code a blueprint may bring in (blueprint_dev,
         * blueprint_trust), is `admin`.
         */
        [k: string]:
          | (
              | "status"
              | "console.read"
              | "console.send"
              | "power"
              | "kill"
              | "files.read"
              | "files.write"
              | "backups"
              | "backups.restore"
              | "addons"
              | "settings"
              | "delete"
              | "admin"
            )[]
          | undefined;
      };
      /**
       * May do what protected servers keep for owners and admins (kill, delete, restore,
       * version changes).
       */
      protected: boolean;
    };
    /**
     * The team role from the link token (owner, admin, operator, viewer, guest…), for
     * show only.
     */
    role: string | null;
    /**
     * The person's (or service account's) name from the link token.
     */
    name: string | null;
  };
}

/** Bring the Raptr window forward. */
/**
 * No parameters.
 */
export interface ShowWindowParams {}

export interface ShowWindowResult {
  shown: boolean;
}

/** A guest engine (hello's guest) stops its servers, notes them to start again, and exits, so the Raptr app can own the data folder. Other engines refuse. */
/**
 * No parameters.
 */
export interface HandoffParams {}

/**
 * What `handoff` did: the servers it stopped, which the next owner starts again.
 */
export interface HandoffResult {
  resume: string[];
}

/** List the game servers in Raptr: id, game, version, state (running, stopped, starting, crashed, installing…), port and players. */
/**
 * No parameters.
 */
export interface ListServersParams {}

/**
 * Items: A server, briefly.
 */
export type ListServersResult = {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}[];

/** One server in detail: state, last error and (after a crash or failed install) a diagnosis in plain words with a suggested fix, players (with names), port and the address to join, memory and CPU, folder, and which add-on kinds it takes. */
export interface ServerStatusParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * A server in detail.
 */
export interface ServerStatusResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
  /**
   * The server type's name: `Paper`, `Valheim`.
   */
  recipe_name: string | null;
  /**
   * Where a server runs.
   */
  runtime: "native" | "container";
  /**
   * What went wrong last.
   */
  last_error: string | null;
  /**
   * A job running on it (an install, a backup, an update), in words.
   */
  busy: string | null;
  /**
   * Where players on this network join.
   */
  address: string | null;
  memory_mb: number | null;
  cpu_percent: number | null;
  folder: string;
  auto_restart: boolean;
  autostart: boolean;
  /**
   * The add-on kinds it takes.
   */
  addon_kinds: ("plugin" | "mod" | "datapack")[];
  /**
   * Its game's console takes commands (some, like Valheim's, take none).
   */
  takes_commands: boolean;
  /**
   * The config files its egg names, and the keys Raptr writes into them before
   * each start.
   *
   * Items: A config file a server's egg names.
   */
  config_files: {
    /**
     * Relative to the server's folder.
     */
    path: string;
    /**
     * properties, ini, json, yaml, xml, or file (lines that start with each key).
     */
    format: string;
    /**
     * Keys Raptr sets before each start: a hand edit to one of these is replaced.
     */
    managed: {
      key: string;
      /**
       * The server setting it comes from (its label), when it's one.
       */
      setting: string | null;
    }[];
  }[];
  /**
   * What its backups leave out: the game's own files, which a reinstall puts back
   * (`ShooterGame/Binaries`, `steamcmd`). A restore leaves them as they are.
   */
  backup_skip: string[];
  /**
   * Where its mods come from (Thunderstore, uMod), for games other than Minecraft.
   */
  mods: {
    /**
     * thunderstore or umod.
     */
    source: string;
    /**
     * The site's name: "Thunderstore", "uMod".
     */
    site: string;
    /**
     * Mods can be added now (its mod loader is on).
     */
    ready: boolean;
    /**
     * Why not, when they can't.
     */
    note: string | null;
  } | null;
  /**
   * Its Steam Workshop setting, for games that have one.
   */
  workshop: {
    /**
     * It takes one collection's id rather than items.
     */
    collection: boolean;
    /**
     * When a change is used: restart or reinstall.
     */
    apply: string;
  } | null;
  /**
   * Raptr knows where its game keeps its worlds (game_worlds_list), for games other
   * than Minecraft.
   */
  game_worlds: boolean;
  /**
   * What else Raptr can do for it: what its egg lists that Raptr can do for its
   * game. Each has its own page.
   *
   * Items: Something Raptr can do for a server beyond running it, its files, backups and
   * schedules. An egg lists the ones it has in `features:`, next to Pterodactyl's own
   * (`eula`, `java_version`), which Pterodactyl ignores.
   */
  features: ("players" | "worlds" | "properties" | "tuning")[];
  /**
   * The Java version it needs, when it's missing.
   */
  java_needed: number | null;
  /**
   * A crash or failed install, explained.
   */
  diagnosis: {
    /**
     * Short: "It ran out of memory".
     */
    title: string;
    /**
     * What happened and what to do, in plain words.
     */
    explanation: string;
    /**
     * What Raptr can do about it with one press.
     */
    fix:
      | (
          | {
              kind: "raise_memory";
              mb: number;
              more_mb: number;
            }
          | {
              kind: "use_java";
              major: number;
            }
          | {
              kind: "install_addon";
              addon_kind: "plugin" | "mod" | "datapack";
              project: string;
              name: string;
            }
          | {
              kind: "disable_addon";
              addon_kind: "plugin" | "mod" | "datapack";
              file: string;
            }
          | {
              kind: "pick_free_port";
              port: number;
            }
          | {
              kind: "accept_eula";
            }
          | {
              kind: "restore_backup";
              name: string;
            }
        )
      | null;
    /**
     * The fix as a button would say it.
     */
    fix_label: string | null;
    /**
     * The log lines that gave it away.
     */
    details: string[];
  } | null;
  /**
   * The Modrinth modpack it was made from (modpack_create), so a client can install
   * the same pack. Null for other servers and for packs made from a file.
   */
  modpack: {
    /**
     * Its Modrinth project.
     */
    project_id: string;
    /**
     * The pack version installed, on Modrinth.
     */
    version_id: string;
    title: string;
    /**
     * The pack version's number, like "1.4.2".
     */
    version_number: string;
  } | null;
}

/** Search every kind of server Raptr can make: the egg library (games and apps, e.g. "paper", "valheim", "redis", "teamspeak", "minecraft proxy") and eggs the user imported. Each entry has its egg id, category, how it runs here ("runs": native on this computer and/or container), whether this computer's CPU can run it, its EULA and its settings (variables), plus matching presets (ready-made Minecraft setups such as "Survival with friends"). Pass an entry's egg to create_server, or a preset's id as "preset". */
export interface EggsSearchParams {
  /**
   * Words to look for in names and descriptions; empty lists everything.
   */
  query?: string | null;
  /**
   * minecraft, games, voice, apps or other.
   */
  category?: (("minecraft" | "games" | "voice" | "apps" | "other") | "imported") | null;
  /**
   * At most this many (default 20).
   */
  limit?: number | null;
}

export interface EggsSearchResult {
  /**
   * How many matched (entries may be fewer: see limit).
   */
  total: number;
  entries: {
    /**
     * Pass it to create_server as egg.
     */
    egg: string;
    name: string;
    description: string;
    /**
     * A part of the library.
     */
    category: ("minecraft" | "games" | "voice" | "apps" | "other") | "imported";
    /**
     * How it runs here: native (on this computer), container, or both.
     *
     * Items: Where a server runs.
     */
    runs: ("native" | "container")[];
    /**
     * This computer's CPU can run it (natively or under emulation).
     */
    can_run?: boolean | null;
    /**
     * Why not, or that it runs under emulation.
     */
    note?: string | null;
    /**
     * It has versions to pick (see versions).
     */
    has_versions: boolean;
    /**
     * A licence to accept before making the server.
     */
    eula: {
      title: string;
      url: string;
    } | null;
    /**
     * Its settings, for create_server's values (the way it runs by default).
     *
     * Items: One setting a server takes.
     */
    variables: {
      key: string;
      label: string;
      default: string;
      help: string | null;
      /**
       * The values it takes, when it's a choice (`true`/`false` or `1`/`0`: a switch).
       */
      options?: string[];
      required?: boolean;
      /**
       * "text", "number" or "port".
       */
      kind: string;
      /**
       * Shown under Advanced: most people never change it.
       */
      advanced?: boolean;
      min?: number | null;
      max?: number | null;
    }[];
    imported?: boolean;
  }[];
  presets: {
    /**
     * Pass it to create_server as preset.
     */
    preset: string;
    name: string;
    description: string;
    egg: string;
    /**
     * The add-ons it installs.
     */
    addons: string[];
    /**
     * It turns the whitelist on: ask who should join and pass their names as
     * create_server's whitelist (and the owner's as operators), or nobody can.
     */
    whitelist: boolean;
  }[];
}

/** Game versions an egg that runs on this computer offers (Paper, Fabric, Forge, Vanilla, …), newest first; stable only unless include_unstable. */
export interface VersionsParams {
  /**
   * The egg, from eggs_search (e.g. minecraft/paper).
   */
  egg: string;
  /**
   * Include snapshots and pre-releases.
   */
  include_unstable?: boolean;
  /**
   * At most this many (default 50).
   */
  limit?: number | null;
}

export type VersionsResult = {
  id: string;
  /**
   * A full release, not a snapshot or pre-release.
   */
  stable: boolean;
}[];

/** Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). Returns its id. Poll server_status until it's "stopped" (installed) or "install_failed". If it has a EULA, show it to the user and only pass accept_eula when they agree. An imported egg that runs on this computer needs confirm: the call fails saying what it runs; show the user first. */
export interface CreateServerParams {
  /**
   * A name for the server.
   */
  name: string;
  /**
   * The egg, from eggs_search (e.g. minecraft/paper, steam/valheim, software/redis).
   */
  egg?: string | null;
  /**
   * A preset id, from eggs_search's presets (e.g. survival-with-friends): its egg,
   * settings, add-ons and backups.
   */
  preset?: string | null;
  /**
   * The game version, for eggs that run on this computer; defaults to the newest
   * stable one.
   */
  version?: string | null;
  /**
   * Settings by key, from eggs_search's variables (e.g. {"MEMORY": "4096", "PORT":
   * "25565"}); missing ones get defaults.
   */
  values?: {
    [k: string]: string | undefined;
  };
  /**
   * The user read and accepted the EULA.
   */
  accept_eula?: boolean;
  /**
   * native (on this computer) or container. Leave it out to let Raptr pick: native
   * when the egg runs that way here.
   */
  runtime?: ("native" | "container") | null;
  /**
   * Needed for an imported egg that runs on this computer (its own commands run as
   * the user): the call fails saying what it runs. Show the user, and pass true only
   * once they agree.
   */
  confirm?: boolean;
  /**
   * With a Minecraft preset that turns the whitelist on (its `whitelist`): the
   * players' names to let in, added while it installs. Ask the user who should join;
   * without names nobody can until they're added (players_list, player_action).
   */
  whitelist?: string[];
  /**
   * With a Minecraft preset: players to let in and make operators (usually the
   * owner's own name).
   */
  operators?: string[];
}

export interface CreateServerResult {
  id: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * What to do next.
   */
  next: string;
}

/** Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). Raptr detects the type (Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock; other jars run as a custom Java server; Steam games by their Steam app, Terraria, tModLoader, tShock and Factorio, made from their eggs) and version, copies the files in (never moving the original) with its worlds, plugins, mods and settings, then installs. If it has a EULA, show it to the user and only pass accept_eula when they agree. Its files can run on this computer: ask the user first and pass confirm. */
export interface ImportServerParams {
  /**
   * A server folder on this computer, or a .zip/.tar.gz of one.
   */
  path: string;
  /**
   * A name; defaults to the folder's.
   */
  name?: string | null;
  /**
   * The game version, when Raptr can't tell.
   */
  version?: string | null;
  /**
   * The user read and accepted the EULA.
   */
  accept_eula?: boolean;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface ImportServerResult {
  id: string;
  /**
   * What Raptr found, in words.
   */
  detected: string;
  recipe: string;
  notes: string[];
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  next: string;
}

/** Search Modrinth for Minecraft modpacks that run on Fabric, Forge or NeoForge (Quilt packs aren't supported). Then modpack_versions for a pack's versions. */
export interface ModpacksSearchParams {
  /**
   * Words to search for; empty lists the most downloaded.
   */
  query?: string;
  /**
   * The order: relevance (default), downloads or newest.
   */
  sort?: ("relevance" | "downloads" | "newest") | null;
}

/**
 * Items: A modpack on Modrinth that runs on a loader Raptr supports.
 */
export type ModpacksSearchResult = {
  /**
   * Pass it to modpack_versions.
   */
  project_id: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  downloads: number;
  icon_url: string | null;
  /**
   * The loaders it uses that Raptr runs: Fabric, Forge, NeoForge.
   */
  loaders: string[];
}[];

/** A modpack's versions that Raptr can run, newest first, with the Minecraft versions and loaders each is for. Then modpack_plan or modpack_create with a version's id. */
export interface ModpackVersionsParams {
  /**
   * The modpack's project_id, from modpacks_search.
   */
  project: string;
}

/**
 * Items: One version of a modpack.
 */
export type ModpackVersionsResult = {
  /**
   * Pass it to modpack_plan and modpack_create.
   */
  id: string;
  name: string;
  /**
   * The pack's own number, like "1.4.2".
   */
  version_number: string;
  /**
   * The Minecraft versions it's for.
   */
  game_versions: string[];
  /**
   * The loaders it uses that Raptr runs: Fabric, Forge, NeoForge.
   */
  loaders: string[];
  /**
   * release, beta or alpha.
   */
  version_type: string;
  /**
   * When it was published (RFC 3339).
   */
  date_published: string;
}[];

/** What making a server from a modpack version (or a .mrpack file) takes, before anything is made: its loader and version, Minecraft version, suggested memory, and how many files the server downloads. Downloads the pack into Raptr's cache. */
export interface ModpackPlanParams {
  /**
   * A version's id, from modpack_versions. Or pass path.
   */
  version?: string | null;
  /**
   * A .mrpack file on the machine (through Raptr Cloud: one uploaded with
   * staging_upload_begin). Or pass version.
   */
  path?: string | null;
}

/**
 * What making a server from a modpack takes.
 */
export interface ModpackPlanResult {
  title: string;
  /**
   * The pack's own number, like "1.4.2" (empty if it has none).
   */
  version_number: string;
  /**
   * Fabric, Forge or NeoForge.
   */
  loader: string;
  loader_version: string;
  /**
   * The Minecraft version it runs.
   */
  minecraft: string;
  /**
   * Memory suggested, in MB.
   */
  memory: number;
  /**
   * Files the server downloads.
   */
  server_files: number;
  /**
   * Files only players need, which are left out.
   */
  client_only: number;
}

/** Make a Minecraft server from a Modrinth modpack version (or a .mrpack file): the right loader, every server-side mod and the pack's settings. Returns its id at once; it installs in the background (console_tail shows the files arriving). Poll server_status until it's "stopped" or "install_failed". Show the user the Minecraft EULA and only pass accept_eula when they agree. With path, a pack file can carry mods of its own: ask the user first and pass confirm. */
export interface ModpackCreateParams {
  /**
   * A name for the server.
   */
  name: string;
  /**
   * A version's id, from modpack_versions. Or pass path.
   */
  version?: string | null;
  /**
   * A .mrpack file on the machine (through Raptr Cloud: one uploaded with
   * staging_upload_begin). Or pass version.
   */
  path?: string | null;
  /**
   * Memory in MB; the plan's suggestion if left out.
   */
  memory?: number | null;
  /**
   * The user read and accepted the Minecraft EULA (https://aka.ms/MinecraftEULA).
   */
  accept_eula?: boolean;
  /**
   * Needed with path when an AI tool calls this: a pack file can carry mods of its
   * own, which run on the machine. Ask the user first.
   */
  confirm?: boolean;
}

export interface ModpackCreateResult {
  id: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * What to do next.
   */
  next: string;
}

/** Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. Returns its egg id for create_server and anything that couldn't be translated. An egg can run commands on this computer: ask the user first and pass confirm. */
export interface EggImportParams {
  /**
   * A file or egg folder on this computer.
   */
  path?: string | null;
  /**
   * An https address of an egg file.
   */
  url?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface EggImportResult {
  /**
   * Pass it to create_server as egg.
   */
  egg: string;
  name: string;
  /**
   * What couldn't be translated, in words.
   */
  notes: string[];
}

/** An egg as Pterodactyl egg JSON (PTDL_v2), which imports into a Pterodactyl or Pelican panel. Raptr's own features ride along in an x-raptr key unless plain. */
export interface EggExportParams {
  /**
   * The egg, from eggs_search.
   */
  egg: string;
  /**
   * Leave Raptr's x-raptr key out.
   */
  plain?: boolean;
}

export interface EggExportResult {
  name: string;
  /**
   * `PTDL_v2`.
   */
  format: string;
  /**
   * The egg as Pterodactyl JSON.
   */
  json: string;
}

/** Delete a stopped server and its whole folder, worlds included. Backups are kept. Destructive: ask the user first. */
export interface DeleteServerParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DeleteServerResult {
  deleted: string;
}

/** Start a server. It goes to "starting", then "running" when ready; poll server_status and read console_tail. A server that came from a file and runs on this computer needs confirm once: ask the user first. */
export interface StartParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Needed once for a server that came from a file and runs on this computer (the
   * start fails asking for it): its programs run as the user. Ask the user first.
   */
  confirm?: boolean;
  /**
   * Why (at most 200 characters), for the activity log. A protected server needs one
   * through Raptr Cloud.
   */
  reason?: string | null;
}

/**
 * A server, briefly.
 */
export interface StartResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}

/** Start a server once without getting its linked databases ready, for when a database host won't start (start failed saying so). The server gets no database settings this time, so plugins that need one may not work. Needs confirm like start. */
export interface StartWithoutDatabasesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Needed once for a server that came from a file and runs on this computer (the
   * start fails asking for it): its programs run as the user. Ask the user first.
   */
  confirm?: boolean;
  /**
   * Why (at most 200 characters), for the activity log. A protected server needs one
   * through Raptr Cloud.
   */
  reason?: string | null;
}

/**
 * A server, briefly.
 */
export interface StartWithoutDatabasesResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}

/** Stop a server gracefully (it saves first). It's killed if it hasn't exited in time (30 seconds, longer for games that need it). */
/**
 * Stop, restart or kill a server.
 */
export interface StopParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Why (at most 200 characters), for the activity log. A protected server needs one
   * through Raptr Cloud.
   */
  reason?: string | null;
}

/**
 * A server, briefly.
 */
export interface StopResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}

/** Stop a server gracefully, then start it again. */
/**
 * Stop, restart or kill a server.
 */
export interface RestartParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Why (at most 200 characters), for the activity log. A protected server needs one
   * through Raptr Cloud.
   */
  reason?: string | null;
}

/**
 * A server, briefly.
 */
export interface RestartResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}

/** End a server's process right away. Unsaved changes are lost; use stop unless it's stuck. */
/**
 * Stop, restart or kill a server.
 */
export interface KillParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Why (at most 200 characters), for the activity log. A protected server needs one
   * through Raptr Cloud.
   */
  reason?: string | null;
}

/**
 * A server, briefly.
 */
export interface KillResult {
  id: string;
  name: string;
  /**
   * `Minecraft: Java Edition`, `Valheim`, …
   */
  game: string | null;
  /**
   * The server type it's made from.
   */
  recipe: string;
  version: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
  /**
   * The port players join on.
   */
  port: number | null;
  players: {
    online: number;
    max: number;
    /**
     * Who's on (in server_status), when the server shares it.
     */
    names?: string[] | null;
  } | null;
  /**
   * The sidebar group it's in, if any.
   */
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * It runs on the computer itself, not in a container. Raptr Cloud callers without
   * `admin` can't change its files, add-ons or what it runs: that could run programs
   * as the computer's owner.
   */
  native: boolean;
}

/** Type a command into a running server's console, in the game's own words (Minecraft: "say hi", "op Steve"; ARK: "ServerChat hi"; Source games: "say hi"). Some games take none (Valheim, Satisfactory): then it fails and says so. Read the answer with console_tail, passing the returned cursor as since. Commands that hand out powers (op, deop, lp/luckperms, permission commands) need confirm: ask the user first. */
export interface SendCommandParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * One console command, without a leading slash.
   */
  command: string;
  /**
   * Needed from AI tools for commands that hand out powers (op, deop, lp/luckperms,
   * permission commands). Ask the user first.
   */
  confirm?: boolean;
}

export interface SendCommandResult {
  sent: string;
  /**
   * Pass it to console_tail as since to read the reply.
   */
  cursor: number;
}

/** Recent console output of a server. Without since: the last N lines. With since (a cursor from an earlier call): only newer lines. Returns a cursor to pass next time. */
export interface ConsoleTailParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * How many lines (default 100, max 2000).
   */
  lines?: number | null;
  /**
   * Only lines after this cursor.
   */
  since?: number | null;
}

export interface ConsoleTailResult {
  lines: {
    /**
     * Its number; 0 for lines read from the game's own log.
     */
    seq: number;
    /**
     * `server` (the game), `raptr` (Raptr's own notes) or `log` (from logs/latest.log).
     */
    source: string;
    text: string;
  }[];
  /**
   * Pass it as since next time for only newer lines.
   */
  cursor: number;
  /**
   * More newer lines than were returned.
   */
  more: boolean;
  /**
   * Lines that scrolled away before they could be read.
   */
  missed?: number | null;
  /**
   * Where the lines came from, when not the live console.
   */
  from?: string | null;
}

/** List a folder in a server's files. Paths are relative to the server's folder. */
export interface ListFilesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder ("" or omitted for the top).
   */
  path?: string | null;
}

export type ListFilesResult = {
  name: string;
  /**
   * Relative to the server's folder.
   */
  path: string;
  is_dir: boolean;
  size: number;
  /**
   * RFC 3339.
   */
  modified: string | null;
}[];

/** Read a text file in a server's folder (up to 4 MB), e.g. server.properties or logs/latest.log. A binary file comes back empty with binary true; as_base64 returns its bytes instead (up to 8 MB). Its modified time can be passed to write_file to avoid overwriting someone else's change. Linked databases' passwords show as ‹password hidden›; leave those where they are and write_file puts the passwords back. */
export interface ReadFileParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file, relative to the server's folder.
   */
  path: string;
  /**
   * Return the bytes as base64 (up to 8 MB), e.g. to show an image. Text is read
   * otherwise (up to 4 MB).
   */
  as_base64?: boolean;
}

export interface ReadFileResult {
  path: string;
  /**
   * The text, or base64 of the bytes (see encoding). Empty for a binary file read
   * as text.
   */
  content: string;
  /**
   * How a file's content is given.
   */
  encoding: "text" | "base64";
  /**
   * Bytes.
   */
  size: number;
  /**
   * RFC 3339. Pass it back to write_file as expected_modified.
   */
  modified: string | null;
  /**
   * It isn't text (it has a NUL byte in its first 8 KB, or isn't UTF-8).
   */
  binary: boolean;
}

/** Write a text file in a server's folder. An existing file is replaced whole, with no undo: read it first, and tell the user before replacing one they didn't ask you to change. Config changes apply on the next start. Stop the server before editing world files. Java argument files, scripts and programs need confirm: ask the user first. */
export interface WriteFileParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file, relative to the server's folder.
   */
  path: string;
  /**
   * The whole new text.
   */
  content: string;
  /**
   * The modified time read_file gave. If the file has changed since, nothing is
   * written and the call fails with a conflict (-32003).
   */
  expected_modified?: string | null;
  /**
   * Needed from AI tools for files that run or change how the server starts: Java
   * argument files (*args*.txt, user_jvm_args.txt), scripts (.sh, .bat, .cmd, .ps1,
   * .command) and programs. Ask the user first.
   */
  confirm?: boolean;
}

export interface WriteFileResult {
  path: string;
  bytes: number;
  /**
   * When it changed now (RFC 3339).
   */
  modified: string | null;
}

/** Move a file or folder in a server's folder to its trash (restorable for 7 days). Ask the user first. */
export interface DeleteFileParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file or folder.
   */
  path: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DeleteFileResult {
  trashed: string;
}

/** Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader, by words and categories, 30 a page. */
export interface AddonsSearchParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack. Optional when the server takes only one kind.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * Search words.
   */
  query?: string | null;
  /**
   * relevance (default), downloads, follows, newest or updated.
   */
  sort?: ("relevance" | "downloads") | "follows" | "newest" | "updated";
  /**
   * Only add-ons in all of these categories (names from addon_categories, like "economy").
   */
  categories?: string[];
  /**
   * Skip this many results, for the next page (30 a page).
   */
  offset?: number;
}

export type AddonsSearchResult = {
  /**
   * Pass it to addons_install as project.
   */
  project_id: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  downloads: number;
  /**
   * How many follow it on Modrinth.
   */
  follows: number;
  /**
   * Its icon (an https URL), if it has one.
   */
  icon_url: string | null;
  /**
   * Its categories, as Modrinth names them ("economy", "utility").
   */
  categories: string[];
  /**
   * When it last changed (RFC 3339).
   */
  updated: string;
  /**
   * Its featured gallery image (an https URL), if any.
   */
  gallery: string | null;
  /**
   * Its theme colour (0xRRGGBB), if Modrinth has one.
   */
  color: number | null;
}[];

/** An add-on's full Modrinth page for a server: long description, gallery, authors, license, links, the versions that fit the server with changelogs, what it requires and whether it's installed. */
export interface AddonProjectParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack. Optional when the server takes only one kind.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * The Modrinth project id or slug.
   */
  project: string;
}

/**
 * An add-on's page: everything Modrinth says about it, what fits this server, and
 * whether it's installed.
 */
export interface AddonProjectResult {
  project_id: string;
  slug: string;
  title: string;
  /**
   * One line.
   */
  description: string;
  /**
   * The long description, in Markdown (it may hold some HTML). Not sanitised.
   */
  body: string;
  icon_url: string | null;
  /**
   * Its theme colour (0xRRGGBB), if Modrinth has one.
   */
  color: number | null;
  downloads: number;
  follows: number;
  categories: string[];
  license: {
    /**
     * SPDX id ("MIT"), or "LicenseRef-…".
     */
    id: string;
    name: string;
    url: string | null;
  } | null;
  links: {
    /**
     * Its page on Modrinth.
     */
    page: string;
    source: string | null;
    issues: string | null;
    wiki: string | null;
    discord: string | null;
    /**
     * Where to support the authors.
     */
    donate: {
      /**
       * "Patreon", "Ko-fi", "Other"…
       */
      platform: string;
      url: string;
    }[];
  };
  gallery: {
    /**
     * The image (an https URL).
     */
    url: string;
    title: string | null;
    description: string | null;
    featured: boolean;
  }[];
  /**
   * When it was first published (RFC 3339).
   */
  published: string;
  /**
   * When it last changed (RFC 3339).
   */
  updated: string;
  /**
   * The people behind it, owner first.
   */
  authors: {
    name: string;
    /**
     * "Owner", "Developer"…
     */
    role: string;
    avatar_url: string | null;
  }[];
  /**
   * Its versions that fit this server (game version and loader), newest first, at most 50.
   */
  versions: {
    /**
     * Pass it to addons_install as version.
     */
    id: string;
    name: string;
    number: string;
    /**
     * release, beta or alpha.
     */
    channel: string;
    /**
     * When it came out (RFC 3339).
     */
    published: string;
    downloads: number;
    /**
     * What changed, in Markdown. Not sanitised.
     */
    changelog: string | null;
    /**
     * The game versions it's for.
     */
    game_versions: string[];
    loaders: string[];
  }[];
  /**
   * Some version fits this server.
   */
  fits: boolean;
  /**
   * What else the newest fitting version needs; installing brings these too.
   *
   * Items: Another add-on, named.
   */
  requires: {
    project_id: string;
    slug: string;
    title: string;
    icon_url: string | null;
    /**
     * Already in the server.
     */
    installed: boolean;
  }[];
  /**
   * The installed copy, when it's in the server.
   */
  installed: {
    file: string;
    name: string;
    enabled: boolean;
    /**
     * Set when Modrinth knows the file.
     */
    project_id: string | null;
    /**
     * Its Modrinth slug, when known.
     */
    slug: string | null;
    /**
     * Its one-line description, when Modrinth knows it.
     */
    description: string | null;
    /**
     * Its icon (an https URL), when known.
     */
    icon_url: string | null;
    version: string | null;
    /**
     * A newer version for this server.
     */
    update: string | null;
  } | null;
}

/** The Modrinth categories a server's add-ons can be searched by. */
export interface AddonCategoriesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack. Optional when the server takes only one kind.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
}

/**
 * Items: A Modrinth category to narrow a search by.
 */
export type AddonCategoriesResult = {
  /**
   * What to pass to addons_search ("economy").
   */
  name: string;
  /**
   * Its group: "categories", "features", "performance impact"…
   */
  header: string;
}[];

/** Install an add-on from Modrinth (and what it requires) into a server: its newest fitting version, or one picked from addon_project. Loads on the next start. */
export interface AddonsInstallParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack. Optional when the server takes only one kind.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * The Modrinth project id or slug, from addons_search.
   */
  project: string;
  /**
   * A version id from addon_project to install that one. The newest fitting one when left out.
   */
  version?: string | null;
}

export interface AddonsInstallResult {
  /**
   * The files added.
   */
  installed: string[];
  note: string;
}

/** The add-ons installed in a server, as Modrinth knows them, optionally with available updates. */
export interface AddonsListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack. Optional when the server takes only one kind.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * Also ask Modrinth for updates (slower).
   */
  check_updates?: boolean;
}

export type AddonsListResult = {
  file: string;
  name: string;
  enabled: boolean;
  /**
   * Set when Modrinth knows the file.
   */
  project_id: string | null;
  /**
   * Its Modrinth slug, when known.
   */
  slug: string | null;
  /**
   * Its one-line description, when Modrinth knows it.
   */
  description: string | null;
  /**
   * Its icon (an https URL), when known.
   */
  icon_url: string | null;
  version: string | null;
  /**
   * A newer version for this server.
   */
  update: string | null;
}[];

/** Search a non-Minecraft game's mod site for mods that fit it: Thunderstore (Valheim's BepInEx mods) or uMod (Rust's Oxide and Carbon plugins), 30 at a time, most downloaded first. server_status's mods says which, and whether its mod loader is on. */
export interface GameModsSearchParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Words to search for; empty lists the most downloaded.
   */
  query?: string;
}

export type GameModsSearchResult = {
  /**
   * Pass it to game_mods_install.
   */
  id: string;
  name: string;
  author: string;
  description: string;
  icon: string | null;
  downloads: number;
  version: string | null;
  url: string | null;
}[];

/** The mods in a non-Minecraft game's mod folder (Thunderstore packages, uMod plugins). */
export interface GameModsListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export type GameModsListResult = {
  /**
   * Pass it to game_mods_remove.
   */
  id: string;
  name: string;
  version: string | null;
  /**
   * Its file or folder in the server's folder.
   */
  path: string;
}[];

/** Install a mod from game_mods_search into a non-Minecraft game, with the mods it needs (Thunderstore). Loads at the next start. */
export interface GameModsInstallParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The mod's id, from game_mods_search or game_mods_list.
   */
  mod: string;
}

export interface GameModsInstallResult {
  /**
   * What was added, dependencies included.
   */
  installed: string[];
  note: string;
}

/** Remove a mod (to the server's trash, restorable for 7 days). Ask the user first. */
export interface GameModsRemoveParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The mod's id, from game_mods_list.
   */
  mod: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface GameModsRemoveResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A non-Minecraft game's worlds (Valheim, Terraria, tModLoader, tShock, Factorio): each world's files, size and last save, and which one the server plays. */
export interface GameWorldsListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface GameWorldsListResult {
  worlds: {
    name: string;
    /**
     * Its files, relative to the server's folder.
     */
    files: string[];
    /**
     * Bytes.
     */
    size: number;
    /**
     * When it was last saved (RFC 3339).
     */
    modified: string | null;
    /**
     * The one the server plays.
     */
    active: boolean;
  }[];
  /**
   * The setting that picks the world ("World name").
   */
  setting: string;
  /**
   * The world it's set to, even before it's made.
   */
  active: string;
}

/** Make a non-Minecraft game play another world from its next start; a new name makes a new world. */
export interface GameWorldSwitchParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A world from game_worlds_list, or a new name (made at the next start).
   */
  name: string;
}

export interface GameWorldSwitchResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Move one of a stopped non-Minecraft game's worlds to its trash (restorable for 7 days). Destructive: ask the user first. */
export interface GameWorldDeleteParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The world, from game_worlds_list.
   */
  name: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface GameWorldDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A game's Steam Workshop items (ARK, CS2, Garry's Mod, Conan, Squad), with their names and pictures from Steam. */
export interface WorkshopListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface WorkshopListResult {
  items: {
    id: string;
    title: string | null;
    preview: string | null;
    /**
     * It's from another game's Workshop, so it won't load.
     */
    other_game: boolean;
  }[];
  /**
   * It takes one collection's id rather than items.
   */
  collection: boolean;
  /**
   * When a change is used: restart or reinstall.
   */
  apply: string;
}

/** Set a game's Steam Workshop items (ids or links, the whole list). Used at its next restart, or reinstall for some games (workshop_list's apply says). */
export interface WorkshopSetParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Workshop item ids or links (steamcommunity.com/sharedfiles/filedetails/?id=…), in
   * load order; the whole list, replacing what's there.
   */
  items: string[];
}

export interface WorkshopSetResult {
  items: string[];
  note: string;
}

/** The database hosts Raptr runs (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB, each in a container), with their engine, state, port on this computer, memory and how many databases each holds. */
/**
 * No parameters.
 */
export interface DbHostsListParams {}

export type DbHostsListResult = {
  id: string;
  name: string;
  /**
   * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
   * per host) or MongoDB (documents, not tables).
   */
  engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
  /**
   * The version line: "11.4", "17", "8.1".
   */
  version: string;
  /**
   * The release it runs: "11.4.14" (its line, when Raptr's versions table doesn't
   * have its image).
   */
  release: string;
  /**
   * Its port on this computer (127.0.0.1 only).
   */
  port: number;
  memory_mb: number;
  /**
   * Stays on when no linked server runs.
   */
  keep_running: boolean;
  /**
   * What a database host is doing.
   */
  state: ("stopped" | "starting" | "running" | "stopping") | "failed" | "data_gone" | "no_engine";
  last_error: string | null;
  /**
   * How many databases it holds.
   */
  databases: number;
  /**
   * Bytes on disk, when known.
   */
  size_bytes: number | null;
  /**
   * Who else can connect: off (only this computer and its linked servers), lan or
   * internet (see db_host_reach).
   */
  reach: "off" | "lan" | "internet";
  /**
   * RFC 3339.
   */
  created: string;
}[];

/** Make a database host (MariaDB, MySQL, PostgreSQL, Valkey or MongoDB in a container, reachable only from this computer and the servers linked to it). database_create makes one by itself when there's none, so this is rarely needed. */
export interface DbHostCreateParams {
  /**
   * A name; defaults to the engine's ("MariaDB").
   */
  name?: string | null;
  /**
   * mariadb (the default), mysql, postgres, valkey or mongodb. A Valkey host holds one
   * database.
   */
  engine?: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
  /**
   * Defaults to the engine's (512 for MariaDB, MySQL, PostgreSQL and MongoDB, 128 for
   * Valkey).
   */
  memory_mb?: number | null;
  /**
   * A version ("11.4", "11.8", "17", "18", "8.1", "9.1", "8.0") or one of its tested
   * releases; defaults to the engine's first version, newest release.
   */
  version?: string | null;
}

export type DbHostCreateResult = {
  id: string;
  name: string;
  /**
   * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
   * per host) or MongoDB (documents, not tables).
   */
  engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
  /**
   * The version line: "11.4", "17", "8.1".
   */
  version: string;
  /**
   * The release it runs: "11.4.14" (its line, when Raptr's versions table doesn't
   * have its image).
   */
  release: string;
  /**
   * Its port on this computer (127.0.0.1 only).
   */
  port: number;
  memory_mb: number;
  /**
   * Stays on when no linked server runs.
   */
  keep_running: boolean;
  /**
   * What a database host is doing.
   */
  state: ("stopped" | "starting" | "running" | "stopping") | "failed" | "data_gone" | "no_engine";
  last_error: string | null;
  /**
   * How many databases it holds.
   */
  databases: number;
  /**
   * Bytes on disk, when known.
   */
  size_bytes: number | null;
  /**
   * Who else can connect: off (only this computer and its linked servers), lan or
   * internet (see db_host_reach).
   */
  reach: "off" | "lan" | "internet";
  /**
   * RFC 3339.
   */
  created: string;
} | null;

/** Start, stop or restart a database host. Hosts also start with the servers linked to their databases. */
export interface DbHostPowerParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * start, stop or restart.
   */
  action: "start" | "stop" | "restart";
}

export interface DbHostPowerResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A database host's memory (used from its next start) and whether it keeps running when no linked server runs. */
export interface DbHostSettingsParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * Used from its next start.
   */
  memory_mb?: number | null;
  /**
   * Stay on when no linked server runs.
   */
  keep_running?: boolean | null;
}

export interface DbHostSettingsResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Delete a database host and every database in it (a final backup is kept for 30 days). Destructive: ask the user first. */
export interface DbHostDeleteParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DbHostDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A database host's recent log lines, newest last. */
export interface DbHostLogsParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * How many of the newest lines (default 200).
   */
  lines?: number | null;
}

export type DbHostLogsResult = string[];

/** For a database host whose data is gone: use the data the container engine has for it now (it's back after switching engines back), and start it. */
export interface DbHostKeepDataParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

export interface DbHostKeepDataResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Who can connect to a database host from other computers (off by default: only this computer and its linked servers), the allowed addresses, the port, whether Raptr is listening, refused connections, and how a client elsewhere connects with TLS. */
export interface DbHostReachParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

/**
 * A database host's setting for other computers, and how it's going.
 */
export interface DbHostReachResult {
  id: string;
  /**
   * Who can connect to a database host besides this computer and its linked servers.
   */
  mode: "off" | "lan" | "internet";
  /**
   * The port other computers connect to (0 until it's first opened).
   */
  port: number;
  /**
   * Items: An address or network allowed to connect.
   */
  allow: {
    /**
     * An address (192.168.1.20, fd00::7) or a network (192.168.1.0/24, 2001:db8::/32).
     */
    address: string;
    /**
     * What it is: "Alex's laptop".
     */
    note: string;
  }[];
  require_tls: boolean;
  upnp: boolean;
  names: string[];
  /**
   * Raptr is listening for other computers now (only while the host runs).
   */
  listening: boolean;
  /**
   * Why other computers can't connect though it's open (its port is taken, it isn't
   * running, a firewall).
   */
  problem: string | null;
  /**
   * The router's answer, with UPnP.
   */
  router: string | null;
  /**
   * Connections refused and let through since Raptr started listening.
   */
  refused: number;
  passed: number;
  /**
   * Where other computers connect: `192.168.1.20:33306`.
   */
  addresses: string[];
  /**
   * This computer's local network, to allow: `192.168.1.0/24`.
   */
  suggested: string | null;
  /**
   * The host has its CA certificate (db_host_ca).
   */
  has_ca: boolean;
  /**
   * The CA certificate's file name: `raptr-mariadb-ca.pem`.
   */
  ca_file: string;
  /**
   * Items: How another computer connects to one database (without its password).
   */
  connections: {
    database: string;
    user: string;
    /**
     * For apps and plugins: `postgres://…?sslmode=verify-full&sslrootcert=…`,
     * `jdbc:mariadb://…?sslMode=verify-full`, `rediss://…`, `mongodb://…?tls=true&…`.
     */
    url: string;
    /**
     * The engine's own client, asking for the password.
     */
    command: string;
  }[];
  /**
   * Refused connections and changes, newest first.
   *
   * Items: A recent line in the host's activity: a refused connection, a change.
   */
  recent: {
    /**
     * RFC 3339.
     */
    time: string;
    text: string;
    detail: string | null;
  }[];
}

/** Open a database host to other computers on the local network or the internet, change who may connect (addresses and networks), or close it (off). Only listed addresses get in, and TLS is required (always over the internet). Letting more in needs confirm: ask the user first, and never allow every address (0.0.0.0/0) without warning them that anyone could then try passwords. Closing never needs asking. */
export interface DbHostReachSetParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * off, lan (computers on the local network) or internet.
   */
  mode: "off" | "lan" | "internet";
  /**
   * Who may connect: the whole list, replacing it. Empty: keep the current list.
   */
  allow?:
    | {
        /**
         * An address (192.168.1.20, fd00::7) or a network (192.168.1.0/24, 2001:db8::/32).
         */
        address: string;
        /**
         * What it is: "Alex's laptop".
         */
        note?: string;
      }[]
    | null;
  /**
   * The port other computers connect to. Empty: the current one, or the next free one
   * from Raptr's range (33306+ for MariaDB, 34306+ for MySQL, 35432+ for PostgreSQL,
   * 36379+ for Valkey, 39017+ for MongoDB).
   */
  port?: number | null;
  /**
   * Refuse connections that don't use TLS (the default). Always on for internet.
   */
  require_tls?: boolean | null;
  /**
   * For internet: forward the port on the router (UPnP) while the host runs.
   */
  upnp?: boolean | null;
  /**
   * Other names clients use for this computer (a DNS name pointing at it), added to
   * the host's certificate. The whole list, replacing it.
   */
  names?: string[] | null;
  /**
   * Must be true to allow every address (0.0.0.0/0 or ::/0) over the internet: then
   * anyone can try passwords. Ask the user first, with that warning.
   */
  everyone?: boolean;
  /**
   * Must be true when an AI tool lets in anything that can't connect now (a wider
   * mode, more addresses, TLS off, UPnP). Ask the user first. Closing never needs it.
   */
  confirm?: boolean;
}

export interface DbHostReachSetResult {
  /**
   * What happened: "Saved.", "Saved. MariaDB restarted to turn TLS on."
   */
  message: string;
  /**
   * A database host's setting for other computers, and how it's going.
   */
  reach: {
    id: string;
    /**
     * Who can connect to a database host besides this computer and its linked servers.
     */
    mode: "off" | "lan" | "internet";
    /**
     * The port other computers connect to (0 until it's first opened).
     */
    port: number;
    /**
     * Items: An address or network allowed to connect.
     */
    allow: {
      /**
       * An address (192.168.1.20, fd00::7) or a network (192.168.1.0/24, 2001:db8::/32).
       */
      address: string;
      /**
       * What it is: "Alex's laptop".
       */
      note: string;
    }[];
    require_tls: boolean;
    upnp: boolean;
    names: string[];
    /**
     * Raptr is listening for other computers now (only while the host runs).
     */
    listening: boolean;
    /**
     * Why other computers can't connect though it's open (its port is taken, it isn't
     * running, a firewall).
     */
    problem: string | null;
    /**
     * The router's answer, with UPnP.
     */
    router: string | null;
    /**
     * Connections refused and let through since Raptr started listening.
     */
    refused: number;
    passed: number;
    /**
     * Where other computers connect: `192.168.1.20:33306`.
     */
    addresses: string[];
    /**
     * This computer's local network, to allow: `192.168.1.0/24`.
     */
    suggested: string | null;
    /**
     * The host has its CA certificate (db_host_ca).
     */
    has_ca: boolean;
    /**
     * The CA certificate's file name: `raptr-mariadb-ca.pem`.
     */
    ca_file: string;
    /**
     * Items: How another computer connects to one database (without its password).
     */
    connections: {
      database: string;
      user: string;
      /**
       * For apps and plugins: `postgres://…?sslmode=verify-full&sslrootcert=…`,
       * `jdbc:mariadb://…?sslMode=verify-full`, `rediss://…`, `mongodb://…?tls=true&…`.
       */
      url: string;
      /**
       * The engine's own client, asking for the password.
       */
      command: string;
    }[];
    /**
     * Refused connections and changes, newest first.
     *
     * Items: A recent line in the host's activity: a refused connection, a change.
     */
    recent: {
      /**
       * RFC 3339.
       */
      time: string;
      text: string;
      detail: string | null;
    }[];
  };
}

/** A database host's CA certificate (PEM), for clients on other computers to verify its TLS certificate against, optionally saved to a new file. Made the first time it's asked for. It's public: no key is in it. */
export interface DbHostCaParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * Also save it to this new file on this computer (an absolute path ending in .pem
   * or .crt). Nothing there is replaced.
   */
  save_to?: string | null;
}

/**
 * A host's CA certificate: what clients on other computers check its certificate
 * against.
 */
export interface DbHostCaResult {
  /**
   * PEM.
   */
  pem: string;
  /**
   * A name to save it as: `raptr-mariadb-ca.pem`.
   */
  file_name: string;
  /**
   * Where it was saved, when asked to.
   */
  saved_to: string | null;
}

/** A database host's backups (dumps of its databases), newest first. */
export interface DbHostBackupsParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

export type DbHostBackupsResult = {
  /**
   * Pass it to backup_restore.
   */
  name: string;
  /**
   * RFC 3339.
   */
  created: string;
  /**
   * The size of everything in it.
   */
  size: number;
  automatic: boolean;
  /**
   * How much new data it stored (compressed); the rest it shares with other backups.
   */
  added: number;
  /**
   * Why Raptr made it, when it says ("Before update to build 130"), or the user's note.
   */
  label: string | null;
  /**
   * Where it is: "local" and/or destination ids. A backup only at a destination is
   * downloaded when it's restored.
   */
  locations: string[];
  /**
   * A .zip from an older version of Raptr: kept on this computer only.
   */
  legacy: boolean;
  /**
   * The server's linked databases in it (backup_restore puts them back too), and any
   * that were skipped, with why.
   *
   * Items: A linked database in a server's backup.
   */
  databases?: {
    /**
     * The database's id (`<host>/<name>`), from databases_list.
     */
    id: string;
    /**
     * Its name in the engine.
     */
    name: string;
    /**
     * How the server knew it ("luckperms").
     */
    label: string;
    /**
     * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
     * per host) or MongoDB (documents, not tables).
     */
    engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
    /**
     * Why it isn't in the backup ("its host didn't start: …"); empty when it is.
     */
    skipped: string | null;
  }[];
}[];

/** Back up a database host's databases now. */
export interface DbHostBackupParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

export interface DbHostBackupResult {
  /**
   * Pass it to backup_restore.
   */
  name: string;
  /**
   * RFC 3339.
   */
  created: string;
  /**
   * The size of everything in it.
   */
  size: number;
  automatic: boolean;
  /**
   * How much new data it stored (compressed); the rest it shares with other backups.
   */
  added: number;
  /**
   * Why Raptr made it, when it says ("Before update to build 130"), or the user's note.
   */
  label: string | null;
  /**
   * Where it is: "local" and/or destination ids. A backup only at a destination is
   * downloaded when it's restored.
   */
  locations: string[];
  /**
   * A .zip from an older version of Raptr: kept on this computer only.
   */
  legacy: boolean;
  /**
   * The server's linked databases in it (backup_restore puts them back too), and any
   * that were skipped, with why.
   *
   * Items: A linked database in a server's backup.
   */
  databases?: {
    /**
     * The database's id (`<host>/<name>`), from databases_list.
     */
    id: string;
    /**
     * Its name in the engine.
     */
    name: string;
    /**
     * How the server knew it ("luckperms").
     */
    label: string;
    /**
     * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
     * per host) or MongoDB (documents, not tables).
     */
    engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
    /**
     * Why it isn't in the backup ("its host didn't start: …"); empty when it is.
     */
    skipped: string | null;
  }[];
}

/** Put a database host's databases back as they were in one of its backups (what's there now is backed up first). Destructive: ask the user first. */
export interface DbHostRestoreParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * The backup's name, from db_host_backups.
   */
  backup: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DbHostRestoreResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** What a database host can update to: a newer patch release of its version (an update in place) and newer versions (major moves), plus how its latest update went (steps, and whether it rolled back) and, after a major move, the version it can go back to. */
export interface DbHostUpdatesParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

/**
 * What a database host can update to.
 */
export interface DbHostUpdatesResult {
  id: string;
  /**
   * The version line: "11.4".
   */
  version: string;
  /**
   * The release it runs: "11.4.13".
   */
  release: string;
  /**
   * A newer release of its version, which db_host_update installs in place (backed up
   * first, rolled back if it doesn't check clean).
   */
  patch: string | null;
  /**
   * Newer versions ("11.8"): each a major move with db_host_update's to, into a new
   * volume, with every linked server stopped first.
   */
  majors: string[];
  /**
   * After a major move: the version db_host_go_back returns to, for 7 days.
   */
  go_back: {
    /**
     * The version it ran before: "11.4".
     */
    version: string;
    /**
     * Until when its old data is kept (RFC 3339).
     */
    until: string;
  } | null;
  /**
   * Its latest update since Raptr started.
   */
  progress: {
    /**
     * The release it ran: "11.4.13".
     */
    from: string;
    /**
     * The release it's going to: "11.4.14".
     */
    to: string;
    /**
     * A move to another version, into a new volume.
     */
    major: boolean;
    /**
     * How a host's update is going.
     */
    state: ("running" | "done") | "rolled_back" | "failed";
    /**
     * What it did so far, oldest first.
     */
    steps: string[];
    /**
     * What it's doing right now (a download's progress).
     */
    detail: string | null;
    /**
     * How it ended, in a sentence.
     */
    message: string | null;
  } | null;
}

/** Update a database host; every server linked to it must be stopped first. Without to: its newer patch release, in place (backed up first, checked after, rolled back to the old release and the backup if it doesn't check clean). With to (a newer version from db_host_updates, e.g. "11.8"): a major move into a new volume, the old one kept 7 days for db_host_go_back. Returns at once; follow it with db_host_updates. Ask the user first and pass confirm. */
export interface DbHostUpdateParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * Empty: its newer patch release. Or a version from db_host_updates' majors ("11.8")
   * for a major move, or one of its releases.
   */
  to?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface DbHostUpdateResult {
  id: string;
  from: string;
  to: string;
  major: boolean;
  next: string;
}

/** Within 7 days of a major move, put a database host back on the version and data it had before. What was written since the move is backed up, then left behind. Linked servers must be stopped. Destructive: ask the user first. */
export interface DbHostGoBackParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DbHostGoBackResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Databases, or one server's linked databases: their host, name, user, size and the servers they're linked to. Never their passwords. */
export interface DatabasesListParams {
  /**
   * Only this server's linked databases.
   */
  server?: string | null;
}

export type DatabasesListResult = {
  /**
   * `<host>/<name>`.
   */
  id: string;
  host: string;
  host_name: string;
  /**
   * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
   * per host) or MongoDB (documents, not tables).
   */
  engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
  /**
   * Its name in the engine.
   */
  name: string;
  /**
   * Its user in the engine.
   */
  user: string;
  links: {
    server: string;
    /**
     * The server's name in Raptr.
     */
    server_name: string;
    /**
     * How the server knows it: its variables' prefix and its templates' name.
     */
    label: string;
    /**
     * Plugins whose settings Raptr writes for it ("luckperms").
     */
    plugins: string[];
  }[];
  size_bytes: number | null;
  /**
   * RFC 3339.
   */
  created: string;
}[];

/** Make a database with its own user and link it to a server: the server gets its address and password as environment variables (LABEL_DB_* for MariaDB, MySQL, PostgreSQL and MongoDB, with LABEL_MONGODB_URI for MongoDB; LABEL_REDIS_* for Valkey) and {{db.<label>.*}} in templates from its next start. engine picks mariadb (the default), mysql, postgres, valkey or mongodb; its host is made the first time, and each Valkey database gets a small host of its own. database_use_plugin puts it in a plugin's settings. */
export interface DatabaseCreateParams {
  /**
   * The host to make it in; empty: the engine's first host, made the first time (for
   * valkey, a host of its own).
   */
  host?: string | null;
  /**
   * Which engine when no host is given: mariadb (the default), mysql, postgres, valkey
   * or mongodb.
   */
  engine?: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb" | null;
  /**
   * What it's for: "luckperms". Letters, digits and _.
   */
  label: string;
  /**
   * Link it to this server (its name becomes `<server>_<label>`).
   */
  server?: string | null;
}

export type DatabaseCreateResult = {
  /**
   * `<host>/<name>`.
   */
  id: string;
  host: string;
  host_name: string;
  /**
   * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
   * per host) or MongoDB (documents, not tables).
   */
  engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
  /**
   * Its name in the engine.
   */
  name: string;
  /**
   * Its user in the engine.
   */
  user: string;
  links: {
    server: string;
    /**
     * The server's name in Raptr.
     */
    server_name: string;
    /**
     * How the server knows it: its variables' prefix and its templates' name.
     */
    label: string;
    /**
     * Plugins whose settings Raptr writes for it ("luckperms").
     */
    plugins: string[];
  }[];
  size_bytes: number | null;
  /**
   * RFC 3339.
   */
  created: string;
} | null;

/** Delete a database and everything in it (its host is backed up first). Destructive: ask the user first. */
export interface DatabaseDeleteParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Link a database to another server (a network sharing one LuckPerms database). Used from the server's next start. */
export interface DatabaseLinkParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The server's id, from list_servers.
   */
  server: string;
  /**
   * How the server knows it; defaults to the database's name.
   */
  label?: string | null;
}

export interface DatabaseLinkResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Stop a server using a database; the database stays. */
export interface DatabaseUnlinkParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The server's id, from list_servers.
   */
  server: string;
}

export interface DatabaseUnlinkResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** How to reach a database, for a server (its address depends on how the server runs) or from this computer, and the variables the server gets. Without its password. */
export interface DatabaseConnectionParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * For this server (its address depends on how it runs); empty: from this computer.
   */
  server?: string | null;
}

/**
 * How to reach a database, without its password (database_password has it).
 */
export interface DatabaseConnectionResult {
  host: string;
  port: number;
  database: string;
  user: string;
  /**
   * `mysql://user@host:port/database` (`postgres://…`, `redis://user@host:port`,
   * `mongodb://user@host:port/database?authSource=database`), without the password.
   */
  url: string;
  /**
   * The environment variables the server gets (when asked for a server).
   */
  variables: string[];
}

/** A database's password. Ask the user first and pass confirm. */
export interface DatabasePasswordParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabasePasswordResult {
  password: string;
}

/** Give a database a new password; linked servers get it from their next start and plugin settings Raptr wrote are updated. */
export interface DatabasePasswordRotateParams {
  /**
   * The database's id (`<host>/<name>`), from databases_list.
   */
  id: string;
}

export interface DatabasePasswordRotateResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** The plugins on a server whose database settings Raptr can write (LuckPerms…), whether each has data of its own, and the database it uses. */
export interface DatabasePluginsParams {
  /**
   * The server's id, from list_servers.
   */
  server: string;
}

/**
 * Items: A plugin on a server whose database settings Raptr can write.
 */
export type DatabasePluginsResult = {
  /**
   * "luckperms".
   */
  id: string;
  name: string;
  /**
   * It's in the server's plugins or mods.
   */
  installed: boolean;
  /**
   * It already keeps data in its own files, which would be moved across (or, for
   * plugins Raptr can't move, left behind).
   */
  has_local_data: boolean;
  /**
   * Raptr can move its data across.
   */
  can_move_data: boolean;
  /**
   * Where the plugin explains moving its data itself (a web page), for plugins
   * Raptr can't move.
   */
  notes: string | null;
  /**
   * The engines Raptr can set it up for (a database of another engine is refused).
   *
   * Items: A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
   * per host) or MongoDB (documents, not tables).
   */
  engines: ("mariadb" | "mysql" | "postgres" | "valkey" | "mongodb")[];
  /**
   * The database it uses now, when Raptr set it up.
   */
  database: string | null;
}[];

/** Switch a plugin on a server to one of its linked databases, moving the plugin's existing data across where Raptr can (it may restart the server). Data is moved only into a database no other server uses and with no tables yet, and its host is backed up first. Ask the user first and pass confirm. */
export interface DatabaseUsePluginParams {
  /**
   * The database's id, from databases_list (linked to the server).
   */
  id: string;
  /**
   * The server's id, from list_servers.
   */
  server: string;
  /**
   * The plugin's id, from database_plugins.
   */
  plugin: string;
  /**
   * Switch even though the plugin has data in its own files that Raptr can't move
   * (has_local_data without can_move_data): it starts empty in the database and the
   * old files stay. Ask the user first.
   */
  start_empty?: boolean;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseUsePluginResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** The backups that hold a database: its host's own (dumps of every database in it) and its servers' backups (which include their linked databases), newest first. */
export interface DatabaseBackupsParams {
  /**
   * The database's id (`<host>/<name>`), from databases_list.
   */
  id: string;
}

/**
 * Items: A backup that holds a database: one of its host's own, or a server's.
 */
export type DatabaseBackupsResult = {
  /**
   * Pass it to database_restore as backup.
   */
  name: string;
  /**
   * The server whose backup it is; empty for the host's own backups.
   */
  server: string | null;
  /**
   * The server's or the host's name.
   */
  source_name: string;
  /**
   * RFC 3339.
   */
  created: string;
  automatic: boolean;
  /**
   * Its note ("Before restore").
   */
  label: string | null;
}[];

/** Put one database back as it was in a backup from database_backups (its host's or a server's), leaving the server's files and other databases alone. Its host is backed up first; the servers using it must be stopped. Destructive: ask the user first. */
export interface DatabaseRestoreParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The backup's name, from database_backups.
   */
  backup: string;
  /**
   * The server whose backup it is (from database_backups); empty: one of its host's
   * own backups.
   */
  server?: string | null;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseRestoreResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Run a .sql or .sql.gz file on this computer into a database, as the database's own user (so it can't touch anything else), in the background. For Valkey the file is a .rdb snapshot that replaces all its data (checked by Valkey first); for MongoDB a mongodump .archive or .archive.gz, or a collection's documents as .json. Its host is backed up first, the servers using it must be stopped, and if the file fails or the job is cancelled the database is put back as it was. Returns a job: follow it with database_jobs. Destructive: ask the user first. */
export interface DatabaseImportParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * A .sql or .sql.gz file on this computer (absolute path); for Valkey, a .rdb
   * snapshot, which replaces all its data. MongoDB: a mongodump archive (.archive,
   * .archive.gz) or a collection's documents as JSON (.json, .json.gz: one per line, or
   * an array), named after the collection.
   */
  file: string;
  /**
   * Must be true: the file's SQL runs in the database. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseImportResult {
  /**
   * Follow it with database_jobs; stop it with database_job_cancel.
   */
  job: number;
}

/** Save a database to a .sql.gz file on this computer, in the background: its tables, data, routines, triggers and events, never other databases, users or passwords. Valkey's is a .rdb snapshot of its keys, MongoDB's a mongodump .archive.gz. Returns a job: follow it with database_jobs. Its data leaves the database: ask the user first and pass confirm. */
export interface DatabaseExportParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * A folder on this computer (absolute path) to save `<name>-<date>.sql.gz` in (Valkey:
   * `.rdb`, MongoDB: `.archive.gz`, a mongodump archive), or a new file's path ending in
   * .sql.gz (.rdb, .archive.gz). Nothing there is replaced.
   */
  to: string;
  /**
   * AI tools: must be true (the database's data is written to a file on this
   * computer, which could be a server's folder). Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseExportResult {
  /**
   * Follow it with database_jobs; stop it with database_job_cancel.
   */
  job: number;
}

/** Database imports, exports and host backups, newest first: what each is doing, how far it's got and how it ended (finished ones stay listed for 10 minutes). database_job events follow them as they go. */
export interface DatabaseJobsParams {
  /**
   * Only this database's jobs (its id); empty: every database's.
   */
  id?: string | null;
}

/**
 * Items: An import or export, and how far it's got.
 */
export type DatabaseJobsResult = {
  /**
   * Pass it to database_job_cancel.
   */
  job: number;
  /**
   * The database's id (for a backup, the host's).
   */
  database: string;
  kind: ("import" | "export") | "backup";
  /**
   * The file it reads (import) or writes (export); for a backup, its note.
   */
  file: string;
  /**
   * What it's doing now: "Backing up first…", "Importing…".
   */
  step: string;
  /**
   * Bytes of the file read (import) or written (export) so far.
   */
  done: number;
  /**
   * The file's size, for an import.
   */
  total: number | null;
  state: "running" | "done" | "failed" | "cancelled";
  /**
   * Why it failed, or what happened after a cancel or failure.
   */
  error: string | null;
}[];

/** Stop a running database import (the database is put back as it was) or export (the unfinished file is removed). */
export interface DatabaseJobCancelParams {
  /**
   * The job, from database_jobs.
   */
  job: number;
}

export interface DatabaseJobCancelResult {
  /**
   * False if it wasn't running.
   */
  cancelled: boolean;
}

/** How a database host is doing: its state and uptime, CPU and memory, what its data takes on disk and the disk's free space, open connections against the most it takes, and each database's size. While the app keeps asking (at least once a minute), db_host_stats events follow every few seconds. */
export interface DbHostMetricsParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
}

/**
 * How a database host is doing. Numbers it couldn't read (it isn't running, or the
 * engine didn't say) are empty.
 */
export interface DbHostMetricsResult {
  id: string;
  /**
   * What a database host is doing.
   */
  state: ("stopped" | "starting" | "running" | "stopping") | "failed" | "data_gone" | "no_engine";
  /**
   * When it started (RFC 3339), while it runs.
   */
  started_at: string | null;
  /**
   * Share of the whole computer's CPU, 0 to 100.
   */
  cpu_percent: number | null;
  memory_mb: number | null;
  /**
   * The most memory it may use.
   */
  memory_limit_mb: number;
  /**
   * What its volume (its data) takes on disk.
   */
  volume_bytes: number | null;
  /**
   * Free space on the container engine's disk, where the volume lives.
   */
  disk_free_bytes: number | null;
  disk_total_bytes: number | null;
  /**
   * Open connections (not counting Raptr's own check).
   */
  connections: number | null;
  /**
   * The most connections it takes.
   */
  max_connections: number | null;
  /**
   * Each database's size, as last read.
   *
   * Items: One database's size.
   */
  databases: {
    /**
     * Its name in the engine.
     */
    name: string;
    size_bytes: number;
  }[];
  /**
   * When these were read (RFC 3339).
   */
  at: string;
}

/** What happened to a database host, newest first: starts, stops, crashes, backups and alerts (disk nearly full, connections near the most it takes, a scheduled backup that failed) and their recoveries. */
export interface DbHostActivityParams {
  /**
   * The host's id, from db_hosts_list.
   */
  id: string;
  /**
   * At most this many, newest first (default 100).
   */
  limit?: number | null;
}

export type DbHostActivityResult = {
  time: string;
  /**
   * power, crash, install, settings, backup, files, addons, schedule, players, network
   * or alert (database hosts').
   */
  kind: string;
  text: string;
  /**
   * Who did it: you (the app or the raptr command), ai (an AI tool), schedule, auto
   * (automatic backups, updates, restart after a crash, stop when empty), cloud
   * (someone through Raptr Cloud) or raptr.
   */
  actor: string | null;
  /**
   * Who exactly, for cloud: "Ada via Raptr Cloud (Ada's Mac)".
   */
  by: string | null;
  /**
   * More about it: the settings changed (old → new), the files, a crash's diagnosis.
   */
  detail: string | null;
  /**
   * What happened, for grouping: start, stop, crash, join, leave, backup, restore…
   */
  event: string | null;
  /**
   * Who or what it was about: a player's name, a file, an add-on, a backup's name.
   */
  subject: string | null;
  /**
   * The server tab it belongs to (backups, files, addons, players, config, network…).
   */
  tab: string | null;
}[];

/** The tables and views in a MariaDB, MySQL or PostgreSQL database (a MongoDB database's collections and views), with the engine's estimate of their rows (documents) and their size. */
export interface DatabaseTablesParams {
  /**
   * The database's id (`<host>/<name>`), from databases_list.
   */
  id: string;
  /**
   * Run as the database's read-only user (database_reader_add) instead of its own user.
   */
  as_reader?: boolean;
}

/**
 * Items: A table or view in a database.
 */
export type DatabaseTablesResult = {
  name: string;
  /**
   * Its schema (PostgreSQL), when not `public`.
   */
  schema: string | null;
  kind: "table" | "view";
  /**
   * The engine's estimate of its rows (not an exact count).
   */
  rows_estimate: number | null;
  /**
   * Bytes on disk, with its indexes.
   */
  size_bytes: number | null;
}[];

/** A table's structure: its columns (type, null or not, default), primary key and indexes. */
export interface DatabaseTableParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The table's name, from database_tables.
   */
  table: string;
  /**
   * Its schema, from database_tables (PostgreSQL; empty: `public`).
   */
  schema?: string | null;
  /**
   * Run as the database's read-only user instead of its own user.
   */
  as_reader?: boolean;
}

/**
 * A table's structure.
 */
export interface DatabaseTableResult {
  name: string;
  schema: string | null;
  kind: "table" | "view";
  /**
   * Items: A column of a table.
   */
  columns: {
    name: string;
    /**
     * Its type as the engine says it: `varchar(36)`, `bigint`.
     */
    data_type: string;
    nullable: boolean;
    /**
     * Its default, as SQL.
     */
    default: string | null;
    /**
     * Filled in by the engine (auto increment, identity, generated).
     */
    auto: boolean;
    /**
     * Holds bytes, not text: shown as hex (`0x…` for MariaDB and MySQL, `\x…` for PostgreSQL).
     */
    binary: boolean;
  }[];
  /**
   * Its primary key's columns; empty when it has none (then its rows can't be edited
   * here).
   */
  primary_key: string[];
  indexes: {
    name: string;
    columns: string[];
    unique: boolean;
    primary: boolean;
  }[];
}

/** A page of a table's rows (100 by default), sorted and filtered, read-only. NULL comes back as null; bytes as hex. */
export interface DatabaseRowsParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The table's name, from database_tables.
   */
  table: string;
  /**
   * Its schema (PostgreSQL; empty: `public`).
   */
  schema?: string | null;
  /**
   * Rows to skip (default 0).
   */
  offset?: number | null;
  /**
   * How many rows (default 100, at most 500).
   */
  limit?: number | null;
  /**
   * Sort by this column (default: the primary key).
   */
  sort?: string | null;
  /**
   * Sort from the largest down.
   */
  descending?: boolean;
  /**
   * Only the rows that match.
   */
  filter?: {
    /**
     * The column to filter on.
     */
    column: string;
    /**
     * equals, not_equals, contains, starts_with, greater, less, is_null or not_null.
     */
    op: "equals" | "not_equals" | "contains" | "starts_with" | "greater" | "less" | "is_null" | "not_null";
    /**
     * What to compare with (not for is_null and not_null).
     */
    value?: string | null;
  } | null;
  /**
   * Run as the database's read-only user instead of its own user.
   */
  as_reader?: boolean;
}

/**
 * A page of a table's rows.
 */
export interface DatabaseRowsResult {
  columns: string[];
  /**
   * Each row's values, in `columns`' order; null is SQL NULL.
   */
  rows: (string | null)[][];
  /**
   * Cells that are bytes or cut short.
   *
   * Items: A cell that isn't plain text, or was cut short.
   */
  cells: {
    row: number;
    column: number;
    /**
     * Bytes, not text (shown as hex, or as text with the bytes that aren't replaced).
     */
    binary: boolean;
    /**
     * Cut short: too long to show whole (and so not editable here).
     */
    cut: boolean;
  }[];
  /**
   * Its primary key's columns; empty when it has none (then rows can't be edited).
   */
  primary_key: string[];
  offset: number;
  /**
   * There are more rows after these.
   */
  more: boolean;
}

/** Change one row of a table by its primary key, or add a row (without key). Tables without a primary key can't be changed here. Ask the user first and pass confirm. */
export interface DatabaseRowSaveParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The table's name, from database_tables. It needs a primary key.
   */
  table: string;
  /**
   * Its schema (PostgreSQL; empty: `public`).
   */
  schema?: string | null;
  /**
   * The row to change, by its primary key's values (every primary key column); empty
   * to add a new row.
   */
  key?: {
    [k: string]: string | undefined;
  } | null;
  /**
   * The columns to set and their values (null for SQL NULL). Columns left out keep
   * their value (or get their default, for a new row).
   */
  values: {
    [k: string]: string | null | undefined;
  };
  /**
   * Must be true when an AI tool calls this: it changes data. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseRowSaveResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Delete one row of a table by its primary key. Destructive: ask the user first. */
export interface DatabaseRowDeleteParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The table's name, from database_tables. It needs a primary key.
   */
  table: string;
  /**
   * Its schema (PostgreSQL; empty: `public`).
   */
  schema?: string | null;
  /**
   * The row, by its primary key's values (every primary key column).
   */
  key: {
    [k: string]: string | undefined;
  };
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseRowDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Run SQL in a MariaDB, MySQL or PostgreSQL database as its own user (never an admin), with a timeout and a row cap. Read-only unless write is passed: then it can change data, so ask the user first and pass confirm. */
export interface DatabaseQueryParams {
  /**
   * The database's id, from databases_list (MariaDB, MySQL or PostgreSQL).
   */
  id: string;
  /**
   * SQL: one or more statements, separated by `;`.
   */
  sql: string;
  /**
   * Allow changes. Without it the SQL runs in a read-only transaction and anything
   * that would change data is refused.
   */
  write?: boolean;
  /**
   * Run as the database's read-only user (database_reader_add) instead of its own user.
   */
  as_reader?: boolean;
  /**
   * Stop it after this many seconds (default 30, at most 300).
   */
  timeout_secs?: number | null;
  /**
   * The most rows to return from each result (default 500, at most 5000).
   */
  max_rows?: number | null;
  /**
   * Only the next rows of one result that had more: the same SQL runs again
   * (read-only only), up to that statement, and returns that result's rows from
   * `offset`.
   */
  page?: {
    /**
     * The result's statement, from 1.
     */
    statement: number;
    /**
     * Which of the statement's results, from 1.
     */
    result: number;
    /**
     * Rows to skip: how many of the result were returned already.
     */
    offset: number;
  } | null;
  /**
   * Must be true when an AI tool runs it with write: it can change data. Ask the user
   * first.
   */
  confirm?: boolean;
}

export interface DatabaseQueryResult {
  /**
   * One per result, in order: a statement that changed rows has affected, one that
   * returned rows has them.
   *
   * Items: What one statement returned (one result of it: a procedure can return several).
   */
  results: {
    /**
     * Which statement it is, from 1.
     */
    statement: number;
    /**
     * Which of the statement's results, from 1.
     */
    result: number;
    /**
     * Its columns; empty when it returned no rows (or none came back to name them).
     */
    columns: string[];
    /**
     * Each row's values; null is SQL NULL.
     */
    rows: (string | null)[][];
    /**
     * Cells that are bytes or cut short.
     *
     * Items: A cell that isn't plain text, or was cut short.
     */
    cells: {
      row: number;
      column: number;
      /**
       * Bytes, not text (shown as hex, or as text with the bytes that aren't replaced).
       */
      binary: boolean;
      /**
       * Cut short: too long to show whole (and so not editable here).
       */
      cut: boolean;
    }[];
    /**
     * Rows it changed, for statements that change rows.
     */
    affected: number | null;
    /**
     * There are more rows after these: ask for them with page.
     */
    more: boolean;
    /**
     * Where these rows start in the whole result (0 for the first page).
     */
    offset: number;
    /**
     * How many rows the result has in all, when every one was read.
     */
    total: number | null;
  }[];
  /**
   * How many statements ran.
   */
  statements: number;
  /**
   * The user it ran as.
   */
  user: string;
  /**
   * It ran read-only (without write).
   */
  read_only: boolean;
  elapsed_ms: number;
}

/** The connections of a database's users and the queries they're running now (MariaDB, MySQL or PostgreSQL; MongoDB: their operations). */
export interface DatabaseQueriesParams {
  /**
   * The database's id, from databases_list (MariaDB, MySQL or PostgreSQL).
   */
  id: string;
}

/**
 * Items: A connection of the database's users, and what it's running.
 */
export type DatabaseQueriesResult = {
  /**
   * Pass it to database_query_kill.
   */
  process: string;
  user: string;
  /**
   * What it's doing: "Query", "Sleep", "active", "idle".
   */
  state: string;
  /**
   * For how long, in seconds.
   */
  seconds: number;
  /**
   * The SQL it's running (the first 1000 characters).
   */
  query: string | null;
}[];

/** Stop a running query from database_queries (the connection stays). Ask the user first and pass confirm. */
export interface DatabaseQueryKillParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * The connection, from database_queries.
   */
  process: string;
  /**
   * Must be true when an AI tool calls this: a server's plugin may be waiting on it.
   * Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseQueryKillResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A page of a Valkey database's keys matching a pattern, with each one's type and time to live. Pass cursor back for the next page. */
export interface DatabaseKeysParams {
  /**
   * The database's id, from databases_list (Valkey).
   */
  id: string;
  /**
   * Only keys matching this pattern (`*` any characters, `?` one; default `*`).
   */
  pattern?: string | null;
  /**
   * Where to go on from: the cursor of the previous page (default: the start).
   */
  cursor?: string | null;
  /**
   * About how many keys (default 100, at most 1000).
   */
  count?: number | null;
  /**
   * Run as the database's read-only user instead of its own user.
   */
  as_reader?: boolean;
}

export interface DatabaseKeysResult {
  keys: {
    key: string;
    type: ("string" | "hash" | "list" | "set" | "zset" | "stream") | "other";
    /**
     * Milliseconds until it expires; empty when it doesn't.
     */
    ttl_ms: number | null;
    /**
     * Its name has bytes that aren't text (shown replaced; it can't be changed here).
     */
    binary: boolean;
  }[];
  /**
   * Pass it back as cursor for the next page.
   */
  cursor: string;
  /**
   * Every key has been seen.
   */
  done: boolean;
}

/** A Valkey key's value: a string, or a page of a hash's, list's, set's, sorted set's or stream's items. */
export interface DatabaseKeyParams {
  /**
   * The database's id, from databases_list (Valkey).
   */
  id: string;
  /**
   * The key, from database_keys.
   */
  key: string;
  /**
   * Where to go on from, for hashes, lists, sets, sorted sets and streams: the next
   * of the previous page (default: the start).
   */
  cursor?: string | null;
  /**
   * About how many items (default 100, at most 1000).
   */
  count?: number | null;
  /**
   * Run as the database's read-only user instead of its own user.
   */
  as_reader?: boolean;
}

export interface DatabaseKeyResult {
  key: string;
  type: ("string" | "hash" | "list" | "set" | "zset" | "stream") | "other";
  ttl_ms: number | null;
  /**
   * Its length: bytes of a string, items of the others.
   */
  length: number | null;
  /**
   * A string's value.
   */
  text: string | null;
  /**
   * A page of the other types' items.
   *
   * Items: An item of a hash (field and value), list or set (value), sorted set (value and
   * score) or stream (entry id as field, its fields as value).
   */
  items: {
    field: string | null;
    value: string;
    score: string | null;
  }[];
  /**
   * Pass it back as cursor for the next page; empty at the end.
   */
  next: string | null;
  /**
   * The string was cut short (it's longer than shown).
   */
  cut: boolean;
  /**
   * The value has bytes that aren't text (shown replaced).
   */
  binary: boolean;
}

/** Set a Valkey key to a string, optionally expiring. Ask the user first and pass confirm. */
export interface DatabaseKeySetParams {
  /**
   * The database's id, from databases_list (Valkey).
   */
  id: string;
  /**
   * The key: new, or one holding a string.
   */
  key: string;
  /**
   * Its new value (a string).
   */
  value: string;
  /**
   * Expire it after this many seconds; empty: never.
   */
  ttl_secs?: number | null;
  /**
   * Must be true when an AI tool calls this: it changes data. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseKeySetResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Delete a Valkey key. Destructive: ask the user first. */
export interface DatabaseKeyDeleteParams {
  /**
   * The database's id, from databases_list (Valkey).
   */
  id: string;
  /**
   * The key, from database_keys.
   */
  key: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseKeyDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A page of a MongoDB collection's documents (50 by default) as extended JSON, optionally filtered and sorted, read-only. Each has its _id for database_document_save and database_document_delete. */
export interface DatabaseDocumentsParams {
  /**
   * The database's id, from databases_list (MongoDB).
   */
  id: string;
  /**
   * The collection's name, from database_tables.
   */
  collection: string;
  /**
   * Only the documents that match this filter: a JSON object in MongoDB's extended
   * JSON (`{"name": "Steve"}`, `{"age": {"$gt": 18}}`). Empty: all of them.
   */
  filter?: string | null;
  /**
   * Sort by this JSON object (`{"_id": -1}`). Empty: by `_id`.
   */
  sort?: string | null;
  /**
   * Documents to skip (default 0).
   */
  offset?: number | null;
  /**
   * How many documents (default 50, at most 500).
   */
  limit?: number | null;
  /**
   * Run as the database's read-only user instead of its own user.
   */
  as_reader?: boolean;
}

/**
 * A page of a collection's documents.
 */
export interface DatabaseDocumentsResult {
  /**
   * Items: A MongoDB document, as extended JSON.
   */
  documents: {
    /**
     * Its `_id` in canonical extended JSON (`{"$oid": "…"}`, `{"$numberInt": "1"}`):
     * pass it back as document_id to change or delete it. Empty when it has none (an
     * aggregation's result).
     */
    id: string | null;
    /**
     * The document in relaxed extended JSON, indented, for reading.
     */
    json: string;
    /**
     * The document in canonical extended JSON (every type kept exactly), for editing:
     * send it back changed to database_document_save. Empty when cut.
     */
    canonical: string | null;
    /**
     * Too big to show whole (cut short, and not editable here).
     */
    cut: boolean;
  }[];
  offset: number;
  /**
   * There are more documents after these.
   */
  more: boolean;
}

/** Replace one document of a MongoDB collection by its _id, or add one (without document_id). Ask the user first and pass confirm. */
export interface DatabaseDocumentSaveParams {
  /**
   * The database's id, from databases_list (MongoDB).
   */
  id: string;
  /**
   * The collection's name, from database_tables (a new one is made for a new
   * document).
   */
  collection: string;
  /**
   * The document to replace, by its `_id` in canonical extended JSON (a document's id
   * from database_documents); empty to add a new document.
   */
  document_id?: string | null;
  /**
   * The whole document as an extended JSON object. Replacing, its `_id` (if given)
   * must be the same; adding, MongoDB makes one when it has none.
   */
  document: string;
  /**
   * Must be true when an AI tool calls this: it changes data. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseDocumentSaveResult {
  /**
   * What happened: "Saved.", "Added."
   */
  message: string;
  /**
   * The document's `_id` in canonical extended JSON.
   */
  document_id: string;
}

/** Delete one document of a MongoDB collection by its _id. Destructive: ask the user first. */
export interface DatabaseDocumentDeleteParams {
  /**
   * The database's id, from databases_list (MongoDB).
   */
  id: string;
  /**
   * The collection's name, from database_tables.
   */
  collection: string;
  /**
   * The document's `_id` in canonical extended JSON, from database_documents.
   */
  document_id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface DatabaseDocumentDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Look for documents in a MongoDB collection: a find (filter, projection, sort, limit) or an aggregation pipeline, written as extended JSON. Always read-only: it runs as the database's read-only user, so it can't change anything. */
export interface DatabaseFindParams {
  /**
   * The database's id, from databases_list (MongoDB).
   */
  id: string;
  /**
   * The collection to look in, from database_tables.
   */
  collection: string;
  /**
   * A find's filter: a JSON object in extended JSON (`{"age": {"$gt": 18}}`).
   */
  filter?: string | null;
  /**
   * A find's projection: which fields to return (`{"name": 1, "_id": 0}`).
   */
  projection?: string | null;
  /**
   * A find's sort (`{"age": -1}`).
   */
  sort?: string | null;
  /**
   * An aggregation pipeline instead of a find: a JSON array of stages
   * (`[{"$group": {"_id": "$type", "n": {"$sum": 1}}}]`). Stages that write ($out,
   * $merge) are refused: finds are read-only.
   */
  pipeline?: string | null;
  /**
   * The most documents to return (default 500, at most 5000).
   */
  limit?: number | null;
  /**
   * Documents to skip: how many were returned already, for the next page of a find
   * (or pipeline) that had more (default 0).
   */
  offset?: number | null;
  /**
   * Run as the database's read-only user that was added (database_reader_add); it
   * runs read-only either way.
   */
  as_reader?: boolean;
  /**
   * Stop it after this many seconds (default 30, at most 300).
   */
  timeout_secs?: number | null;
}

export interface DatabaseFindResult {
  /**
   * Items: A MongoDB document, as extended JSON.
   */
  documents: {
    /**
     * Its `_id` in canonical extended JSON (`{"$oid": "…"}`, `{"$numberInt": "1"}`):
     * pass it back as document_id to change or delete it. Empty when it has none (an
     * aggregation's result).
     */
    id: string | null;
    /**
     * The document in relaxed extended JSON, indented, for reading.
     */
    json: string;
    /**
     * The document in canonical extended JSON (every type kept exactly), for editing:
     * send it back changed to database_document_save. Empty when cut.
     */
    canonical: string | null;
    /**
     * Too big to show whole (cut short, and not editable here).
     */
    cut: boolean;
  }[];
  /**
   * There are more after these: ask for them with offset.
   */
  more: boolean;
  /**
   * Where these start among all it found (0 for the first page).
   */
  offset: number;
  /**
   * The user it ran as (a read-only one: finds can't change anything).
   */
  user: string;
  elapsed_ms: number;
}

/** A database's read-only user (for a dashboard or a report) and how to reach the database as it from this computer, if it has one. Without its password. */
export interface DatabaseReaderParams {
  /**
   * The database's id (`<host>/<name>`), from databases_list.
   */
  id: string;
}

/**
 * A database's read-only user and how to reach the database as it from this computer,
 * without its password (database_reader_password has it).
 */
export type DatabaseReaderResult = {
  user: string;
  host: string;
  port: number;
  database: string;
  /**
   * `mysql://user@host:port/database` (`postgres://…`, `redis://user@host:port`,
   * `mongodb://…`), without the password.
   */
  url: string;
  /**
   * RFC 3339.
   */
  created: string;
} | null;

/** Give a database a read-only user: it can read that database and nothing else. */
export interface DatabaseReaderAddParams {
  /**
   * The database's id (`<host>/<name>`), from databases_list.
   */
  id: string;
}

/**
 * A database's read-only user and how to reach the database as it from this computer,
 * without its password (database_reader_password has it).
 */
export interface DatabaseReaderAddResult {
  user: string;
  host: string;
  port: number;
  database: string;
  /**
   * `mysql://user@host:port/database` (`postgres://…`, `redis://user@host:port`,
   * `mongodb://…`), without the password.
   */
  url: string;
  /**
   * RFC 3339.
   */
  created: string;
}

/** The password of a database's read-only user. Ask the user first and pass confirm. */
export interface DatabaseReaderPasswordParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface DatabaseReaderPasswordResult {
  password: string;
}

/** Give a database's read-only user a new password: whatever signs in with the old one stops working. Ask the user first and pass confirm. */
export interface DatabaseReaderRotateParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * Must be true when an AI tool calls this. Ask the user first: whatever signs in
   * with the old password stops working.
   */
  confirm?: boolean;
}

export interface DatabaseReaderRotateResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Remove a database's read-only user; whatever signs in as it stops working. Destructive: ask the user first. */
export interface DatabaseReaderRemoveParams {
  /**
   * The database's id, from databases_list.
   */
  id: string;
  /**
   * Must be true. Ask the user first: whatever signs in as it stops working.
   */
  confirm?: true;
}

export interface DatabaseReaderRemoveResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A server's backups, newest first. */
export interface BackupsListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export type BackupsListResult = {
  /**
   * Pass it to backup_restore.
   */
  name: string;
  /**
   * RFC 3339.
   */
  created: string;
  /**
   * The size of everything in it.
   */
  size: number;
  automatic: boolean;
  /**
   * How much new data it stored (compressed); the rest it shares with other backups.
   */
  added: number;
  /**
   * Why Raptr made it, when it says ("Before update to build 130"), or the user's note.
   */
  label: string | null;
  /**
   * Where it is: "local" and/or destination ids. A backup only at a destination is
   * downloaded when it's restored.
   */
  locations: string[];
  /**
   * A .zip from an older version of Raptr: kept on this computer only.
   */
  legacy: boolean;
  /**
   * The server's linked databases in it (backup_restore puts them back too), and any
   * that were skipped, with why.
   *
   * Items: A linked database in a server's backup.
   */
  databases?: {
    /**
     * The database's id (`<host>/<name>`), from databases_list.
     */
    id: string;
    /**
     * Its name in the engine.
     */
    name: string;
    /**
     * How the server knew it ("luckperms").
     */
    label: string;
    /**
     * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
     * per host) or MongoDB (documents, not tables).
     */
    engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
    /**
     * Why it isn't in the backup ("its host didn't start: …"); empty when it is.
     */
    skipped: string | null;
  }[];
}[];

/** Back a server up now, optionally with a note. A running server keeps running while it's copied (games that can, like Minecraft, save first). Its linked databases are dumped into it too unless turned off with backup_settings_set. A game's own files (Steam's, its install folders) are left out. Only what changed since the last backup is stored; afterwards it's copied to the server's destinations in the background. */
export interface BackupCreateParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A note shown with it ("Before the end fight").
   */
  label?: string | null;
}

export interface BackupCreateResult {
  /**
   * Pass it to backup_restore.
   */
  name: string;
  /**
   * RFC 3339.
   */
  created: string;
  /**
   * The size of everything in it.
   */
  size: number;
  automatic: boolean;
  /**
   * How much new data it stored (compressed); the rest it shares with other backups.
   */
  added: number;
  /**
   * Why Raptr made it, when it says ("Before update to build 130"), or the user's note.
   */
  label: string | null;
  /**
   * Where it is: "local" and/or destination ids. A backup only at a destination is
   * downloaded when it's restored.
   */
  locations: string[];
  /**
   * A .zip from an older version of Raptr: kept on this computer only.
   */
  legacy: boolean;
  /**
   * The server's linked databases in it (backup_restore puts them back too), and any
   * that were skipped, with why.
   *
   * Items: A linked database in a server's backup.
   */
  databases?: {
    /**
     * The database's id (`<host>/<name>`), from databases_list.
     */
    id: string;
    /**
     * Its name in the engine.
     */
    name: string;
    /**
     * How the server knew it ("luckperms").
     */
    label: string;
    /**
     * A database engine: MariaDB, MySQL, PostgreSQL, Valkey (Redis-compatible, one database
     * per host) or MongoDB (documents, not tables).
     */
    engine: "mariadb" | "mysql" | "postgres" | "valkey" | "mongodb";
    /**
     * Why it isn't in the backup ("its host didn't start: …"); empty when it is.
     */
    skipped: string | null;
  }[];
}

/** Replace a stopped server's files with a backup (the current files are backed up first), and put back the linked databases it holds (all by default; choose with databases, [] for none; the servers using them must be stopped). A backup that's only at a destination is downloaded first. Destructive: ask the user first. */
export interface BackupRestoreParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * Where to restore it from ("local" or a destination id); by default this computer
   * if it's here, otherwise the first destination that has it.
   */
  from?: string | null;
  /**
   * The databases in it (ids, from backups_list) to put back too; all of them when
   * left out, [] for none. The servers using them must be stopped.
   */
  databases?: string[] | null;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface BackupRestoreResult {
  restored: string;
  /**
   * The databases put back too (ids).
   */
  databases?: string[];
}

/** What's in a backup: the files and folders in one of its folders, with sizes, and whether the server's copy has changed since. */
export interface BackupFilesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * A folder in the backup ("world/region"); the server's folder by default.
   */
  path?: string | null;
}

/**
 * Items: One file or folder in a backup.
 */
export type BackupFilesResult = {
  /**
   * Relative to the server's folder, with `/`.
   */
  path: string;
  name: string;
  is_dir: boolean;
  /**
   * For a folder, everything in it.
   */
  size: number;
  /**
   * For a file: whether the server's copy now differs (changed or deleted since).
   */
  changed: boolean | null;
}[];

/** Put chosen files or folders back from a backup into a stopped server (what's there now goes to its trash first). Destructive: ask the user first. */
export interface BackupRestoreFilesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * Files and folders to put back ("world/playerdata", "server.properties").
   */
  paths: string[];
  /**
   * Must be true: what's at those paths now goes to the server's trash. Ask first.
   */
  confirm?: true;
}

export interface BackupRestoreFilesResult {
  /**
   * How many of the chosen paths came back.
   */
  restored: number;
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A server's backups at a glance: space used here, which automatic backups are kept, when the next is due, and each destination it copies to with how copying is going. */
export interface BackupsOverviewParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * A server's backups at a glance: space used, the schedule's retention, and each
 * destination's copying.
 */
export interface BackupsOverviewResult {
  /**
   * Space the backups take on this computer (shared data counted once).
   */
  local_bytes: number;
  /**
   * Free space on the disk that holds them.
   */
  local_free: number;
  /**
   * Which automatic backups are kept on this computer.
   */
  keep: {
    last: number;
    daily: number;
    weekly: number;
    monthly: number;
  };
  /**
   * The destinations this server's backups are copied to, with how that's going.
   */
  copies: {
    /**
     * The destination's id.
     */
    destination: string;
    name: string;
    kind: "folder" | "s3";
    /**
     * idle, copying, or failed.
     */
    state: "idle" | "copying" | "failed";
    /**
     * While copying: bytes sent of the total to send.
     */
    done: number;
    total: number;
    /**
     * Which backups it keeps.
     */
    keep: {
      last: number;
      daily: number;
      weekly: number;
      monthly: number;
    };
    /**
     * The last time everything was copied (RFC 3339).
     */
    last_copied: string | null;
    /**
     * Why the last copy failed.
     */
    error: string | null;
    /**
     * Space the server's backups take there, when known.
     */
    used_bytes: number | null;
  }[];
  /**
   * Automatic backups: every N hours (from the server's backup schedule); null is off.
   */
  every_hours: number | null;
  /**
   * When the next automatic backup is due (RFC 3339).
   */
  next: string | null;
  /**
   * Backups hold dumps of the server's linked databases.
   */
  include_databases: boolean;
}

/** Change which automatic backups a server keeps here and at its destinations, which destinations it copies to, and whether its backups include its linked databases. */
export interface BackupSettingsSetParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Which automatic backups this computer keeps.
   */
  keep?: {
    last: number;
    daily?: number;
    weekly?: number;
    monthly?: number;
  } | null;
  /**
   * The destinations to copy every new backup to (ids); [] copies nowhere.
   */
  copy_to?: string[] | null;
  /**
   * Which automatic backups the destinations keep (by id; leave one out to keep its
   * rules).
   */
  copy_keep?: {
    /**
     * Which automatic backups to keep (manual ones are never deleted automatically). A
     * backup stays if any rule keeps it: the newest `last`, then the newest of each of the
     * last `daily` days, `weekly` weeks and `monthly` months.
     */
    [k: string]:
      | {
          last: number;
          daily?: number;
          weekly?: number;
          monthly?: number;
        }
      | undefined;
  } | null;
  /**
   * Whether backups hold dumps of the server's linked databases (on by default).
   */
  include_databases?: boolean | null;
}

/**
 * A server's backups at a glance: space used, the schedule's retention, and each
 * destination's copying.
 */
export interface BackupSettingsSetResult {
  /**
   * Space the backups take on this computer (shared data counted once).
   */
  local_bytes: number;
  /**
   * Free space on the disk that holds them.
   */
  local_free: number;
  /**
   * Which automatic backups are kept on this computer.
   */
  keep: {
    last: number;
    daily: number;
    weekly: number;
    monthly: number;
  };
  /**
   * The destinations this server's backups are copied to, with how that's going.
   */
  copies: {
    /**
     * The destination's id.
     */
    destination: string;
    name: string;
    kind: "folder" | "s3";
    /**
     * idle, copying, or failed.
     */
    state: "idle" | "copying" | "failed";
    /**
     * While copying: bytes sent of the total to send.
     */
    done: number;
    total: number;
    /**
     * Which backups it keeps.
     */
    keep: {
      last: number;
      daily: number;
      weekly: number;
      monthly: number;
    };
    /**
     * The last time everything was copied (RFC 3339).
     */
    last_copied: string | null;
    /**
     * Why the last copy failed.
     */
    error: string | null;
    /**
     * Space the server's backups take there, when known.
     */
    used_bytes: number | null;
  }[];
  /**
   * Automatic backups: every N hours (from the server's backup schedule); null is off.
   */
  every_hours: number | null;
  /**
   * When the next automatic backup is due (RFC 3339).
   */
  next: string | null;
  /**
   * Backups hold dumps of the server's linked databases.
   */
  include_databases: boolean;
}

/** Copy one backup to a destination now, in the background (backups_overview shows progress). */
export interface BackupCopyParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * The destination's id, from backup_destinations_list.
   */
  to: string;
}

export interface BackupCopyResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Give a backup a note, or remove it. */
export interface BackupLabelParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * The note; empty removes it.
   */
  label: string;
}

export interface BackupLabelResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Where backups can be copied: folders (external drives, NAS) and S3-compatible storage, with the servers using each. */
/**
 * No parameters.
 */
export interface BackupDestinationsListParams {}

/**
 * Items: A place backups are copied to. Shared by every server; each server picks which.
 */
export type BackupDestinationsListResult = {
  id: string;
  name: string;
  kind: "folder" | "s3";
  /**
   * Folder: its absolute path.
   */
  folder: string | null;
  /**
   * S3: where (the secret key is never sent back).
   */
  s3: {
    /**
     * "https://s3.us-east-1.amazonaws.com", "https://<account>.r2.cloudflarestorage.com"…
     */
    endpoint: string;
    region: string;
    bucket: string;
    /**
     * A folder inside the bucket ("raptr"); backups go under it.
     */
    prefix: string;
    access_key_id: string;
    /**
     * Path-style URLs (MinIO and some others need them).
     */
    path_style: boolean;
  } | null;
  /**
   * Backups are encrypted with a password before they leave this computer.
   */
  encrypted: boolean;
  /**
   * Servers that copy their backups here.
   */
  servers: string[];
}[];

/** Check a destination works (writes, reads and deletes a test file) before saving it, and list backups already there. It connects to the address given: ask the user first and pass confirm. */
/**
 * A destination to make, change or test.
 */
export interface BackupDestinationTestParams {
  /**
   * Leave out to make a new one.
   */
  id?: string | null;
  /**
   * What to call it ("External drive", "Backblaze").
   */
  name: string;
  /**
   * folder or s3.
   */
  kind: "folder" | "s3";
  /**
   * Folder: an absolute path.
   */
  folder?: string | null;
  /**
   * S3: where, and the keys to get in.
   */
  s3?: {
    /**
     * The service's URL: "https://s3.us-east-1.amazonaws.com",
     * "https://s3.us-west-004.backblazeb2.com", "https://<account>.r2.cloudflarestorage.com".
     */
    endpoint: string;
    /**
     * The region ("us-east-1"; "auto" for Cloudflare R2). Worked out from the endpoint
     * when left out.
     */
    region?: string | null;
    /**
     * The bucket's name.
     */
    bucket: string;
    /**
     * A folder inside the bucket for Raptr's backups ("raptr" by default).
     */
    prefix?: string | null;
    /**
     * The access key's id (AWS: access key ID; B2: keyID; R2: Access Key ID).
     */
    access_key_id: string;
    /**
     * Leave out when changing a destination to keep the saved one.
     */
    secret_access_key?: string | null;
    /**
     * Path-style URLs (MinIO and some others need them).
     */
    path_style?: boolean | null;
  } | null;
  /**
   * A password to encrypt backups with (new destinations only; it can't change
   * later). Without it, nobody can restore them: keep it safe.
   */
  password?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface BackupDestinationTestResult {
  /**
   * Whether Raptr could write, read and delete a test file there.
   */
  ok: boolean;
  /**
   * What happened, in a sentence (how to fix it, when it didn't work).
   */
  message: string;
  /**
   * Backups from this or another Raptr already there, by server id (to restore on a
   * new computer).
   */
  found: string[];
}

/** Add a destination, or change one (leave the S3 secret out to keep it). It's checked first. Backups can be copied there: ask the user first and pass confirm. */
/**
 * A destination to make, change or test.
 */
export interface BackupDestinationSaveParams {
  /**
   * Leave out to make a new one.
   */
  id?: string | null;
  /**
   * What to call it ("External drive", "Backblaze").
   */
  name: string;
  /**
   * folder or s3.
   */
  kind: "folder" | "s3";
  /**
   * Folder: an absolute path.
   */
  folder?: string | null;
  /**
   * S3: where, and the keys to get in.
   */
  s3?: {
    /**
     * The service's URL: "https://s3.us-east-1.amazonaws.com",
     * "https://s3.us-west-004.backblazeb2.com", "https://<account>.r2.cloudflarestorage.com".
     */
    endpoint: string;
    /**
     * The region ("us-east-1"; "auto" for Cloudflare R2). Worked out from the endpoint
     * when left out.
     */
    region?: string | null;
    /**
     * The bucket's name.
     */
    bucket: string;
    /**
     * A folder inside the bucket for Raptr's backups ("raptr" by default).
     */
    prefix?: string | null;
    /**
     * The access key's id (AWS: access key ID; B2: keyID; R2: Access Key ID).
     */
    access_key_id: string;
    /**
     * Leave out when changing a destination to keep the saved one.
     */
    secret_access_key?: string | null;
    /**
     * Path-style URLs (MinIO and some others need them).
     */
    path_style?: boolean | null;
  } | null;
  /**
   * A password to encrypt backups with (new destinations only; it can't change
   * later). Without it, nobody can restore them: keep it safe.
   */
  password?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

/**
 * A place backups are copied to. Shared by every server; each server picks which.
 */
export interface BackupDestinationSaveResult {
  id: string;
  name: string;
  kind: "folder" | "s3";
  /**
   * Folder: its absolute path.
   */
  folder: string | null;
  /**
   * S3: where (the secret key is never sent back).
   */
  s3: {
    /**
     * "https://s3.us-east-1.amazonaws.com", "https://<account>.r2.cloudflarestorage.com"…
     */
    endpoint: string;
    region: string;
    bucket: string;
    /**
     * A folder inside the bucket ("raptr"); backups go under it.
     */
    prefix: string;
    access_key_id: string;
    /**
     * Path-style URLs (MinIO and some others need them).
     */
    path_style: boolean;
  } | null;
  /**
   * Backups are encrypted with a password before they leave this computer.
   */
  encrypted: boolean;
  /**
   * Servers that copy their backups here.
   */
  servers: string[];
}

/** Remove a destination, optionally deleting the backups stored there. Destructive: ask the user first. */
export interface BackupDestinationDeleteParams {
  /**
   * The destination's id.
   */
  id: string;
  /**
   * Also delete every backup stored there.
   */
  delete_backups?: boolean;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface BackupDestinationDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock, and Steam games' builds), and whether a newer game version exists (reported only: changing version is the user's call). Cached for a few hours unless force is true. */
export interface UpdateCheckParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Ask the provider now instead of using the last answer.
   */
  force?: boolean;
}

export interface UpdateCheckResult {
  id: string;
  /**
   * The installed build, when the server has builds.
   */
  build: string | null;
  /**
   * A newer build of the same game version (update_server installs it).
   */
  new_build: string | null;
  /**
   * A newer game version: the user's call, never installed by update_server.
   */
  new_version: string | null;
  /**
   * A Steam game: an update backs up its saves and settings, but if the new build
   * doesn't run, Steam can't put the older one back.
   */
  steam: boolean;
  next: string;
}

/** Safely update the server to the newest build of its game version: warns players and stops it, backs up, installs, starts it and watches it for a minute, rolling back to the backup automatically if it doesn't run. Not destructive, so no confirm. Returns at once; follow with console_tail and server_status. */
export interface UpdateServerParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface UpdateServerResult {
  id: string;
  updating: boolean;
  from?: string | null;
  to?: string | null;
  message?: string | null;
  next?: string | null;
}

/** Raptr's app settings and data folder. */
/**
 * No parameters.
 */
export interface SettingsGetParams {}

export interface SettingsGetResult {
  data_dir: string;
  /**
   * The app's settings (the webhook address is hidden).
   */
  settings: {
    [k: string]: unknown | undefined;
  };
}

/** Where servers, their backups and the trash are kept, how much they take, and a move under way. */
/**
 * No parameters.
 */
export interface StorageGetParams {}

/**
 * Where servers are kept (Settings → Storage).
 */
export interface StorageGetResult {
  /**
   * Raptr's data folder: settings, keys, secrets and logs (and servers, unless they're
   * kept elsewhere).
   */
  data_dir: string;
  /**
   * Where servers, their backups and the trash are.
   */
  servers_dir: string;
  /**
   * servers_dir is a folder the person picked, not the data folder.
   */
  custom: boolean;
  /**
   * How much servers, their backups and the trash take, in bytes (not while moving).
   */
  size_bytes: number | null;
  /**
   * Free space on servers_dir's disk, in bytes, when it's known.
   */
  free_bytes: number | null;
  /**
   * The move under way, or the last one.
   */
  moving: {
    /**
     * Where to.
     */
    to: string;
    phase: ("switching" | "done" | "failed") | "stopping" | "copying" | "cleaning";
    done_bytes: number;
    total_bytes: number;
    /**
     * Why it failed (nothing was moved then).
     */
    error: string | null;
  } | null;
}

/** Move servers, their backups and the trash to an empty folder (an external drive), or back into the data folder: stops running servers, copies and checks everything, switches, removes the old copy and starts them again. Returns at once; follow with storage_get. */
/**
 * Move servers, their backups and the trash to another folder.
 */
export interface StorageMoveParams {
  /**
   * An empty folder on this computer (an external drive, say), by its full path; ""
   * moves them back into the data folder.
   */
  to: string;
}

/**
 * Where servers are kept (Settings → Storage).
 */
export interface StorageMoveResult {
  /**
   * Raptr's data folder: settings, keys, secrets and logs (and servers, unless they're
   * kept elsewhere).
   */
  data_dir: string;
  /**
   * Where servers, their backups and the trash are.
   */
  servers_dir: string;
  /**
   * servers_dir is a folder the person picked, not the data folder.
   */
  custom: boolean;
  /**
   * How much servers, their backups and the trash take, in bytes (not while moving).
   */
  size_bytes: number | null;
  /**
   * Free space on servers_dir's disk, in bytes, when it's known.
   */
  free_bytes: number | null;
  /**
   * The move under way, or the last one.
   */
  moving: {
    /**
     * Where to.
     */
    to: string;
    phase: ("switching" | "done" | "failed") | "stopping" | "copying" | "cleaning";
    done_bytes: number;
    total_bytes: number;
    /**
     * Why it failed (nothing was moved then).
     */
    error: string | null;
  } | null;
}

/** Open the data folder, or where servers are kept, in the file manager. */
export interface StorageOpenParams {
  /**
   * Which folder to open.
   */
  folder: "data" | "servers";
}

export interface StorageOpenResult {
  /**
   * What was opened ("Claude Code in Terminal").
   */
  opened: string;
}

/** What removing Raptr from this computer takes away: the service, opening at login, Raptr in AI tools, the raptr command, the Raptr Cloud link and sign-in, and (only if asked) the data folder, the servers folder and Raptr's containers. */
/**
 * No parameters.
 */
export interface UninstallPlanParams {}

/**
 * What removing Raptr from this computer takes away (Settings → About).
 */
export interface UninstallPlanResult {
  /**
   * Removed either way.
   *
   * Items: One thing Raptr put on this computer.
   */
  remove: {
    kind:
      | "servers"
      | "cloud"
      | "device"
      | "service"
      | "login_item"
      | "ai_tool"
      | "command"
      | "app_data"
      | "data_folder"
      | "servers_folder"
      | "containers";
    /**
     * What it is, in a few words.
     */
    what: string;
    /**
     * Its file or folder, when it has one.
     */
    path: string | null;
    /**
     * A folder's size, in bytes.
     */
    bytes: number | null;
  }[];
  /**
   * Removed only with delete_data: servers, backups, settings, databases.
   *
   * Items: One thing Raptr put on this computer.
   */
  data: {
    kind:
      | "servers"
      | "cloud"
      | "device"
      | "service"
      | "login_item"
      | "ai_tool"
      | "command"
      | "app_data"
      | "data_folder"
      | "servers_folder"
      | "containers";
    /**
     * What it is, in a few words.
     */
    what: string;
    /**
     * Its file or folder, when it has one.
     */
    path: string | null;
    /**
     * A folder's size, in bytes.
     */
    bytes: number | null;
  }[];
  /**
   * What the data folder and the servers folder take on disk, in bytes.
   */
  data_bytes: number;
  /**
   * How to delete the app itself afterwards, on this computer.
   */
  app: string;
}

/** Remove Raptr from this computer: stops the servers, unlinks from Raptr Cloud and takes away what uninstall_plan lists. The data stays unless delete_data is true. The app quits afterwards; the person deletes the app itself. */
/**
 * Remove Raptr from this computer.
 */
export interface UninstallParams {
  /**
   * Also delete the data folder, the servers folder (servers, backups, settings) and
   * Raptr's database containers and volumes. Off: they stay.
   */
  delete_data?: boolean;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

/**
 * What removing Raptr did.
 */
export interface UninstallResult {
  /**
   * Each thing done, in order.
   */
  steps: {
    what: string;
    ok: boolean;
    /**
     * Why it didn't work.
     */
    error: string | null;
  }[];
  /**
   * Folders left in place (the data, unless it was deleted).
   */
  kept: string[];
  /**
   * What's left to do by hand.
   */
  notes: string[];
  /**
   * How to delete the app itself.
   */
  app: string;
}

/** A Minecraft server's players: who's online, whether the whitelist is on, and the whitelist, operators and bans (Bedrock: the allowlist). */
export interface PlayersListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Who's on and who's on each list, as `players_list` returns it.
 */
export interface PlayersListResult {
  edition: "java" | "bedrock";
  running: boolean;
  /**
   * Who's on now (empty when stopped). May be partial when the server only shares
   * a sample; `online_count` is the real count.
   */
  online: string[];
  online_count: number;
  max: number;
  whitelist_on: boolean;
  /**
   * Items: One entry in the whitelist, ops or bans.
   */
  whitelist: {
    name: string;
    uuid?: string | null;
    /**
     * Bans: why.
     */
    reason?: string | null;
    /**
     * Ops: the permission level (1–4).
     */
    level?: number | null;
  }[];
  /**
   * Java only.
   *
   * Items: One entry in the whitelist, ops or bans.
   */
  ops: {
    name: string;
    uuid?: string | null;
    /**
     * Bans: why.
     */
    reason?: string | null;
    /**
     * Ops: the permission level (1–4).
     */
    level?: number | null;
  }[];
  /**
   * Java only.
   *
   * Items: One entry in the whitelist, ops or bans.
   */
  banned: {
    name: string;
    uuid?: string | null;
    /**
     * Bans: why.
     */
    reason?: string | null;
    /**
     * Ops: the permission level (1–4).
     */
    level?: number | null;
  }[];
}

/** Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). Uses console commands while the server runs and edits its files while it's stopped. Returns outcome (done, unchanged, failed, sent) and the server's message. Bedrock: allowlist and kick only. op and deop need confirm: ask the user first. */
export interface PlayerActionParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * kick, ban, unban, op, deop, whitelist_add, whitelist_remove, whitelist_on or
   * whitelist_off.
   */
  action:
    "kick" | "ban" | "unban" | "op" | "deop" | "whitelist_add" | "whitelist_remove" | "whitelist_on" | "whitelist_off";
  /**
   * The player's name (not needed for whitelist_on/off).
   */
  player?: string | null;
  /**
   * For kick and ban.
   */
  reason?: string | null;
  /**
   * Needed from AI tools for op and deop. Ask the user first.
   */
  confirm?: boolean;
}

export interface PlayerActionResult {
  /**
   * What came of a command.
   */
  outcome: ("done" | "failed") | "unchanged" | "sent";
  /**
   * What the server said, or what Raptr did, in words.
   */
  message: string;
}

/** A Minecraft server's worlds (folders with level.dat): name, folders, size, last played, which one is active, and the seed set for new worlds. */
export interface WorldsListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * The worlds in a server's folder, as `worlds_list` returns them.
 */
export interface WorldsListResult {
  edition: "java" | "bedrock";
  /**
   * The world the server plays (`level-name`), even before it exists.
   */
  active: string;
  /**
   * `level-seed`: the seed the next new world is made with (empty: random).
   */
  seed: string;
  running: boolean;
  worlds: {
    name: string;
    /**
     * Its folders, relative to the server folder (the world first).
     */
    folders: string[];
    /**
     * The world the server plays (`level-name`).
     */
    active: boolean;
    /**
     * All its folders, in bytes.
     */
    size: number;
    /**
     * When it was last saved (`level.dat` changes at every save).
     */
    last_played: string | null;
  }[];
}

/** Make another world the one a stopped Minecraft server plays (sets level-name). Takes effect at the next start. */
export interface WorldSwitchParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The world's name, from worlds_list.
   */
  world: string;
}

export interface WorldSwitchResult {
  active: string;
  note: string;
}

/** Back up a stopped Minecraft server, then delete a world so a new one is made at the next start. Destructive: ask the user first. */
export interface WorldResetParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The world's name; defaults to the active one.
   */
  world?: string | null;
  /**
   * A seed for the new world (empty for random).
   */
  seed?: string | null;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface WorldResetResult {
  /**
   * The world that was deleted.
   */
  reset: string;
  note: string;
}

/** Receive the engine's events on this connection from now on (state changes, console lines, stats, players, jobs, backups, diagnoses), as JSON-RPC notifications named "event". Console lines and stats may be dropped when the client falls behind (a "lagged" event says so); nothing else is. */
export interface SubscribeParams {
  /**
   * Only these servers' events (all servers when left out). Events about the list of
   * servers always come.
   */
  servers?: string[] | null;
  /**
   * Console lines (default true).
   */
  console?: boolean;
  /**
   * CPU, memory and player counts, and database hosts' numbers (default true).
   */
  stats?: boolean;
}

export interface SubscribeResult {
  subscribed: boolean;
  /**
   * Events arrive as `{"jsonrpc": "2.0", "method": "event", "params": <event>}`.
   */
  method: string;
}

/** Stop receiving events on this connection (subscribe again to start). */
/**
 * No parameters.
 */
export interface UnsubscribeParams {}

export interface UnsubscribeResult {
  subscribed: boolean;
  /**
   * Events arrive as `{"jsonrpc": "2.0", "method": "event", "params": <event>}`.
   */
  method: string;
}

/** Set the seed (level-seed) for worlds made from now on; existing worlds don't change. Empty for random. */
export interface WorldSeedParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The seed.
   */
  seed: string;
}

export interface WorldSeedResult {
  seed: string;
  note: string;
}

/** A server's settings: name, its egg's settings (memory, ports, game options) with their values, autostart, restart after a crash, UPnP, stop when empty, automatic updates and backups, Java version and MOTD (Minecraft). */
export interface ServerSettingsParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface ServerSettingsResult {
  id: string;
  name: string;
  /**
   * The egg's settings (memory, ports, game options…) with their values.
   *
   * Items: One of the server's settings (a variable of its egg) and its value now.
   */
  values: {
    key: string;
    label: string;
    default: string;
    help: string | null;
    /**
     * The values it takes, when it's a choice (`true`/`false` or `1`/`0`: a switch).
     */
    options?: string[];
    required?: boolean;
    /**
     * "text", "number" or "port".
     */
    kind: string;
    /**
     * Shown under Advanced: most people never change it.
     */
    advanced?: boolean;
    min?: number | null;
    max?: number | null;
    /**
     * The value it has now.
     */
    value: string;
  }[];
  /**
   * Start it whenever Raptr opens.
   */
  autostart: boolean;
  /**
   * Restart it when it crashes (up to 3 times in 10 minutes).
   */
  auto_restart: boolean;
  /**
   * Forward its ports on the router (UPnP) while it runs.
   */
  upnp: boolean;
  /**
   * Stop it after this many minutes with nobody playing; null is off.
   */
  stop_when_empty_minutes: number | null;
  /**
   * Whether Raptr can count its players (needed for stop_when_empty_minutes).
   */
  counts_players: boolean;
  /**
   * Install new builds of its version nightly, safely.
   */
  auto_update: boolean;
  /**
   * Back up automatically every N hours, from its enabled backup schedules (as
   * backups_overview's every_hours); null is off.
   */
  backup_every_hours: number | null;
  /**
   * How many automatic backups to keep.
   */
  backups_keep: number;
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * Where a server runs.
   */
  runtime: "native" | "container";
  /**
   * The ways this server's egg can run here.
   *
   * Items: Where a server runs.
   */
  runtimes: ("native" | "container")[];
  /**
   * The Java version it runs on (Java servers only).
   */
  java: number | null;
  /**
   * Java versions to pick from (Java servers only).
   */
  java_choices?: number[];
  /**
   * The message in the server list (Minecraft only).
   */
  motd: string | null;
  /**
   * The game version.
   */
  version: string;
  /**
   * Whether the version can change (the egg lists versions).
   */
  has_versions: boolean;
  /**
   * How much memory to give it, for servers with a MEMORY setting.
   */
  memory: {
    /**
     * What Raptr suggests, in MB: what the game needs, within half this computer's memory.
     */
    recommended_mb: number;
    /**
     * This computer's memory, in MB.
     */
    total_mb: number;
    /**
     * What the other running servers are set to use, in MB.
     */
    others_mb: number;
  } | null;
}

/** Change a server's settings: pass only what changes. Egg settings (values) need the server stopped and apply on its next start; the toggles apply at once. */
/**
 * Change any of a server's settings; leave out what stays.
 */
export interface ServerSettingsSetParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A new name.
   */
  name?: string | null;
  /**
   * Egg settings by key (from server_settings). The server must be stopped; they apply
   * on the next start.
   */
  values?: {
    [k: string]: string | undefined;
  } | null;
  /**
   * Start it whenever Raptr opens.
   */
  autostart?: boolean | null;
  /**
   * Restart it when it crashes.
   */
  auto_restart?: boolean | null;
  /**
   * Forward its ports on the router (UPnP) while it runs.
   */
  upnp?: boolean | null;
  /**
   * Minutes with nobody playing before it stops; 0 turns it off.
   */
  stop_when_empty_minutes?: number | null;
  /**
   * Install new builds of its version nightly, safely.
   */
  auto_update?: boolean | null;
  /**
   * Hours between automatic backups (1 to 24): makes or changes its one "Automatic
   * backup" schedule; 0 removes it.
   */
  backup_every_hours?: number | null;
  /**
   * How many automatic backups to keep.
   */
  backups_keep?: number | null;
  /**
   * A sidebar group; "" takes it out of its group.
   */
  group?: string | null;
  /**
   * The Java version to run on (Java servers only; from java_choices).
   */
  java?: number | null;
  /**
   * The message in the server list (Minecraft only).
   */
  motd?: string | null;
  /**
   * The person's own domain people join with ("play.example.com"); "" clears it.
   */
  domain?: string | null;
  /**
   * Protect it: kill, delete, restore and version changes only for owners and admins,
   * and a reason for power actions through Raptr Cloud. Needs the admin permission.
   */
  protected?: boolean | null;
}

export interface ServerSettingsSetResult {
  id: string;
  name: string;
  /**
   * The egg's settings (memory, ports, game options…) with their values.
   *
   * Items: One of the server's settings (a variable of its egg) and its value now.
   */
  values: {
    key: string;
    label: string;
    default: string;
    help: string | null;
    /**
     * The values it takes, when it's a choice (`true`/`false` or `1`/`0`: a switch).
     */
    options?: string[];
    required?: boolean;
    /**
     * "text", "number" or "port".
     */
    kind: string;
    /**
     * Shown under Advanced: most people never change it.
     */
    advanced?: boolean;
    min?: number | null;
    max?: number | null;
    /**
     * The value it has now.
     */
    value: string;
  }[];
  /**
   * Start it whenever Raptr opens.
   */
  autostart: boolean;
  /**
   * Restart it when it crashes (up to 3 times in 10 minutes).
   */
  auto_restart: boolean;
  /**
   * Forward its ports on the router (UPnP) while it runs.
   */
  upnp: boolean;
  /**
   * Stop it after this many minutes with nobody playing; null is off.
   */
  stop_when_empty_minutes: number | null;
  /**
   * Whether Raptr can count its players (needed for stop_when_empty_minutes).
   */
  counts_players: boolean;
  /**
   * Install new builds of its version nightly, safely.
   */
  auto_update: boolean;
  /**
   * Back up automatically every N hours, from its enabled backup schedules (as
   * backups_overview's every_hours); null is off.
   */
  backup_every_hours: number | null;
  /**
   * How many automatic backups to keep.
   */
  backups_keep: number;
  group: string | null;
  /**
   * Kill, delete, restore and version changes are for owners and admins only, and
   * power actions through Raptr Cloud need a reason.
   */
  protected: boolean;
  /**
   * Where a server runs.
   */
  runtime: "native" | "container";
  /**
   * The ways this server's egg can run here.
   *
   * Items: Where a server runs.
   */
  runtimes: ("native" | "container")[];
  /**
   * The Java version it runs on (Java servers only).
   */
  java: number | null;
  /**
   * Java versions to pick from (Java servers only).
   */
  java_choices?: number[];
  /**
   * The message in the server list (Minecraft only).
   */
  motd: string | null;
  /**
   * The game version.
   */
  version: string;
  /**
   * Whether the version can change (the egg lists versions).
   */
  has_versions: boolean;
  /**
   * How much memory to give it, for servers with a MEMORY setting.
   */
  memory: {
    /**
     * What Raptr suggests, in MB: what the game needs, within half this computer's memory.
     */
    recommended_mb: number;
    /**
     * This computer's memory, in MB.
     */
    total_mb: number;
    /**
     * What the other running servers are set to use, in MB.
     */
    others_mb: number;
  } | null;
}

/** Move a stopped server to another game version (from versions): it's backed up first, then reinstalled. Going back to an older version can break worlds; tell the user. */
export interface ChangeVersionParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The version to move to, from versions. The server must be stopped; it's backed up
   * first.
   */
  version: string;
}

export interface ChangeVersionResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Run a stopped server's install again (downloads its files again, and a Steam game has every file checked; worlds and settings stay). */
export interface ReinstallParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface ReinstallResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** How much space a server's folder takes and how much is free on its disk, in bytes. */
export interface DiskUsageParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface DiskUsageResult {
  /**
   * Bytes the server's folder takes.
   */
  used: number;
  /**
   * Bytes free on its disk.
   */
  free: number;
}

/** Make an empty file, or a folder, in a server's files. */
export interface FileCreateParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder to make it in ("" for the server's folder).
   */
  dir?: string;
  /**
   * The new file's or folder's name.
   */
  name: string;
  /**
   * Make a folder instead of an empty file.
   */
  folder?: boolean;
}

export interface FileCreateResult {
  /**
   * The path it has now, relative to the server's folder.
   */
  path: string;
}

/** Rename a file or folder in a server's files. */
export interface FileRenameParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file or folder.
   */
  path: string;
  /**
   * Its new name (a name, not a path).
   */
  name: string;
}

export interface FileRenameResult {
  /**
   * The path it has now, relative to the server's folder.
   */
  path: string;
}

/** Move files or folders into another folder of the same server. */
export interface FilesMoveParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The files or folders to move.
   */
  paths: string[];
  /**
   * The folder to move them into ("" for the server's folder).
   */
  to: string;
}

export interface FilesMoveResult {
  count: number;
}

/** Copy a file or folder beside itself ("name copy.ext"). */
export interface FileDuplicateParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A file or folder, relative to the server's folder.
   */
  path: string;
}

export interface FileDuplicateResult {
  /**
   * The path it has now, relative to the server's folder.
   */
  path: string;
}

/** Pack files or folders of one folder into a .zip or .tar.gz beside them. */
export interface FilesCompressParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder they're in.
   */
  dir?: string;
  /**
   * Names in that folder.
   */
  names: string[];
  /**
   * zip (default) or tar_gz.
   */
  format?: "zip" | "tar_gz";
  /**
   * The archive's name, without its extension.
   */
  name?: string | null;
}

export interface FilesCompressResult {
  /**
   * The path it has now, relative to the server's folder.
   */
  path: string;
}

/** Unpack a .zip, .tar.gz or .tar in its folder. Returns how many entries came out. */
export interface FileExtractParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A file or folder, relative to the server's folder.
   */
  path: string;
}

export interface FileExtractResult {
  count: number;
}

/** Copy files or folders from this computer (absolute paths) into a server's folder. */
export interface FilesImportParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder to copy them into.
   */
  dir?: string;
  /**
   * Files or folders on this computer (absolute paths).
   */
  sources: string[];
}

export interface FilesImportResult {
  paths: string[];
}

/** Copy files or folders out of a server's folder into a folder on this computer (absolute path), never replacing anything there. Returns the absolute paths written. */
export interface FilesExportParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The files or folders to copy out, relative to the server's folder.
   */
  paths: string[];
  /**
   * A folder on this computer (absolute path). Nothing there is replaced: a taken
   * name gets "(2)".
   */
  to: string;
}

export interface FilesExportResult {
  paths: string[];
}

/** Save a whole server, settings and all, as one .zip that import_server takes on another computer (Export server). Runs in the background: follow its job with transfers_list (done and total in bytes); once done, its path says where the .zip is. A running Minecraft server keeps running with saving paused while it's copied; any other must be stopped first. Caches Minecraft rebuilds by itself are left out. */
export interface ServerExportParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Where to save the .zip on the machine (an AI tool: always pass it). Leave it out
   * to keep it in Raptr's staging folder for a day and download it with
   * export_download (the app does, for a machine elsewhere).
   */
  path?: string | null;
}

export interface ServerExportResult {
  /**
   * Follow it with transfers_list; stop it with transfer_cancel.
   */
  job: number;
}

/** Read part of a finished export kept in Raptr's staging folder (server_export without a path), up to 1 MiB as base64, to download it in pieces. Exports are kept for a day. */
export interface ExportDownloadParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The finished export's path, from transfers_list.
   */
  export: string;
  /**
   * Where to start reading, in bytes (default 0).
   */
  offset?: number;
  /**
   * How many bytes to read (default and most: 1 MiB).
   */
  length?: number | null;
}

export interface ExportDownloadResult {
  /**
   * The bytes read, base64.
   */
  data: string;
  /**
   * The whole file's size in bytes.
   */
  size: number;
  /**
   * Whether this chunk reaches the end of the file.
   */
  eof: boolean;
}

/** Start downloading a file from a public http(s) address into a server's folder (up to 10 GB). Returns a job: follow it with transfers_list. A plugin or mod runs on this computer: ask the user first and pass confirm. */
export interface FilesPullParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder to download into ("" for the server's folder).
   */
  dir?: string;
  /**
   * A public http(s) address.
   */
  url: string;
  /**
   * The file's name; the address's last part if left out.
   */
  name?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface FilesPullResult {
  /**
   * Follow it with transfers_list; stop it with transfer_cancel.
   */
  job: number;
}

/** A server's downloads, SFTP imports and exports, newest first: how far each has got, and how it ended (finished ones stay listed for 10 minutes). */
export interface TransfersListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Items: One transfer and how far it's got.
 */
export type TransfersListResult = {
  /**
   * Pass it to transfer_cancel.
   */
  job: number;
  /**
   * The server it copies into.
   */
  id: string;
  kind: "link" | "sftp" | "export";
  /**
   * Where it comes from: the address, or user@host:path.
   */
  label: string;
  /**
   * The folder it copies into, relative to the server's folder.
   */
  dir: string;
  /**
   * Bytes copied so far.
   */
  done: number;
  /**
   * Bytes in all, when known.
   */
  total: number | null;
  /**
   * Files copied so far (SFTP).
   */
  files: number | null;
  /**
   * The file being copied now (for links, the name it gets).
   */
  current: string | null;
  state: "running" | "done" | "failed" | "cancelled";
  /**
   * Why it failed.
   */
  error: string | null;
  /**
   * The new file's path, relative to the server's folder (links).
   */
  path: string | null;
  /**
   * Files already there and left alone (SFTP).
   */
  skipped: number | null;
}[];

/** Stop a running download, SFTP import or export. What it had copied of the file in progress is removed. */
export interface TransferCancelParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The transfer, from transfers_list.
   */
  job: number;
}

export interface TransferCancelResult {
  /**
   * False if it wasn't running.
   */
  cancelled: boolean;
}

/** Connect to an SFTP server without signing in and return its key's fingerprint, for the person to check before importing. */
export interface SftpHostKeyParams {
  /**
   * The SFTP server's host name or address.
   */
  host: string;
  /**
   * Its port (22 if left out).
   */
  port?: number | null;
}

export interface SftpHostKeyResult {
  /**
   * "ssh-ed25519", "rsa-sha2-512", …
   */
  algorithm: string;
  /**
   * "SHA256:…", as ssh shows it. Show it to the person, then pass it to
   * files_sftp_import.
   */
  fingerprint: string;
}

/** Start copying a file or folder from an SFTP server into a server's folder, never replacing files already there. The server's key must match the accepted fingerprint. Returns a job: follow it with transfers_list. */
export interface FilesSftpImportParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The folder to copy into ("" for the server's folder).
   */
  dir?: string;
  /**
   * The SFTP server's host name or address.
   */
  host: string;
  /**
   * Its port (22 if left out).
   */
  port?: number | null;
  /**
   * The user name to sign in as.
   */
  user: string;
  /**
   * The password (or pass private_key).
   */
  password?: string | null;
  /**
   * A private key (OpenSSH or PuTTY format), instead of a password.
   */
  private_key?: string | null;
  /**
   * The private key's passphrase, if it has one.
   */
  passphrase?: string | null;
  /**
   * The file or folder to copy, on the SFTP server.
   */
  remote_path: string;
  /**
   * The fingerprint from sftp_host_key the person accepted. The import stops if the
   * server's key doesn't match it.
   */
  fingerprint: string;
}

export interface FilesSftpImportResult {
  /**
   * Follow it with transfers_list; stop it with transfer_cancel.
   */
  job: number;
}

/** What's in a server's trash (deleted files, kept 7 days). */
export interface TrashListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export type TrashListResult = {
  /**
   * Pass it to trash_restore or trash_purge.
   */
  entry: string;
  /**
   * Where it was.
   */
  path: string;
  is_dir: boolean;
  size: number;
  deleted: string;
  /**
   * "goes in 5 days".
   */
  expires: string;
}[];

/** Put something from a server's trash back where it was. */
export interface TrashRestoreParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * From trash_list.
   */
  entry: string;
}

export interface TrashRestoreResult {
  /**
   * The path it has now, relative to the server's folder.
   */
  path: string;
}

/** Delete something from a server's trash for good. Destructive: ask the user first. */
export interface TrashPurgeParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * From trash_list.
   */
  entry: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface TrashPurgeResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Delete everything in a server's trash for good. Destructive: ask the user first. */
export interface TrashEmptyParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface TrashEmptyResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Open a server's folder or file in the preferred editor, a terminal there, or the file manager. */
export interface OpenPathParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A file or folder in it; "" is the server's folder.
   */
  path?: string;
  /**
   * What opens a server's folder or file.
   */
  with: "editor" | "terminal" | "reveal";
}

export interface OpenPathResult {
  /**
   * What was opened ("Claude Code in Terminal").
   */
  opened: string;
}

/** Delete one of a server's backups: everywhere, or only from some places (this computer, destinations). Destructive: ask the user first. */
export interface BackupDeleteParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The backup's name, from backups_list.
   */
  name: string;
  /**
   * Where to delete it from ("local" and/or destination ids); everywhere by default.
   */
  from?: string[] | null;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface BackupDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Update an installed add-on to its newest version for the server's game version. */
export interface AddonUpdateParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack; needed only when the server takes several.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * The add-on's file, from addons_list.
   */
  file: string;
}

export interface AddonUpdateResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Turn an installed add-on on or off (it stays installed). Applies at the next start. */
export interface AddonSetEnabledParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack; needed only when the server takes several.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * The add-on's file, from addons_list.
   */
  file: string;
  /**
   * On or off.
   */
  enabled: boolean;
}

export interface AddonSetEnabledResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Remove an installed add-on. Destructive: ask the user first. */
export interface AddonRemoveParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * plugin, mod or datapack; needed only when the server takes several.
   */
  kind?: "plugin" | "mod" | "datapack" | null;
  /**
   * The add-on's file, from addons_list.
   */
  file: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface AddonRemoveResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** A server's schedules: when each runs (a time, every few minutes, monthly, once, cron, or on start, crash or when empty), its steps (command, wait, warn, wait for empty, backup, restart, stop, start, update), whether it's on, when it runs next and how its last run went. */
export interface SchedulesListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Items: A schedule as written: pass one to schedule_save.
 */
export type SchedulesListResult = {
  /**
   * Leave out to add a new one; pass an existing id to change it.
   */
  id?: string | null;
  /**
   * What it's called ("Nightly restart").
   */
  name: string;
  enabled: boolean;
  /**
   * Skip a run while the server isn't running (unless a step starts it).
   */
  only_when_running: boolean;
  /**
   * Who has to be online for a run to go ahead (default: anyone).
   */
  players: "any" | "none" | "some";
  /**
   * When it runs.
   */
  when:
    | {
        type: "daily";
        time: string;
        /**
         * Items: A day of the week.
         */
        days: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[];
        /**
         * More times on the same days ("HH:MM").
         */
        more_times?: string[];
      }
    | {
        type: "every";
        minutes: number;
        /**
         * Start of the window ("HH:MM"); runs are counted from it.
         */
        from?: string | null;
        /**
         * End of the window ("HH:MM"), included.
         */
        until?: string | null;
        /**
         * Only on these days. Every day when left out.
         */
        days?: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[] | null;
      }
    | {
        type: "monthly";
        day: number;
        time: string;
      }
    | {
        type: "once";
        at: string;
      }
    | {
        type: "cron";
        expr: string;
      }
    | {
        type: "started";
      }
    | {
        type: "crashed";
      }
    | {
        type: "empty";
        minutes: number;
      };
  /**
   * What it does, in order.
   *
   * Items: One thing a schedule does, in order.
   */
  steps: (
    | {
        type: "command";
        text: string;
      }
    | {
        type: "say";
        text: string;
      }
    | {
        type: "wait";
        seconds: number;
      }
    | {
        type: "warn";
        minutes: number;
        /**
         * What's coming, as the start of a sentence: "The server restarts".
         */
        about: string;
      }
    | {
        type: "wait_for_empty";
        max_minutes: number;
      }
    | {
        type: "backup";
      }
    | {
        type: "restart";
      }
    | {
        type: "stop";
      }
    | {
        type: "start";
      }
    | {
        type: "update_server";
      }
  )[];
  /**
   * "Every day at 4:00 AM · next at 4:00 AM".
   */
  status: string;
  /**
   * The steps in one line: "say … → wait 4m → backup → restart".
   */
  summary: string;
  /**
   * When it runs next, if it does.
   */
  next_run: string | null;
  last_run: string | null;
  /**
   * Whether the last run finished; false when a step failed. None before the first.
   */
  last_ok: boolean | null;
  /**
   * How the last run ended: "Done" or why it stopped.
   */
  last_message: string | null;
  /**
   * Its runs in the next 7 days, soonest first (at most 300). Empty for event triggers.
   */
  upcoming: string[];
  /**
   * Running right now.
   */
  running: boolean;
}[];

/** Ready-made schedules for a server (nightly restart with a warning, backups every few hours, updates overnight, backup when everyone leaves…) to pass to schedule_save, and whether its game can announce and count players. */
export interface ScheduleTemplatesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Ready-made schedules, and what this server's game allows.
 */
export interface ScheduleTemplatesResult {
  /**
   * Items: A ready-made schedule to start from.
   */
  templates: {
    /**
     * A stable name for it ("nightly_restart").
     */
    key: string;
    /**
     * "Restart every night".
     */
    title: string;
    /**
     * One sentence on what it does.
     */
    description: string;
    /**
     * The schedule to pass to schedule_save, changed as you like.
     */
    schedule: {
      /**
       * Leave out to add a new one; pass an existing id to change it.
       */
      id?: string | null;
      /**
       * What it's called ("Nightly restart").
       */
      name: string;
      enabled: boolean;
      /**
       * Skip a run while the server isn't running (unless a step starts it).
       */
      only_when_running: boolean;
      /**
       * Who has to be online for a run to go ahead (default: anyone).
       */
      players: "any" | "none" | "some";
      /**
       * When it runs.
       */
      when:
        | {
            type: "daily";
            time: string;
            /**
             * Items: A day of the week.
             */
            days: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[];
            /**
             * More times on the same days ("HH:MM").
             */
            more_times?: string[];
          }
        | {
            type: "every";
            minutes: number;
            /**
             * Start of the window ("HH:MM"); runs are counted from it.
             */
            from?: string | null;
            /**
             * End of the window ("HH:MM"), included.
             */
            until?: string | null;
            /**
             * Only on these days. Every day when left out.
             */
            days?: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[] | null;
          }
        | {
            type: "monthly";
            day: number;
            time: string;
          }
        | {
            type: "once";
            at: string;
          }
        | {
            type: "cron";
            expr: string;
          }
        | {
            type: "started";
          }
        | {
            type: "crashed";
          }
        | {
            type: "empty";
            minutes: number;
          };
      /**
       * What it does, in order.
       *
       * Items: One thing a schedule does, in order.
       */
      steps: (
        | {
            type: "command";
            text: string;
          }
        | {
            type: "say";
            text: string;
          }
        | {
            type: "wait";
            seconds: number;
          }
        | {
            type: "warn";
            minutes: number;
            /**
             * What's coming, as the start of a sentence: "The server restarts".
             */
            about: string;
          }
        | {
            type: "wait_for_empty";
            max_minutes: number;
          }
        | {
            type: "backup";
          }
        | {
            type: "restart";
          }
        | {
            type: "stop";
          }
        | {
            type: "start";
          }
        | {
            type: "update_server";
          }
      )[];
    };
  }[];
  /**
   * The game can announce to players, so warn steps work.
   */
  can_announce: boolean;
  /**
   * Raptr can count the players, so player conditions, wait_for_empty and the empty
   * trigger work.
   */
  counts_players: boolean;
}

/** What a schedule's timing means in words and its next runs, before saving it. */
export interface SchedulePreviewParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The timing to look at.
   */
  when:
    | {
        type: "daily";
        time: string;
        /**
         * Items: A day of the week.
         */
        days: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[];
        /**
         * More times on the same days ("HH:MM").
         */
        more_times?: string[];
      }
    | {
        type: "every";
        minutes: number;
        /**
         * Start of the window ("HH:MM"); runs are counted from it.
         */
        from?: string | null;
        /**
         * End of the window ("HH:MM"), included.
         */
        until?: string | null;
        /**
         * Only on these days. Every day when left out.
         */
        days?: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[] | null;
      }
    | {
        type: "monthly";
        day: number;
        time: string;
      }
    | {
        type: "once";
        at: string;
      }
    | {
        type: "cron";
        expr: string;
      }
    | {
        type: "started";
      }
    | {
        type: "crashed";
      }
    | {
        type: "empty";
        minutes: number;
      };
}

/**
 * What a timing means, before saving it.
 */
export interface SchedulePreviewResult {
  /**
   * In plain words: "Weekdays at 4:00 AM", "When the server starts".
   */
  describe: string;
  /**
   * Its next 5 runs, soonest first. Empty for event triggers or when it never runs.
   */
  upcoming: string[];
  /**
   * What's wrong with it, if anything.
   */
  problem: string | null;
}

/** Add a schedule to a server, or change one (pass its id). */
export interface ScheduleSaveParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The schedule; with an id it replaces that one.
   */
  schedule: {
    /**
     * Leave out to add a new one; pass an existing id to change it.
     */
    id?: string | null;
    /**
     * What it's called ("Nightly restart").
     */
    name: string;
    enabled?: boolean;
    /**
     * Skip a run while the server isn't running (unless a step starts it).
     */
    only_when_running?: boolean;
    /**
     * Who has to be online for a run to go ahead (default: anyone).
     */
    players?: "any" | "none" | "some";
    /**
     * When it runs.
     */
    when:
      | {
          type: "daily";
          time: string;
          /**
           * Items: A day of the week.
           */
          days: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[];
          /**
           * More times on the same days ("HH:MM").
           */
          more_times?: string[];
        }
      | {
          type: "every";
          minutes: number;
          /**
           * Start of the window ("HH:MM"); runs are counted from it.
           */
          from?: string | null;
          /**
           * End of the window ("HH:MM"), included.
           */
          until?: string | null;
          /**
           * Only on these days. Every day when left out.
           */
          days?: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[] | null;
        }
      | {
          type: "monthly";
          day: number;
          time: string;
        }
      | {
          type: "once";
          at: string;
        }
      | {
          type: "cron";
          expr: string;
        }
      | {
          type: "started";
        }
      | {
          type: "crashed";
        }
      | {
          type: "empty";
          minutes: number;
        };
    /**
     * What it does, in order.
     *
     * Items: One thing a schedule does, in order.
     */
    steps: (
      | {
          type: "command";
          text: string;
        }
      | {
          type: "say";
          text: string;
        }
      | {
          type: "wait";
          seconds: number;
        }
      | {
          type: "warn";
          minutes: number;
          /**
           * What's coming, as the start of a sentence: "The server restarts".
           */
          about: string;
        }
      | {
          type: "wait_for_empty";
          max_minutes: number;
        }
      | {
          type: "backup";
        }
      | {
          type: "restart";
        }
      | {
          type: "stop";
        }
      | {
          type: "start";
        }
      | {
          type: "update_server";
        }
    )[];
  };
}

/**
 * A schedule as written: pass one to schedule_save.
 */
export interface ScheduleSaveResult {
  /**
   * Leave out to add a new one; pass an existing id to change it.
   */
  id?: string | null;
  /**
   * What it's called ("Nightly restart").
   */
  name: string;
  enabled: boolean;
  /**
   * Skip a run while the server isn't running (unless a step starts it).
   */
  only_when_running: boolean;
  /**
   * Who has to be online for a run to go ahead (default: anyone).
   */
  players: "any" | "none" | "some";
  /**
   * When it runs.
   */
  when:
    | {
        type: "daily";
        time: string;
        /**
         * Items: A day of the week.
         */
        days: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[];
        /**
         * More times on the same days ("HH:MM").
         */
        more_times?: string[];
      }
    | {
        type: "every";
        minutes: number;
        /**
         * Start of the window ("HH:MM"); runs are counted from it.
         */
        from?: string | null;
        /**
         * End of the window ("HH:MM"), included.
         */
        until?: string | null;
        /**
         * Only on these days. Every day when left out.
         */
        days?: ("mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun")[] | null;
      }
    | {
        type: "monthly";
        day: number;
        time: string;
      }
    | {
        type: "once";
        at: string;
      }
    | {
        type: "cron";
        expr: string;
      }
    | {
        type: "started";
      }
    | {
        type: "crashed";
      }
    | {
        type: "empty";
        minutes: number;
      };
  /**
   * What it does, in order.
   *
   * Items: One thing a schedule does, in order.
   */
  steps: (
    | {
        type: "command";
        text: string;
      }
    | {
        type: "say";
        text: string;
      }
    | {
        type: "wait";
        seconds: number;
      }
    | {
        type: "warn";
        minutes: number;
        /**
         * What's coming, as the start of a sentence: "The server restarts".
         */
        about: string;
      }
    | {
        type: "wait_for_empty";
        max_minutes: number;
      }
    | {
        type: "backup";
      }
    | {
        type: "restart";
      }
    | {
        type: "stop";
      }
    | {
        type: "start";
      }
    | {
        type: "update_server";
      }
  )[];
  /**
   * "Every day at 4:00 AM · next at 4:00 AM".
   */
  status: string;
  /**
   * The steps in one line: "say … → wait 4m → backup → restart".
   */
  summary: string;
  /**
   * When it runs next, if it does.
   */
  next_run: string | null;
  last_run: string | null;
  /**
   * Whether the last run finished; false when a step failed. None before the first.
   */
  last_ok: boolean | null;
  /**
   * How the last run ended: "Done" or why it stopped.
   */
  last_message: string | null;
  /**
   * Its runs in the next 7 days, soonest first (at most 300). Empty for event triggers.
   */
  upcoming: string[];
  /**
   * Running right now.
   */
  running: boolean;
}

/** Turn a schedule on or off. */
export interface ScheduleSetEnabledParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The schedule's id, from schedules_list.
   */
  schedule: string;
  /**
   * On or off.
   */
  enabled: boolean;
}

export interface ScheduleSetEnabledResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Delete a schedule. Destructive: ask the user first. */
export interface ScheduleDeleteParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The schedule's id, from schedules_list.
   */
  schedule: string;
  /**
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface ScheduleDeleteResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Run a schedule's steps now. */
export interface ScheduleRunParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The schedule's id, from schedules_list.
   */
  schedule: string;
}

export interface ScheduleRunResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** What happened to a server, newest first: starts, stops, crashes, installs, settings, backups, file and add-on changes, schedule runs. */
export interface ActivityListParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * At most this many, newest first (default 200).
   */
  limit?: number | null;
  /**
   * Only entries older than this (RFC 3339): the last entry's time, for the next page.
   */
  before?: string | null;
  /**
   * Only these kinds (power, crash, install, settings, backup, files, addons, schedule,
   * players, network).
   */
  kinds?: string[] | null;
  /**
   * Only entries whose text or detail has this (any case).
   */
  search?: string | null;
}

export type ActivityListResult = {
  time: string;
  /**
   * power, crash, install, settings, backup, files, addons, schedule, players, network
   * or alert (database hosts').
   */
  kind: string;
  text: string;
  /**
   * Who did it: you (the app or the raptr command), ai (an AI tool), schedule, auto
   * (automatic backups, updates, restart after a crash, stop when empty), cloud
   * (someone through Raptr Cloud) or raptr.
   */
  actor: string | null;
  /**
   * Who exactly, for cloud: "Ada via Raptr Cloud (Ada's Mac)".
   */
  by: string | null;
  /**
   * More about it: the settings changed (old → new), the files, a crash's diagnosis.
   */
  detail: string | null;
  /**
   * What happened, for grouping: start, stop, crash, join, leave, backup, restore…
   */
  event: string | null;
  /**
   * Who or what it was about: a player's name, a file, an add-on, a backup's name.
   */
  subject: string | null;
  /**
   * The server tab it belongs to (backups, files, addons, players, config, network…).
   */
  tab: string | null;
}[];

/** Export activity as JSON or CSV (newest first, up to 600 KiB): one server's, or every server's, optionally only since a time. Each entry says when, which server, what happened and who did it. */
export interface ActivityExportParams {
  /**
   * One server's id, from list_servers; without it, every server's activity.
   */
  id?: string | null;
  /**
   * Only entries from this time on (RFC 3339).
   */
  since?: string | null;
  /**
   * json or csv.
   */
  format: "json" | "csv";
}

export interface ActivityExportResult {
  format: "json" | "csv";
  /**
   * A file name to save it as.
   */
  filename: string;
  /**
   * The export: a JSON array of entries, or CSV with the columns
   * time,server,kind,event,text,actor,by,detail,subject. Newest first.
   */
  content: string;
  /**
   * Entries in it.
   */
  count: number;
  /**
   * Older entries were left out to keep it under 600 KiB.
   */
  truncated: boolean;
}

/** The end of a server's log as share_log would upload it to mclo.gs (the last lines of logs/latest.log, or of the console for games without one), with passwords, tokens, IP addresses and the home folder hidden. Nothing is sent. Show the user the text before sharing it. */
export interface ShareLogPreviewParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * How many of the last lines to share (default 1000, at most 5000).
   */
  lines?: number | null;
}

/**
 * A log ready to share on mclo.gs. Nothing has been sent yet.
 */
export interface ShareLogPreviewResult {
  /**
   * Pass it to share_log, within 30 minutes.
   */
  preview: string;
  /**
   * Exactly what would be uploaded, with passwords, tokens, IP addresses and the home
   * folder hidden. Show it to the user.
   */
  text: string;
  /**
   * How many lines it has.
   */
  lines: number;
  /**
   * logs/latest.log, or console for a game that writes no log file.
   */
  source: string;
  /**
   * Earlier lines were left out.
   */
  cut: boolean;
}

/** Upload a log share_log_preview showed to mclo.gs, exactly as shown, and return its link to paste where someone's helping. Anyone with the link can read it: show the user the preview, ask first and pass confirm. */
export interface ShareLogParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The preview's id, from share_log_preview.
   */
  preview: string;
  /**
   * Must be true when an AI tool calls this: show the user the preview's text and
   * ask first (anyone with the link can read it).
   */
  confirm?: boolean;
}

export interface ShareLogResult {
  /**
   * The log on mclo.gs, for anyone with the link.
   */
  url: string;
}

/** Apply the fix server_status's diagnosis suggests (more memory, another Java version, a free port, an add-on…). Start the server afterwards. */
export interface ApplyFixParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface ApplyFixResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Open the preferred AI assistant (Claude Code, Codex, Gemini CLI…) in a terminal in the server's folder, asking about its last problem or a question. */
export interface AskAiParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * What to ask; without it, the server's last problem is explained with its log.
   */
  question?: string | null;
}

export interface AskAiResult {
  /**
   * What was opened ("Claude Code in Terminal").
   */
  opened: string;
}

/** How people reach a server: its address on this network, its ports, whether UPnP forwards them, and its playit.gg address. */
export interface NetworkInfoParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface NetworkInfoResult {
  /**
   * The address people on the same network join with.
   */
  lan_address: string | null;
  /**
   * This computer's address on the network.
   */
  lan_ip: string | null;
  ports: {
    key: string;
    label: string;
    port: number;
    /**
     * tcp, udp or both.
     */
    protocol: string;
  }[];
  /**
   * Ports are forwarded on the router (UPnP) while it runs.
   */
  upnp: boolean;
  playit: {
    /**
     * off, waiting, connecting, online or problem.
     */
    phase: string;
    /**
     * The address players anywhere use, once there is one.
     */
    address: string | null;
    message: string | null;
  };
  /**
   * The person's own domain for it ("play.example.com"), when they set one.
   */
  domain: string | null;
  /**
   * It's a Minecraft Java or Bedrock server (the checks and the list preview work).
   */
  minecraft: boolean;
  /**
   * It takes Bedrock players: a Bedrock server, or Java with Geyser.
   */
  bedrock_port: number | null;
}

/** Test whether a running server can be reached from the internet at this network's public address. */
export interface ConnectionTestParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface ConnectionTestResult {
  reachable: boolean;
  /**
   * The public address that was tested.
   */
  address: string;
  detail: string;
}

/** The router's internet address (via UPnP), and whether the provider shares it (CGNAT), which stops port forwarding. */
/**
 * No parameters.
 */
export interface RouterInfoParams {}

export interface RouterInfoResult {
  /**
   * The internet address the router says it has.
   */
  public_ip: string;
  /**
   * The internet provider shares one address between customers (CGNAT), so port
   * forwarding can't reach this computer; use playit.gg instead.
   */
  behind_cgnat: boolean;
  /**
   * The router's address on the network, for its admin page.
   */
  gateway: string | null;
}

/** Give a server a playit.gg address anyone on the internet can join, without port forwarding. Needs a linked playit.gg account. Ask the user first and pass confirm. */
export interface PlayitShareParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface PlayitShareResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Stop sharing a server through playit.gg. */
export interface PlayitUnshareParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface PlayitUnshareResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Check step by step why people might not be able to join: the server runs, answers on this computer and on the network, the firewall, the router and its forwards, the internet and playit.gg. Each step says what it found and a fix. */
export interface NetworkCheckParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface NetworkCheckResult {
  /**
   * In order: running, local, lan, firewall, router, forwarded, internet, playit.
   * Later steps are "skipped" once one fails that they depend on.
   */
  steps: {
    /**
     * running, local, lan, firewall, router, forwarded, internet or playit.
     */
    key: string;
    /**
     * What was checked, in a few words ("Answers on this computer").
     */
    label: string;
    /**
     * ok, warn, fail or skipped.
     */
    status: string;
    /**
     * What was found, in plain words.
     */
    detail: string;
    /**
     * A fix Raptr can do itself: start, upnp_on, forward_now, playit or open_firewall
     * (opens the system settings). None when the person has to do it.
     */
    fix: string | null;
  }[];
  /**
   * The address people outside should use, when one works (public or playit.gg).
   */
  join_address: string | null;
}

/** Whether a port is free for a server: not used by another Raptr server or another app. Suggests the nearest free one. Change a port with server_settings_set values. */
export interface PortCheckParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The port to check, 1-65535.
   */
  port: number;
  /**
   * The setting this port is for (its key in the server's settings), so the server's
   * own use of it doesn't count.
   */
  key?: string | null;
}

export interface PortCheckResult {
  port: number;
  free: boolean;
  /**
   * Who has it: another Raptr server ("Survival (game port)") or "another app".
   */
  used_by: string | null;
  /**
   * The nearest free port at or above it, when it isn't free.
   */
  suggestion: number | null;
}

/** The port forwards the router has (via UPnP): which go to this computer and which Raptr server each is for. */
/**
 * No parameters.
 */
export interface UpnpMappingsParams {}

export type UpnpMappingsResult = {
  external_port: number;
  /**
   * tcp or udp.
   */
  protocol: string;
  /**
   * The address on the network it goes to.
   */
  internal_client: string;
  internal_port: number;
  description: string;
  /**
   * Seconds left; 0 is permanent.
   */
  lease_secs: number;
  /**
   * It goes to this computer.
   */
  this_computer: boolean;
  /**
   * The Raptr server it's for, when it's one of Raptr's.
   */
  server: string | null;
}[];

/** Forward a running server's ports on the router now (via UPnP), without restarting it. This opens it to the internet: ask the user first and pass confirm. */
export interface UpnpForwardParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface UpnpForwardResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Remove a server's port forwards from the router. */
export interface UpnpUnforwardParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface UpnpUnforwardResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** The DNS records a domain needs to lead to a server (A or CNAME, and SRV for a port other than the default), and whether each is there. Save the domain with server_settings_set. */
export interface DomainCheckParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The domain people should join with ("play.example.com").
   */
  domain: string;
}

export interface DomainCheckResult {
  domain: string;
  /**
   * The records to add at the domain's DNS provider, and whether each is there.
   */
  records: {
    /**
     * A, AAAA, CNAME or SRV.
     */
    type: string;
    /**
     * The record's name ("play.example.com" or "_minecraft._tcp.play.example.com").
     */
    name: string;
    /**
     * What it should hold ("203.0.113.9", or "0 5 25566 play.example.com" for SRV).
     */
    value: string;
    /**
     * What it holds now, when it's there.
     */
    found: string | null;
    /**
     * ok, missing or wrong.
     */
    status: string;
    /**
     * Not needed for it to work, but nicer (an SRV record when the port is the default).
     */
    optional: boolean;
  }[];
  /**
   * The domain leads to the server.
   */
  works: boolean;
  /**
   * What people type in the game: the domain, with the port when no SRV record covers it.
   */
  join_with: string;
}

/** How a running Minecraft Java server looks in the multiplayer list: its description, players, version, icon and latency. */
export interface ServerListPingParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface ServerListPingResult {
  /**
   * The description with its § colour codes.
   */
  motd: string;
  online: number;
  max: number;
  version: string;
  /**
   * The server icon as a data: URL, when it has one.
   */
  favicon: string | null;
  /**
   * Round trip on this computer, in milliseconds.
   */
  latency_ms: number;
}

/** A server's recent days: uptime, starts, crashes, backups and the most players on, with how many activity entries there are of each kind. */
export interface ActivitySummaryParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * How many days back, today included (default 7, at most 90).
   */
  days?: number | null;
}

export interface ActivitySummaryResult {
  /**
   * Oldest first, today last.
   */
  days: {
    /**
     * YYYY-MM-DD, local time.
     */
    date: string;
    /**
     * Seconds the server was running that day.
     */
    uptime_secs: number;
    starts: number;
    crashes: number;
    backups: number;
    /**
     * The most players on at once, when Raptr saw it running.
     */
    peak_players: number | null;
  }[];
  /**
   * Entries of each kind in the whole log.
   */
  counts: {
    [k: string]: number | undefined;
  };
}

/** Whether a playit.gg account is linked to Raptr. */
/**
 * No parameters.
 */
export interface PlayitAccountParams {}

export interface PlayitAccountResult {
  /**
   * not_linked, linking or linked.
   */
  state: string;
  /**
   * While linking: the page where the person approves this computer.
   */
  url: string | null;
  error: string | null;
}

/** Start linking a playit.gg account: returns the page where the person approves this computer. */
/**
 * No parameters.
 */
export interface PlayitLinkParams {}

export interface PlayitLinkResult {
  /**
   * not_linked, linking or linked.
   */
  state: string;
  /**
   * While linking: the page where the person approves this computer.
   */
  url: string | null;
  error: string | null;
}

/** Stop waiting for a playit.gg link. */
/**
 * No parameters.
 */
export interface PlayitCancelLinkParams {}

export interface PlayitCancelLinkResult {
  /**
   * not_linked, linking or linked.
   */
  state: string;
  /**
   * While linking: the page where the person approves this computer.
   */
  url: string | null;
  error: string | null;
}

/** Unlink the playit.gg account. */
/**
 * No parameters.
 */
export interface PlayitUnlinkParams {}

export interface PlayitUnlinkResult {
  /**
   * not_linked, linking or linked.
   */
  state: string;
  /**
   * While linking: the page where the person approves this computer.
   */
  url: string | null;
  error: string | null;
}

/** Change Raptr's app settings: pass only what changes. */
/**
 * Change app settings: pass only what changes. Same names as settings_get's.
 */
export interface SettingsSetParams {
  /**
   * system, light or dark.
   */
  theme?: string | null;
  /**
   * standard, high-contrast or calm.
   */
  theme_style?: string | null;
  /**
   * Look for new versions of Raptr.
   */
  check_for_updates?: boolean | null;
  /**
   * stable or beta.
   */
  update_channel?: string | null;
  /**
   * Open Raptr when the person logs in.
   */
  open_at_login?: boolean | null;
  /**
   * Closing the window leaves Raptr and its servers running in the menu bar or tray.
   */
  keep_running_in_menu_bar?: boolean | null;
  /**
   * System notifications for crashes, failed installs and servers becoming ready.
   */
  notifications?: boolean | null;
  /**
   * 12 to 24.
   */
  text_size?: number | null;
  /**
   * A Discord or Slack webhook for alerts; "" removes it.
   */
  webhook_url?: string | null;
  /**
   * Also tell the webhook when servers start and stop.
   */
  webhook_power_events?: boolean | null;
  /**
   * Tell the webhook when a database host stops by itself (default on).
   */
  webhook_db_down?: boolean | null;
  /**
   * Tell the webhook when the disk a database host's data is on is nearly full.
   */
  webhook_db_disk?: boolean | null;
  /**
   * Tell the webhook when a database host's connections stay near the most it takes.
   */
  webhook_db_connections?: boolean | null;
  /**
   * Tell the webhook when a database host's scheduled backup fails.
   */
  webhook_db_backups?: boolean | null;
  /**
   * An editor id from tools_list; "" picks one.
   */
  preferred_editor?: string | null;
  /**
   * A terminal id from tools_list; "" picks one.
   */
  preferred_terminal?: string | null;
  /**
   * An AI assistant id from tools_list; "" picks the first installed.
   */
  preferred_assistant?: string | null;
  /**
   * The MCP tool groups AI tools get besides core, which is always on: games,
   * databases, blueprints, network, advanced, or all. Set up AI tools again to use
   * them (ai_tools_list says which are out of date).
   */
  mcp_tools?: string[] | null;
  /**
   * Run servers in a container when they can run either way.
   */
  prefer_containers?: boolean | null;
  /**
   * A container engine id from container_engines; "" uses the first that answers.
   */
  container_engine?: string | null;
  /**
   * Keep the computer awake while a server runs.
   */
  keep_awake?: boolean | null;
  /**
   * Ask public services for this network's internet address (for databases open to
   * the internet). Default on.
   */
  look_up_internet_address?: boolean | null;
  /**
   * Sidebar groups that are folded shut.
   */
  collapsed_groups?: string[] | null;
  /**
   * Keep this machine connected to Raptr Cloud while it's linked (default on). Only
   * from this computer.
   */
  cloud_link?: boolean | null;
  /**
   * Allow Raptr Cloud sessions without end-to-end encryption (default off; for
   * debugging a self-hosted Cloud, and only honoured for a Cloud on this computer:
   * localhost, 127.0.0.1 or ::1). Only from this computer.
   */
  cloud_allow_unencrypted?: boolean | null;
}

export interface SettingsSetResult {
  data_dir: string;
  /**
   * The app's settings (the webhook address is hidden).
   */
  settings: {
    [k: string]: unknown | undefined;
  };
}

/** The editors, terminals and AI assistants Raptr knows, and which are installed. */
/**
 * No parameters.
 */
export interface ToolsListParams {}

export interface ToolsListResult {
  /**
   * Items: A tool Raptr can open.
   */
  editors: {
    id: string;
    name: string;
    /**
     * Installed on this computer.
     */
    installed: boolean;
  }[];
  /**
   * Items: A tool Raptr can open.
   */
  terminals: {
    id: string;
    name: string;
    /**
     * Installed on this computer.
     */
    installed: boolean;
  }[];
  /**
   * AI assistants with a terminal CLI (Claude Code, Codex, Gemini CLI…).
   *
   * Items: A tool Raptr can open.
   */
  assistants: {
    id: string;
    name: string;
    /**
     * Installed on this computer.
     */
    installed: boolean;
  }[];
  /**
   * "Finder", "File Explorer", "Files".
   */
  file_manager: string;
}

/** AI tools Raptr can connect to (Claude Code, Codex, Gemini CLI, Cursor, VS Code, Zed…), whether each is installed and set up. */
/**
 * No parameters.
 */
export interface AiToolsListParams {}

export type AiToolsListResult = {
  id: string;
  name: string;
  installed: boolean;
  /**
   * Raptr is in its MCP config already.
   */
  registered: boolean;
  /**
   * The file that would change, if it's set up through one.
   */
  config: string | null;
  /**
   * What to paste to do it by hand.
   */
  snippet: string;
  /**
   * ai_tool_setup can do it.
   */
  can_set_up: boolean;
  /**
   * Set up, but with other tool groups than the settings' mcp_tools: set it up
   * again to update it.
   */
  outdated: boolean;
  note: string | null;
}[];

/** Add Raptr's MCP server to an AI tool. */
export interface AiToolSetupParams {
  /**
   * From ai_tools_list.
   */
  tool: string;
}

export interface AiToolSetupResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** The container engines on this computer that answer (Docker, Podman, OrbStack, Colima, Rancher Desktop…) and which one Raptr uses. */
/**
 * No parameters.
 */
export interface ContainerEnginesParams {}

export interface ContainerEnginesResult {
  /**
   * Engines that answer.
   */
  engines: {
    /**
     * Pass it as container_engine to settings_set.
     */
    id: string;
    name: string;
    version: string;
    /**
     * Used for containers now.
     */
    in_use: boolean;
  }[];
  /**
   * What's wrong, when none answers.
   */
  problem: string | null;
}

/** Raptr's checks: what could stop servers working on this computer (containers, Java, ports, the router, disk space), with fixes. */
/**
 * No parameters.
 */
export interface DoctorParams {}

export type DoctorResult = {
  title: string;
  /**
   * ok, warn or fail.
   */
  status: string;
  detail: string;
  fix: string | null;
}[];

/** Raptr's newest crash report, if it has one (unseen means Raptr closed unexpectedly last time). Nothing is sent anywhere. */
/**
 * No parameters.
 */
export interface CrashReportParams {}

export type CrashReportResult = {
  /**
   * Where the report is.
   */
  file: string;
  /**
   * The report: version, OS, what failed and the last log lines (nothing private).
   */
  text: string;
  /**
   * Nobody has seen it yet: Raptr closed unexpectedly last time.
   */
  unseen: boolean;
} | null;

/** Stop showing the crash notice. */
/**
 * No parameters.
 */
export interface CrashDismissParams {}

export interface CrashDismissResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Whether the machine is signed in to GitHub for blueprints and plugins in private repos, as whom, and when that ends. To connect it, the user does it in the app or with `raptr github login`: never ask for a token. */
/**
 * No parameters.
 */
export interface GithubStatusParams {}

/**
 * This machine's GitHub sign-in. The token itself is never returned.
 */
export interface GithubStatusResult {
  /**
   * The machine's name.
   */
  machine: string;
  /**
   * Raptr has a sign-in saved here.
   */
  connected: boolean;
  /**
   * The GitHub account it's for.
   */
  login: string | null;
  /**
   * When the token stops working (RFC 3339), when it does.
   */
  expires: string | null;
  /**
   * It has stopped working.
   */
  expired: boolean;
  /**
   * The token can also change repos: a read-only one is safer.
   */
  can_write: boolean;
  /**
   * Not saved in Raptr, but there's a token in its environment or the gh command's
   * sign-in, which it uses.
   */
  other_token: boolean;
}

/** Sign this machine in to GitHub with a personal access token, checked with GitHub and kept on the machine. */
/**
 * Sign this machine in to GitHub.
 */
export interface GithubConnectParams {
  /**
   * A personal access token that may read the repos (Contents and Actions, read-only).
   * It's kept on this machine, and never shown again. (Not `token`: that's the control
   * API's own.)
   */
  access_token: string;
}

/**
 * This machine's GitHub sign-in. The token itself is never returned.
 */
export interface GithubConnectResult {
  /**
   * The machine's name.
   */
  machine: string;
  /**
   * Raptr has a sign-in saved here.
   */
  connected: boolean;
  /**
   * The GitHub account it's for.
   */
  login: string | null;
  /**
   * When the token stops working (RFC 3339), when it does.
   */
  expires: string | null;
  /**
   * It has stopped working.
   */
  expired: boolean;
  /**
   * The token can also change repos: a read-only one is safer.
   */
  can_write: boolean;
  /**
   * Not saved in Raptr, but there's a token in its environment or the gh command's
   * sign-in, which it uses.
   */
  other_token: boolean;
}

/** Forget this machine's GitHub sign-in. */
/**
 * No parameters.
 */
export interface GithubDisconnectParams {}

/**
 * This machine's GitHub sign-in. The token itself is never returned.
 */
export interface GithubDisconnectResult {
  /**
   * The machine's name.
   */
  machine: string;
  /**
   * Raptr has a sign-in saved here.
   */
  connected: boolean;
  /**
   * The GitHub account it's for.
   */
  login: string | null;
  /**
   * When the token stops working (RFC 3339), when it does.
   */
  expires: string | null;
  /**
   * It has stopped working.
   */
  expired: boolean;
  /**
   * The token can also change repos: a read-only one is safer.
   */
  can_write: boolean;
  /**
   * Not saved in Raptr, but there's a token in its environment or the gh command's
   * sign-in, which it uses.
   */
  other_token: boolean;
}

/** What a blueprint brings, before anything is made or linked: a raptr-blueprint.toml in a Git repo (or a folder on this computer) describing servers' files, plugins and settings. Its servers, plugins, eggs from the repo, its profiles (what differs on some machines), and whether its servers could run in containers here. Fetches the repo. */
export interface BlueprintServersParams {
  /**
   * A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
   * this computer.
   */
  repo: string;
  /**
   * The branch, tag or commit; empty: the repo's default branch.
   */
  ref?: string | null;
  /**
   * Where raptr-blueprint.toml is in the repo, when it isn't at the top, in server/ or
   * in deploy/.
   */
  path?: string | null;
}

export interface BlueprintServersResult {
  /**
   * The blueprint's servers, by name.
   */
  servers: string[];
  /**
   * Its plugins, by name: jars, which are code that runs wherever its servers run.
   */
  plugins: string[];
  /**
   * Its servers whose egg comes from the repo.
   */
  repo_eggs: string[];
  /**
   * Some of its servers type console commands once (`once`).
   */
  once: boolean;
  /**
   * It's a folder on this computer (likely the user's own).
   */
  local: boolean;
  /**
   * A container engine answers here: a blueprint the user doesn't trust runs its
   * servers in containers. Without one, making its servers needs trusted.
   */
  containers: boolean;
  /**
   * Its profiles, by name (local, production): what differs on some machines
   * (memory, heap, JVM flags, variables, port). Pass one as profile when linking or
   * making its servers; empty when it has none.
   */
  profiles: string[];
}

/** Link a server to one of a blueprint's servers, so its files and plugins can sync from Git. Returns what a first sync would change; nothing changes until blueprint_sync. When the blueprint has profiles, ask the user which one this machine uses (or none) and pass it as profile. Blueprints bring plugins (code): ask the user first and pass confirm. A server on this computer only syncs from a blueprint the user trusts (trusted, their own choice). */
export interface BlueprintLinkParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
   * this computer.
   */
  repo: string;
  /**
   * The branch, tag or commit; empty: the repo's default branch.
   */
  ref?: string | null;
  /**
   * Where raptr-blueprint.toml is in the repo, when it isn't found by itself.
   */
  path?: string | null;
  /**
   * Which of the blueprint's servers this server is (from blueprint_servers).
   */
  server: string;
  /**
   * Sync before every start. Only for a trusted blueprint: it skips the preview.
   */
  sync_before_start?: boolean;
  /**
   * The user trusts this blueprint (theirs, or from someone they trust): it may sync
   * into a server that runs on this computer, where its plugins run as the user.
   * Only ever the user's own choice; never set it for them.
   */
  trusted?: boolean;
  /**
   * One of the blueprint's profiles (from blueprint_servers), for what differs on
   * this machine; empty: the blueprint as written.
   */
  profile?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

/**
 * What a sync would do now.
 */
export interface BlueprintLinkResult {
  /**
   * The commit a sync would use (a folder on this computer: its checked-out commit,
   * though its files are read as they are, uncommitted changes included).
   */
  commit: string;
  subject: string;
  /**
   * The last synced commit.
   */
  synced: string | null;
  /**
   * Items: One line of a sync's preview.
   */
  changes: {
    /**
     * The file, relative to the server's folder.
     */
    path: string;
    /**
     * "add", "update", "remove", or "changed_on_server" (kept unless taken).
     */
    change: string;
    /**
     * "copy", "merge", "seed", "template", "plugin" or "remove".
     */
    from: string;
    /**
     * For plugins: its name in the blueprint and its version.
     */
    plugin: string | null;
    version: string | null;
  }[];
  notes: string[];
  secrets: {
    name: string;
    /**
     * The question to ask for it.
     */
    ask: string | null;
    optional: boolean;
    /**
     * Raptr makes it.
     */
    generate: boolean;
    /**
     * It has a value.
     */
    set: boolean;
  }[];
  /**
   * The server's settings the blueprint changes, in words.
   */
  settings: string[];
  /**
   * Databases a sync makes, links, sets plugins up for and unlinks (never deletes).
   *
   * Items: One database change of a sync.
   */
  databases: {
    /**
     * The database's label in the blueprint (`luckperms`).
     */
    label: string;
    /**
     * "make" (made once, shared by the blueprint's servers), "link", "keep" (the
     * server's own becomes the blueprint's), "plugin" (a plugin set up to use it) or
     * "unlink" (it left the blueprint; it stays).
     */
    kind: string;
    /**
     * In words.
     */
    text: string;
  }[];
  /**
   * Console commands the server runs once after this sync (new or changed since
   * they last ran).
   */
  once: string[];
  /**
   * The user trusts the blueprint.
   */
  trusted: boolean;
  /**
   * The server runs on this computer, not in a container: the blueprint's jars and
   * plugins run as the user. Untrusted, it can't sync until it's trusted.
   */
  runs_here: boolean;
  /**
   * The blueprint's profiles, by name: what blueprint_settings' profile can be.
   */
  profiles: string[];
}

/** Stop syncing a server from its blueprint. Its files stay as they are. */
export interface BlueprintUnlinkParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

export interface BlueprintUnlinkResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Whether a server is linked to a blueprint, where, and its last sync. */
export interface BlueprintStatusParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintStatusResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** What syncing a linked server from its blueprint would change now: files added, updated or removed, plugin versions, files changed on the server since the last sync (kept unless taken), settings, databases it makes, links or unlinks (never deletes), and secrets still to fill in. Changes nothing. */
export interface BlueprintPreviewParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * What a sync would do now.
 */
export interface BlueprintPreviewResult {
  /**
   * The commit a sync would use (a folder on this computer: its checked-out commit,
   * though its files are read as they are, uncommitted changes included).
   */
  commit: string;
  subject: string;
  /**
   * The last synced commit.
   */
  synced: string | null;
  /**
   * Items: One line of a sync's preview.
   */
  changes: {
    /**
     * The file, relative to the server's folder.
     */
    path: string;
    /**
     * "add", "update", "remove", or "changed_on_server" (kept unless taken).
     */
    change: string;
    /**
     * "copy", "merge", "seed", "template", "plugin" or "remove".
     */
    from: string;
    /**
     * For plugins: its name in the blueprint and its version.
     */
    plugin: string | null;
    version: string | null;
  }[];
  notes: string[];
  secrets: {
    name: string;
    /**
     * The question to ask for it.
     */
    ask: string | null;
    optional: boolean;
    /**
     * Raptr makes it.
     */
    generate: boolean;
    /**
     * It has a value.
     */
    set: boolean;
  }[];
  /**
   * The server's settings the blueprint changes, in words.
   */
  settings: string[];
  /**
   * Databases a sync makes, links, sets plugins up for and unlinks (never deletes).
   *
   * Items: One database change of a sync.
   */
  databases: {
    /**
     * The database's label in the blueprint (`luckperms`).
     */
    label: string;
    /**
     * "make" (made once, shared by the blueprint's servers), "link", "keep" (the
     * server's own becomes the blueprint's), "plugin" (a plugin set up to use it) or
     * "unlink" (it left the blueprint; it stays).
     */
    kind: string;
    /**
     * In words.
     */
    text: string;
  }[];
  /**
   * Console commands the server runs once after this sync (new or changed since
   * they last ran).
   */
  once: string[];
  /**
   * The user trusts the blueprint.
   */
  trusted: boolean;
  /**
   * The server runs on this computer, not in a container: the blueprint's jars and
   * plugins run as the user. Untrusted, it can't sync until it's trusted.
   */
  runs_here: boolean;
  /**
   * The blueprint's profiles, by name: what blueprint_settings' profile can be.
   */
  profiles: string[];
}

/** Sync a linked server from its blueprint. Stopped: now. Running: with restart, it's stopped, synced, started and checked (and put back as it was if it doesn't start); without, it syncs at its next start. Show the user blueprint_preview first, and pass its commit and confirm. */
export interface BlueprintSyncParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The commit blueprint_preview showed: exactly that one syncs, even when it waits for
   * the next start. Without it, the newest now.
   */
  commit?: string | null;
  /**
   * Files changed on the server since the last sync to replace anyway.
   */
  take?: string[];
  /**
   * While it runs: stop it, sync, start it and check it started (put back as it was
   * if not). Without, a running server syncs at its next start.
   */
  restart?: boolean;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface BlueprintSyncResult {
  commit: string;
  /**
   * Files written or removed.
   */
  changed: number;
  /**
   * It was restarted and passed its check.
   */
  checked: boolean;
  message: string;
}

/** Set one of a linked server's secrets (kept out of Git and out of the server's settings file). */
export interface BlueprintSecretSetParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The secret's name in the blueprint (DB_PASSWORD).
   */
  name: string;
  /**
   * Empty clears it.
   */
  value: string;
}

export interface BlueprintSecretSetResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Save a server as a blueprint in a new folder on this computer: what it runs, its plugins (pinned when Modrinth knows them, otherwise copied), its config files with passwords and tokens taken out as secrets, its linked databases (their details as templates, never their passwords), and the lock. Jars nobody publishes are left out and listed for the user to add. With link, the server then follows it. Writes files on this computer: ask the user first and pass confirm. */
export interface BlueprintSaveParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * A new (or empty) folder on this computer to write the blueprint in.
   */
  folder: string;
  /**
   * Have the server follow the new blueprint, with its secrets kept in Raptr.
   */
  link?: boolean;
  /**
   * Keep only the settings changed from the defaults (slower: Raptr starts a
   * throwaway copy of the same server type once to compare with).
   */
  overlays?: boolean;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface BlueprintSaveResult {
  /**
   * The blueprint file written.
   */
  file: string;
  /**
   * The server's name in the blueprint.
   */
  server: string;
  /**
   * Config files kept (".tmpl" when secrets were taken out).
   */
  files: string[];
  /**
   * Plugins found on Modrinth and pinned in the lock ("viaversion 5.12.3").
   */
  plugins: string[];
  /**
   * Jars nobody publishes: left out, for the user to add (commit one and name it
   * with path, or give a url with its sha512).
   */
  jars: string[];
  /**
   * Secrets taken out, by name and where they were.
   */
  secrets: string[];
  /**
   * Config files left out because Raptr couldn't read them to take secrets out (JSON
   * or XML it couldn't parse): add them yourself, without their secrets.
   */
  left_out: string[];
  /**
   * The server now follows it.
   */
  linked: boolean;
}

/** A linked server's syncs, newest first: commit, when, what changed and whether it worked (a failed one was undone). */
export interface BlueprintReleasesParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Items: One sync of a linked server.
 */
export type BlueprintReleasesResult = {
  commit: string;
  subject: string;
  /**
   * RFC 3339.
   */
  at: string;
  /**
   * Files written or removed.
   */
  changed: number;
  /**
   * It synced (and, when restarted, started). A failed one was undone.
   */
  ok: boolean;
  message: string;
}[];

/** Pin a linked server to a commit (to roll back, or hold it at a release), or with no commit, have it follow its branch again. Nothing changes until the next blueprint_sync. */
export interface BlueprintPinParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The commit to pin it to (from blueprint_releases); empty or missing: follow its
   * branch again.
   */
  commit?: string | null;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintPinResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** Pin a linked server to exactly what another server following the same blueprint last synced and started with (promote dev to production). Nothing changes until the next blueprint_sync. */
export interface BlueprintPromoteParams {
  /**
   * The server to pin.
   */
  id: string;
  /**
   * The server (following the same blueprint) whose last good sync it gets.
   */
  from: string;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintPromoteResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** Make a blueprint's servers here (all of them, or the ones named): each linked to it, grouped under its name, with free ports, and synced once installed. Show the user what blueprint_servers says it brings first, and when it has profiles, ask which one this machine uses (or none). Unless the user trusts the blueprint (trusted, their own choice), its servers run in containers; with no container engine, nothing is made. If they have a EULA, show it to the user and only pass accept_eula when they agree. Blueprints bring plugins (code): ask the user first and pass confirm. */
export interface BlueprintCreateParams {
  /**
   * A Git address (https://github.com/owner/repo, owner/repo, git@…) or a folder on
   * this computer.
   */
  repo: string;
  /**
   * The branch, tag or commit; empty: the repo's default branch.
   */
  ref?: string | null;
  /**
   * Where raptr-blueprint.toml is in the repo, when it isn't found by itself.
   */
  path?: string | null;
  /**
   * Which of its servers to make (from blueprint_servers); empty: all of them.
   */
  servers?: string[];
  /**
   * The user read and accepted the servers' EULAs (Minecraft's).
   */
  accept_eula?: boolean;
  /**
   * The user trusts this blueprint: its servers run as their server types prefer
   * (on this computer, usually). Otherwise they run in containers, and with no
   * container engine here, nothing is made. Only ever the user's own choice.
   */
  trusted?: boolean;
  /**
   * One of the blueprint's profiles (from blueprint_servers), used by every server
   * made, for what differs on this machine; empty: the blueprint as written.
   */
  profile?: string | null;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface BlueprintCreateResult {
  /**
   * The new servers' ids, in start order.
   */
  ids: string[];
}

/** The servers here following the same blueprint as this one (its network), in start order, with their state. */
export interface BlueprintNetworkParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
}

/**
 * Items: One server of a network.
 */
export type BlueprintNetworkResult = {
  id: string;
  /**
   * Its name in the blueprint.
   */
  server: string;
  /**
   * Its name in Raptr.
   */
  name: string;
  /**
   * A server's state.
   */
  state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
}[];

/** Start, stop, restart or sync every server of a blueprint's network, one at a time in start order (stop in reverse), each waiting for the one before; a restarting server's players wait on the network's fallback server. Ask the user first and pass confirm. */
export interface BlueprintNetworkPowerParams {
  /**
   * Any server of the network.
   */
  id: string;
  /**
   * start, stop, restart, or sync (each from the blueprint, restarting the running ones).
   */
  action: "start" | "stop" | "restart" | "sync";
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

export interface BlueprintNetworkPowerResult {
  /**
   * What happened, in a sentence.
   */
  message: string;
}

/** Dev mode for a server linked to a blueprint in a folder on this computer: its plugins come from your own builds (their dev paths), and a change to them or the blueprint's files syncs by itself (restarting it when it runs). */
export interface BlueprintDevParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Dev mode on (a blueprint in a folder on this computer only).
   */
  on: boolean;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintDevResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** Change how a linked server syncs: before every start, what it does when its branch gets new commits (off, notify, or sync at the next start, for a trusted blueprint only), and which of the blueprint's profiles it uses (its memory, heap, JVM flags, variables and port change at the next sync). */
export interface BlueprintSettingsParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Sync before every start. Only for a trusted blueprint: it skips the preview.
   */
  sync_before_start?: boolean | null;
  /**
   * What happens when its branch gets new commits (next_start only when trusted).
   */
  auto?: ("off" | "notify" | "next_start") | null;
  /**
   * The blueprint's profile it uses from its next sync on (from blueprint_servers);
   * "" for the blueprint as written. Left out: unchanged.
   */
  profile?: string | null;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintSettingsResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** Trust a linked server's blueprint, or stop trusting it: a trusted blueprint can sync into a server on this computer (where its plugins run as the user) and sync new commits by itself. Only the user's own choice: ask first and pass confirm. */
export interface BlueprintTrustParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Trust its blueprint, or stop trusting it. Only ever the user's own choice.
   */
  trusted: boolean;
  /**
   * Must be true when an AI tool calls this. Ask the user first.
   */
  confirm?: boolean;
}

/**
 * A server's link to its blueprint.
 */
export interface BlueprintTrustResult {
  /**
   * Not linked: everything else is empty.
   */
  linked: boolean;
  repo: string | null;
  ref: string | null;
  path: string | null;
  server: string | null;
  sync_before_start: boolean;
  /**
   * A sync asked for while it ran, done at its next start.
   */
  sync_at_next_start: boolean;
  /**
   * The last sync's commit, its first line and when.
   */
  synced: {
    commit: string;
    subject: string;
    /**
     * RFC 3339.
     */
    at: string;
  } | null;
  /**
   * Pinned to this commit; otherwise it follows its branch.
   */
  pinned: string | null;
  /**
   * What happens when its branch gets new commits.
   */
  auto: "off" | "notify" | "next_start";
  /**
   * The newest commit on its branch when Raptr last looked (every 10 minutes).
   */
  latest: string | null;
  /**
   * Its branch has a commit it hasn't synced.
   */
  behind: boolean;
  /**
   * Dev mode: plugins come from your own builds, and changes sync by themselves.
   */
  dev: boolean;
  /**
   * The user trusts the blueprint: it may sync into a server on this computer, and
   * sync new commits by itself.
   */
  trusted: boolean;
  /**
   * The blueprint's profile it uses, for what differs on this machine.
   */
  profile: string | null;
  /**
   * Why its repo couldn't be read when Raptr last looked (a GitHub sign-in that
   * expired, for one), and what to do about it.
   */
  problem: string | null;
  /**
   * The blueprint's databases this server uses, as of its last sync.
   *
   * Items: One of the blueprint's databases a linked server uses.
   */
  databases: {
    /**
     * Its label in the blueprint and on the server (`luckperms`).
     */
    label: string;
    /**
     * The database's id (`mariadb/anchoredsmp_luckperms`), as databases_list has it.
     */
    database: string;
    /**
     * Its name in its host.
     */
    name: string;
    /**
     * "MariaDB".
     */
    engine: string;
    /**
     * Plugins set up to use it on this server.
     */
    plugins: string[];
    /**
     * The other servers here using it.
     */
    shared_with: string[];
  }[];
}

/** Start uploading a file into a server's folder in chunks (for a machine that can't read a path on yours). Send it with file_upload_chunk, then finish with file_upload_end. An upload with no chunk for 10 minutes is dropped. */
export interface FileUploadBeginParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * Where the file goes, relative to the server's folder (its folders are made).
   */
  path: string;
  /**
   * The file's size in bytes.
   */
  size: number;
  /**
   * Replace a file already there (otherwise the upload is refused).
   */
  overwrite?: boolean;
}

export interface FileUploadBeginResult {
  /**
   * The upload's id, for file_upload_chunk, file_upload_end and file_upload_abort.
   */
  upload: string;
  /**
   * The most bytes a chunk may carry.
   */
  chunk_size: number;
  /**
   * Where the file will be once it's finished: relative to the server's folder, or
   * for a staging upload, the absolute path on the engine's machine to pass to
   * import_server or egg_import.
   */
  path: string;
}

/** Start uploading a file (a server's .zip, an egg) to the engine's own staging folder, to pass its path to import_server or egg_import once it's finished. Send it like file_upload_begin's. Staged files are removed after a day. */
export interface StagingUploadBeginParams {
  /**
   * The file's name, e.g. `smp.zip` (no folders).
   */
  name: string;
  /**
   * The file's size in bytes.
   */
  size: number;
}

export interface StagingUploadBeginResult {
  /**
   * The upload's id, for file_upload_chunk, file_upload_end and file_upload_abort.
   */
  upload: string;
  /**
   * The most bytes a chunk may carry.
   */
  chunk_size: number;
  /**
   * Where the file will be once it's finished: relative to the server's folder, or
   * for a staging upload, the absolute path on the engine's machine to pass to
   * import_server or egg_import.
   */
  path: string;
}

/** Send the next part of an upload (at most chunk_size bytes, base64). Returns how much has arrived; to resume after a broken connection, send an empty chunk at offset 0 to learn where to carry on. */
export interface FileUploadChunkParams {
  /**
   * The upload's id, from file_upload_begin.
   */
  upload: string;
  /**
   * Where these bytes start in the file. Sending bytes already received again is
   * harmless; an empty chunk at offset 0 just asks how much has arrived (to resume).
   */
  offset: number;
  /**
   * The bytes, base64 (at most chunk_size of them).
   */
  data: string;
}

export interface FileUploadChunkResult {
  /**
   * How many bytes have arrived: the offset to send next.
   */
  received: number;
}

/** Finish an upload: checks its size and SHA-256, then puts the file in place. */
export interface FileUploadEndParams {
  /**
   * The upload's id, from file_upload_begin.
   */
  upload: string;
  /**
   * The whole file's SHA-256, in hex: it's checked before the file is put in place.
   */
  sha256: string;
}

export interface FileUploadEndResult {
  /**
   * Where the file is now (as in file_upload_begin's result).
   */
  path: string;
}

/** Stop an upload and throw away what had arrived. */
export interface FileUploadAbortParams {
  /**
   * The upload's id, from file_upload_begin.
   */
  upload: string;
}

export interface FileUploadAbortResult {
  /**
   * False if there was no such upload (it had finished, or expired).
   */
  aborted: boolean;
}

/** Read part of a file in a server's folder (up to 1 MiB, base64), to download it in chunks. */
export interface FileDownloadParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file, relative to the server's folder.
   */
  path: string;
  /**
   * Where to start reading, in bytes (default 0).
   */
  offset?: number;
  /**
   * How many bytes to read (default and most: 1 MiB).
   */
  length?: number | null;
}

export interface FileDownloadResult {
  /**
   * The bytes read, base64.
   */
  data: string;
  /**
   * The whole file's size in bytes.
   */
  size: number;
  /**
   * Whether this chunk reaches the end of the file.
   */
  eof: boolean;
}

/** This computer and the machines added to Raptr (reached over SSH), with how each is reached. */
/**
 * No parameters.
 */
export interface MachinesListParams {}

export type MachinesListResult = {
  /**
   * Its id: `local` for this computer.
   */
  id: string;
  /**
   * Its name, to show.
   */
  name: string;
  /**
   * This computer (the engine answering).
   */
  local: boolean;
  /**
   * How it's reached; none for this computer.
   */
  ssh: {
    /**
     * A host name, an address, or a `Host` from ~/.ssh/config.
     */
    host: string;
    /**
     * The user to sign in as (default: ssh's, from ~/.ssh/config or your own name).
     */
    user?: string | null;
    /**
     * The SSH port (default: ssh's, usually 22).
     */
    port?: number | null;
    /**
     * A private key file to sign in with (default: your SSH agent and usual keys).
     */
    identity?: string | null;
  } | null;
}[];

/** Add a machine reached over SSH. Its connection is tested first: SSH must sign in without a password prompt (keys or agent). It's added when SSH works, saying whether Raptr is ready there, not installed (machine_install) or not running (machine_start). */
export interface MachineAddParams {
  /**
   * A host name, an address, or a `Host` from ~/.ssh/config. `user@host` works too.
   */
  host: string;
  /**
   * The user to sign in as (default: ssh's).
   */
  user?: string | null;
  /**
   * The SSH port (default: ssh's).
   */
  port?: number | null;
  /**
   * A private key file to sign in with (default: your SSH agent and usual keys).
   */
  identity?: string | null;
  /**
   * A name to show (default: the host).
   */
  name?: string | null;
}

export interface MachineAddResult {
  machine: {
    /**
     * Its id: `local` for this computer.
     */
    id: string;
    /**
     * Its name, to show.
     */
    name: string;
    /**
     * This computer (the engine answering).
     */
    local: boolean;
    /**
     * How it's reached; none for this computer.
     */
    ssh: {
      /**
       * A host name, an address, or a `Host` from ~/.ssh/config.
       */
      host: string;
      /**
       * The user to sign in as (default: ssh's, from ~/.ssh/config or your own name).
       */
      user?: string | null;
      /**
       * The SSH port (default: ssh's, usually 22).
       */
      port?: number | null;
      /**
       * A private key file to sign in with (default: your SSH agent and usual keys).
       */
      identity?: string | null;
    } | null;
  };
  /**
   * What a machine said when it was checked.
   */
  status: "ready" | "not_installed" | "not_running";
  /**
   * The engine's Raptr version, when it answered.
   */
  version: string | null;
  /**
   * The engine's computer, when it answered.
   */
  info: {
    /**
     * Its host name.
     */
    name: string;
    /**
     * `macos`, `linux` or `windows`.
     */
    os: string;
    /**
     * `aarch64` or `x86_64`.
     */
    arch: string;
  } | null;
  /**
   * Whether this app and that engine work together (`ok`, `update_engine` or
   * `update_app`), when it answered.
   */
  compat: ("ok" | "update_engine" | "update_app") | null;
}

/** Rename a machine. */
export interface MachineRenameParams {
  /**
   * The machine's id, from machines_list.
   */
  id: string;
  /**
   * Its new name.
   */
  name: string;
}

export interface MachineRenameResult {
  /**
   * Its id: `local` for this computer.
   */
  id: string;
  /**
   * Its name, to show.
   */
  name: string;
  /**
   * This computer (the engine answering).
   */
  local: boolean;
  /**
   * How it's reached; none for this computer.
   */
  ssh: {
    /**
     * A host name, an address, or a `Host` from ~/.ssh/config.
     */
    host: string;
    /**
     * The user to sign in as (default: ssh's, from ~/.ssh/config or your own name).
     */
    user?: string | null;
    /**
     * The SSH port (default: ssh's, usually 22).
     */
    port?: number | null;
    /**
     * A private key file to sign in with (default: your SSH agent and usual keys).
     */
    identity?: string | null;
  } | null;
}

/** Forget a machine. Nothing on it changes: its servers keep running there. */
export interface MachineRemoveParams {
  /**
   * The machine's id, from machines_list.
   */
  id: string;
}

export interface MachineRemoveResult {
  removed: boolean;
}

/** Install Raptr on a machine over SSH (raptr.dev/install.sh with --service, so it starts with the machine), its output arriving as machine_output events. Signed in as root, it stops with `root` set: run it again with `user` to make a normal user for Raptr there and sign in as it from then on. */
export interface MachineInstallParams {
  /**
   * The machine's id, from machines_list.
   */
  id: string;
  /**
   * Signed in as root: make this user there (if it doesn't exist), let the SSH keys
   * that sign in as root sign in as it, keep its services running after logout, and
   * install Raptr for it. The machine signs in as this user from then on. The run
   * without it says `root` when it's needed.
   */
  user?: string | null;
}

/**
 * How a command run on a machine over SSH went (its lines also came as
 * `machine_output` events while it ran).
 */
export interface MachineInstallResult {
  ok: boolean;
  /**
   * Its exit code, when it exited.
   */
  code: number | null;
  /**
   * What went wrong, in plain words, when it failed.
   */
  error: string | null;
  /**
   * Its last lines of output.
   */
  output: string[];
  /**
   * machine_install only: it stopped because SSH signs in as root there, and Raptr
   * runs game servers as a normal user. Run it again with `user` (like "raptr") to
   * make one and install for it.
   */
  root: boolean;
  /**
   * Something to do by hand that it couldn't (like turning on lingering, so Raptr
   * keeps running after logout), in plain words.
   */
  warning: string | null;
}

/** Start Raptr on a machine over SSH (its service if it has one, or raptr serve in the background). */
export interface MachineStartParams {
  /**
   * The machine's id, from machines_list.
   */
  id: string;
}

/**
 * How a command run on a machine over SSH went (its lines also came as
 * `machine_output` events while it ran).
 */
export interface MachineStartResult {
  ok: boolean;
  /**
   * Its exit code, when it exited.
   */
  code: number | null;
  /**
   * What went wrong, in plain words, when it failed.
   */
  error: string | null;
  /**
   * Its last lines of output.
   */
  output: string[];
  /**
   * machine_install only: it stopped because SSH signs in as root there, and Raptr
   * runs game servers as a normal user. Run it again with `user` (like "raptr") to
   * make one and install for it.
   */
  root: boolean;
  /**
   * Something to do by hand that it couldn't (like turning on lingering, so Raptr
   * keeps running after logout), in plain words.
   */
  warning: string | null;
}

/** Update Raptr on a machine over SSH (raptr update, which restarts its service), its output arriving as machine_output events. */
export interface MachineUpdateParams {
  /**
   * The machine's id, from machines_list.
   */
  id: string;
}

/**
 * How a command run on a machine over SSH went (its lines also came as
 * `machine_output` events while it ran).
 */
export interface MachineUpdateResult {
  ok: boolean;
  /**
   * Its exit code, when it exited.
   */
  code: number | null;
  /**
   * What went wrong, in plain words, when it failed.
   */
  error: string | null;
  /**
   * Its last lines of output.
   */
  output: string[];
  /**
   * machine_install only: it stopped because SSH signs in as root there, and Raptr
   * runs game servers as a normal user. Run it again with `user` (like "raptr") to
   * make one and install for it.
   */
  root: boolean;
  /**
   * Something to do by hand that it couldn't (like turning on lingering, so Raptr
   * keeps running after logout), in plain words.
   */
  warning: string | null;
}

/** Whether this machine is linked to Raptr Cloud, the pairing code while linking, and its connection. */
/**
 * No parameters.
 */
export interface LinkStatusParams {}

/**
 * This machine's link to Raptr Cloud.
 */
export interface LinkStatusResult {
  /**
   * not_linked, pairing, confirm (someone claimed the code: link_confirm answers) or
   * linked.
   */
  state: string;
  /**
   * While pairing: the code to enter in the app (ABCD-EFGH).
   */
  code: string | null;
  /**
   * While pairing: the page that claims the code (also good as a QR code).
   */
  url: string | null;
  /**
   * While pairing: when the code stops working (unix seconds).
   */
  expires_at: number | null;
  /**
   * The Cloud it's linked (or linking) to.
   */
  cloud_url: string | null;
  /**
   * Its id in Raptr Cloud, once linked.
   */
  machine_id: string | null;
  /**
   * Once linked: off (the cloud_link setting), connecting, connected or offline.
   */
  connection: string | null;
  /**
   * Sessions open through Raptr Cloud now.
   */
  sessions: number;
  /**
   * What went wrong last (a code that expired, a connection that failed).
   */
  error: string | null;
  /**
   * The account that claimed the code (confirm), or that it's linked to (linked).
   */
  account: {
    /**
     * Its user id.
     */
    id: string;
    /**
     * Its display name.
     */
    name: string;
    /**
     * Its email, when it gave one (not verified).
     */
    email: string | null;
  } | null;
}

/** Start linking this machine to Raptr Cloud: returns a code (and a page) for a signed-in person to claim in the app. Watch link_status (or the link_changed event) until it's linked. */
/**
 * Start linking this machine to Raptr Cloud: returns a code to enter in the app.
 */
export interface LinkStartParams {
  /**
   * The Cloud to link to; default https://cloud.raptr.dev (or RAPTR_CLOUD_URL).
   */
  cloud_url?: string | null;
  /**
   * The machine's name in Raptr Cloud; default its host name.
   */
  name?: string | null;
}

/**
 * This machine's link to Raptr Cloud.
 */
export interface LinkStartResult {
  /**
   * not_linked, pairing, confirm (someone claimed the code: link_confirm answers) or
   * linked.
   */
  state: string;
  /**
   * While pairing: the code to enter in the app (ABCD-EFGH).
   */
  code: string | null;
  /**
   * While pairing: the page that claims the code (also good as a QR code).
   */
  url: string | null;
  /**
   * While pairing: when the code stops working (unix seconds).
   */
  expires_at: number | null;
  /**
   * The Cloud it's linked (or linking) to.
   */
  cloud_url: string | null;
  /**
   * Its id in Raptr Cloud, once linked.
   */
  machine_id: string | null;
  /**
   * Once linked: off (the cloud_link setting), connecting, connected or offline.
   */
  connection: string | null;
  /**
   * Sessions open through Raptr Cloud now.
   */
  sessions: number;
  /**
   * What went wrong last (a code that expired, a connection that failed).
   */
  error: string | null;
  /**
   * The account that claimed the code (confirm), or that it's linked to (linked).
   */
  account: {
    /**
     * Its user id.
     */
    id: string;
    /**
     * Its display name.
     */
    name: string;
    /**
     * Its email, when it gave one (not verified).
     */
    email: string | null;
  } | null;
}

/** Answer the Raptr Cloud account that claimed this machine's code (link_status says who): accept links to it; decline leaves the machine out of that account. */
/**
 * Answer the Raptr Cloud account that claimed this machine's code (link_status's state
 * `confirm`): link to it, or not.
 */
export interface LinkConfirmParams {
  /**
   * true links to that account; false leaves the machine out of it.
   */
  accept: boolean;
}

/**
 * This machine's link to Raptr Cloud.
 */
export interface LinkConfirmResult {
  /**
   * not_linked, pairing, confirm (someone claimed the code: link_confirm answers) or
   * linked.
   */
  state: string;
  /**
   * While pairing: the code to enter in the app (ABCD-EFGH).
   */
  code: string | null;
  /**
   * While pairing: the page that claims the code (also good as a QR code).
   */
  url: string | null;
  /**
   * While pairing: when the code stops working (unix seconds).
   */
  expires_at: number | null;
  /**
   * The Cloud it's linked (or linking) to.
   */
  cloud_url: string | null;
  /**
   * Its id in Raptr Cloud, once linked.
   */
  machine_id: string | null;
  /**
   * Once linked: off (the cloud_link setting), connecting, connected or offline.
   */
  connection: string | null;
  /**
   * Sessions open through Raptr Cloud now.
   */
  sessions: number;
  /**
   * What went wrong last (a code that expired, a connection that failed).
   */
  error: string | null;
  /**
   * The account that claimed the code (confirm), or that it's linked to (linked).
   */
  account: {
    /**
     * Its user id.
     */
    id: string;
    /**
     * Its display name.
     */
    name: string;
    /**
     * Its email, when it gave one (not verified).
     */
    email: string | null;
  } | null;
}

/** Stop linking (the code stops working here). */
/**
 * No parameters.
 */
export interface LinkCancelParams {}

/**
 * This machine's link to Raptr Cloud.
 */
export interface LinkCancelResult {
  /**
   * not_linked, pairing, confirm (someone claimed the code: link_confirm answers) or
   * linked.
   */
  state: string;
  /**
   * While pairing: the code to enter in the app (ABCD-EFGH).
   */
  code: string | null;
  /**
   * While pairing: the page that claims the code (also good as a QR code).
   */
  url: string | null;
  /**
   * While pairing: when the code stops working (unix seconds).
   */
  expires_at: number | null;
  /**
   * The Cloud it's linked (or linking) to.
   */
  cloud_url: string | null;
  /**
   * Its id in Raptr Cloud, once linked.
   */
  machine_id: string | null;
  /**
   * Once linked: off (the cloud_link setting), connecting, connected or offline.
   */
  connection: string | null;
  /**
   * Sessions open through Raptr Cloud now.
   */
  sessions: number;
  /**
   * What went wrong last (a code that expired, a connection that failed).
   */
  error: string | null;
  /**
   * The account that claimed the code (confirm), or that it's linked to (linked).
   */
  account: {
    /**
     * Its user id.
     */
    id: string;
    /**
     * Its display name.
     */
    name: string;
    /**
     * Its email, when it gave one (not verified).
     */
    email: string | null;
  } | null;
}

/** Unlink this machine from Raptr Cloud: it forgets its link (link.toml) and closes every Cloud session. Raptr Cloud is told when it's connected. */
/**
 * No parameters.
 */
export interface UnlinkParams {}

/**
 * This machine's link to Raptr Cloud.
 */
export interface UnlinkResult {
  /**
   * not_linked, pairing, confirm (someone claimed the code: link_confirm answers) or
   * linked.
   */
  state: string;
  /**
   * While pairing: the code to enter in the app (ABCD-EFGH).
   */
  code: string | null;
  /**
   * While pairing: the page that claims the code (also good as a QR code).
   */
  url: string | null;
  /**
   * While pairing: when the code stops working (unix seconds).
   */
  expires_at: number | null;
  /**
   * The Cloud it's linked (or linking) to.
   */
  cloud_url: string | null;
  /**
   * Its id in Raptr Cloud, once linked.
   */
  machine_id: string | null;
  /**
   * Once linked: off (the cloud_link setting), connecting, connected or offline.
   */
  connection: string | null;
  /**
   * Sessions open through Raptr Cloud now.
   */
  sessions: number;
  /**
   * What went wrong last (a code that expired, a connection that failed).
   */
  error: string | null;
  /**
   * The account that claimed the code (confirm), or that it's linked to (linked).
   */
  account: {
    /**
     * Its user id.
     */
    id: string;
    /**
     * Its display name.
     */
    name: string;
    /**
     * Its email, when it gave one (not verified).
     */
    email: string | null;
  } | null;
}

/** Something that happened in the engine, pushed to subscribers. */
/**
 * Something that happened in the engine, pushed to subscribers.
 */
export type Event =
  | {
      type: "servers_changed";
    }
  | {
      type: "server_deleted";
      id: string;
    }
  | {
      type: "state";
      id: string;
      /**
       * A server's state.
       */
      state: ("installing" | "install_failed" | "starting" | "running" | "stopping" | "crashed") | "stopped";
      error: string | null;
    }
  | {
      type: "console";
      id: string;
      line: {
        /**
         * Its number; 0 for lines read from the game's own log.
         */
        seq: number;
        /**
         * `server` (the game), `raptr` (Raptr's own notes) or `log` (from logs/latest.log).
         */
        source: string;
        text: string;
      };
    }
  | {
      type: "stats";
      id: string;
      cpu_percent: number | null;
      memory_mb: number | null;
    }
  | {
      type: "players";
      id: string;
      players: {
        online: number;
        max: number;
        /**
         * Who's on (in server_status), when the server shares it.
         */
        names?: string[] | null;
      } | null;
    }
  | {
      type: "busy";
      id: string;
      busy: string | null;
    }
  | {
      type: "backups_changed";
      id: string;
    }
  | {
      type: "databases_changed";
    }
  | {
      type: "java_hint";
      id: string;
      major: number | null;
    }
  | {
      type: "diagnosis";
      id: string;
      /**
       * A crash or failed install, explained.
       */
      diagnosis: {
        /**
         * Short: "It ran out of memory".
         */
        title: string;
        /**
         * What happened and what to do, in plain words.
         */
        explanation: string;
        /**
         * What Raptr can do about it with one press.
         */
        fix:
          | (
              | {
                  kind: "raise_memory";
                  mb: number;
                  more_mb: number;
                }
              | {
                  kind: "use_java";
                  major: number;
                }
              | {
                  kind: "install_addon";
                  addon_kind: "plugin" | "mod" | "datapack";
                  project: string;
                  name: string;
                }
              | {
                  kind: "disable_addon";
                  addon_kind: "plugin" | "mod" | "datapack";
                  file: string;
                }
              | {
                  kind: "pick_free_port";
                  port: number;
                }
              | {
                  kind: "accept_eula";
                }
              | {
                  kind: "restore_backup";
                  name: string;
                }
            )
          | null;
        /**
         * The fix as a button would say it.
         */
        fix_label: string | null;
        /**
         * The log lines that gave it away.
         */
        details: string[];
      } | null;
    }
  | {
      type: "activity";
      id: string;
    }
  | {
      type: "db_host_state";
      id: string;
      /**
       * What a database host is doing.
       */
      state: ("stopped" | "starting" | "running" | "stopping") | "failed" | "data_gone" | "no_engine";
      error: string | null;
    }
  | {
      type: "db_host_stats";
      id: string;
      /**
       * How a database host is doing. Numbers it couldn't read (it isn't running, or the
       * engine didn't say) are empty.
       */
      metrics: {
        id: string;
        /**
         * What a database host is doing.
         */
        state: ("stopped" | "starting" | "running" | "stopping") | "failed" | "data_gone" | "no_engine";
        /**
         * When it started (RFC 3339), while it runs.
         */
        started_at: string | null;
        /**
         * Share of the whole computer's CPU, 0 to 100.
         */
        cpu_percent: number | null;
        memory_mb: number | null;
        /**
         * The most memory it may use.
         */
        memory_limit_mb: number;
        /**
         * What its volume (its data) takes on disk.
         */
        volume_bytes: number | null;
        /**
         * Free space on the container engine's disk, where the volume lives.
         */
        disk_free_bytes: number | null;
        disk_total_bytes: number | null;
        /**
         * Open connections (not counting Raptr's own check).
         */
        connections: number | null;
        /**
         * The most connections it takes.
         */
        max_connections: number | null;
        /**
         * Each database's size, as last read.
         *
         * Items: One database's size.
         */
        databases: {
          /**
           * Its name in the engine.
           */
          name: string;
          size_bytes: number;
        }[];
        /**
         * When these were read (RFC 3339).
         */
        at: string;
      };
    }
  | {
      type: "database_job";
      /**
       * An import or export, and how far it's got.
       */
      job: {
        /**
         * Pass it to database_job_cancel.
         */
        job: number;
        /**
         * The database's id (for a backup, the host's).
         */
        database: string;
        kind: ("import" | "export") | "backup";
        /**
         * The file it reads (import) or writes (export); for a backup, its note.
         */
        file: string;
        /**
         * What it's doing now: "Backing up first…", "Importing…".
         */
        step: string;
        /**
         * Bytes of the file read (import) or written (export) so far.
         */
        done: number;
        /**
         * The file's size, for an import.
         */
        total: number | null;
        state: "running" | "done" | "failed" | "cancelled";
        /**
         * Why it failed, or what happened after a cancel or failure.
         */
        error: string | null;
      };
    }
  | {
      type: "db_alert";
      id: string;
      /**
       * What a database host alert is about.
       */
      kind: "down" | "disk" | "connections" | "backup";
      text: string;
      ok: boolean;
    }
  | {
      type: "machines_changed";
    }
  | {
      type: "machine_output";
      machine: string;
      line: string;
    }
  | {
      type: "link_changed";
    }
  | {
      type: "lagged";
      missed: number;
    };

/** Every method: its parameters and result. */
export interface Methods {
  hello: { params: HelloParams; result: HelloResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  show_window: { params: ShowWindowParams; result: ShowWindowResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  handoff: { params: HandoffParams; result: HandoffResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  list_servers: { params: ListServersParams; result: ListServersResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  server_status: { params: ServerStatusParams; result: ServerStatusResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  eggs_search: { params: EggsSearchParams; result: EggsSearchResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  versions: { params: VersionsParams; result: VersionsResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  create_server: { params: CreateServerParams; result: CreateServerResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  import_server: { params: ImportServerParams; result: ImportServerResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  modpacks_search: { params: ModpacksSearchParams; result: ModpacksSearchResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  modpack_versions: { params: ModpackVersionsParams; result: ModpackVersionsResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  modpack_plan: { params: ModpackPlanParams; result: ModpackPlanResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  modpack_create: { params: ModpackCreateParams; result: ModpackCreateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  egg_import: { params: EggImportParams; result: EggImportResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  egg_export: { params: EggExportParams; result: EggExportResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  delete_server: { params: DeleteServerParams; result: DeleteServerResult; readOnly: false; destructive: true; permission: "delete"; localOnly: false };
  start: { params: StartParams; result: StartResult; readOnly: false; destructive: false; permission: "power"; localOnly: false };
  start_without_databases: { params: StartWithoutDatabasesParams; result: StartWithoutDatabasesResult; readOnly: false; destructive: false; permission: "power"; localOnly: false };
  stop: { params: StopParams; result: StopResult; readOnly: false; destructive: false; permission: "power"; localOnly: false };
  restart: { params: RestartParams; result: RestartResult; readOnly: false; destructive: false; permission: "power"; localOnly: false };
  kill: { params: KillParams; result: KillResult; readOnly: false; destructive: false; permission: "kill"; localOnly: false };
  send_command: { params: SendCommandParams; result: SendCommandResult; readOnly: false; destructive: false; permission: "console.send"; localOnly: false };
  console_tail: { params: ConsoleTailParams; result: ConsoleTailResult; readOnly: true; destructive: false; permission: "console.read"; localOnly: false };
  list_files: { params: ListFilesParams; result: ListFilesResult; readOnly: true; destructive: false; permission: "files.read"; localOnly: false };
  read_file: { params: ReadFileParams; result: ReadFileResult; readOnly: true; destructive: false; permission: "files.read"; localOnly: false };
  write_file: { params: WriteFileParams; result: WriteFileResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  delete_file: { params: DeleteFileParams; result: DeleteFileResult; readOnly: false; destructive: true; permission: "files.write"; localOnly: false };
  addons_search: { params: AddonsSearchParams; result: AddonsSearchResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  addon_project: { params: AddonProjectParams; result: AddonProjectResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  addon_categories: { params: AddonCategoriesParams; result: AddonCategoriesResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  addons_install: { params: AddonsInstallParams; result: AddonsInstallResult; readOnly: false; destructive: false; permission: "addons"; localOnly: false };
  addons_list: { params: AddonsListParams; result: AddonsListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  game_mods_search: { params: GameModsSearchParams; result: GameModsSearchResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  game_mods_list: { params: GameModsListParams; result: GameModsListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  game_mods_install: { params: GameModsInstallParams; result: GameModsInstallResult; readOnly: false; destructive: false; permission: "addons"; localOnly: false };
  game_mods_remove: { params: GameModsRemoveParams; result: GameModsRemoveResult; readOnly: false; destructive: true; permission: "addons"; localOnly: false };
  game_worlds_list: { params: GameWorldsListParams; result: GameWorldsListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  game_world_switch: { params: GameWorldSwitchParams; result: GameWorldSwitchResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  game_world_delete: { params: GameWorldDeleteParams; result: GameWorldDeleteResult; readOnly: false; destructive: true; permission: "files.write"; localOnly: false };
  workshop_list: { params: WorkshopListParams; result: WorkshopListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  workshop_set: { params: WorkshopSetParams; result: WorkshopSetResult; readOnly: false; destructive: false; permission: "addons"; localOnly: false };
  db_hosts_list: { params: DbHostsListParams; result: DbHostsListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_create: { params: DbHostCreateParams; result: DbHostCreateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_power: { params: DbHostPowerParams; result: DbHostPowerResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_settings: { params: DbHostSettingsParams; result: DbHostSettingsResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_delete: { params: DbHostDeleteParams; result: DbHostDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  db_host_logs: { params: DbHostLogsParams; result: DbHostLogsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_keep_data: { params: DbHostKeepDataParams; result: DbHostKeepDataResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_reach: { params: DbHostReachParams; result: DbHostReachResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_reach_set: { params: DbHostReachSetParams; result: DbHostReachSetResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_ca: { params: DbHostCaParams; result: DbHostCaResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_backups: { params: DbHostBackupsParams; result: DbHostBackupsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_backup: { params: DbHostBackupParams; result: DbHostBackupResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_restore: { params: DbHostRestoreParams; result: DbHostRestoreResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  db_host_updates: { params: DbHostUpdatesParams; result: DbHostUpdatesResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_update: { params: DbHostUpdateParams; result: DbHostUpdateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_go_back: { params: DbHostGoBackParams; result: DbHostGoBackResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  databases_list: { params: DatabasesListParams; result: DatabasesListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_create: { params: DatabaseCreateParams; result: DatabaseCreateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_delete: { params: DatabaseDeleteParams; result: DatabaseDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  database_link: { params: DatabaseLinkParams; result: DatabaseLinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_unlink: { params: DatabaseUnlinkParams; result: DatabaseUnlinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_connection: { params: DatabaseConnectionParams; result: DatabaseConnectionResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_password: { params: DatabasePasswordParams; result: DatabasePasswordResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_password_rotate: { params: DatabasePasswordRotateParams; result: DatabasePasswordRotateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_plugins: { params: DatabasePluginsParams; result: DatabasePluginsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_use_plugin: { params: DatabaseUsePluginParams; result: DatabaseUsePluginResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_backups: { params: DatabaseBackupsParams; result: DatabaseBackupsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_restore: { params: DatabaseRestoreParams; result: DatabaseRestoreResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  database_import: { params: DatabaseImportParams; result: DatabaseImportResult; readOnly: false; destructive: true; permission: "admin"; localOnly: true };
  database_export: { params: DatabaseExportParams; result: DatabaseExportResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  database_jobs: { params: DatabaseJobsParams; result: DatabaseJobsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_job_cancel: { params: DatabaseJobCancelParams; result: DatabaseJobCancelResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  db_host_metrics: { params: DbHostMetricsParams; result: DbHostMetricsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  db_host_activity: { params: DbHostActivityParams; result: DbHostActivityResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_tables: { params: DatabaseTablesParams; result: DatabaseTablesResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_table: { params: DatabaseTableParams; result: DatabaseTableResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_rows: { params: DatabaseRowsParams; result: DatabaseRowsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_row_save: { params: DatabaseRowSaveParams; result: DatabaseRowSaveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_row_delete: { params: DatabaseRowDeleteParams; result: DatabaseRowDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  database_query: { params: DatabaseQueryParams; result: DatabaseQueryResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_queries: { params: DatabaseQueriesParams; result: DatabaseQueriesResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_query_kill: { params: DatabaseQueryKillParams; result: DatabaseQueryKillResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_keys: { params: DatabaseKeysParams; result: DatabaseKeysResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_key: { params: DatabaseKeyParams; result: DatabaseKeyResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_key_set: { params: DatabaseKeySetParams; result: DatabaseKeySetResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_key_delete: { params: DatabaseKeyDeleteParams; result: DatabaseKeyDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  database_documents: { params: DatabaseDocumentsParams; result: DatabaseDocumentsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_document_save: { params: DatabaseDocumentSaveParams; result: DatabaseDocumentSaveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_document_delete: { params: DatabaseDocumentDeleteParams; result: DatabaseDocumentDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  database_find: { params: DatabaseFindParams; result: DatabaseFindResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_reader: { params: DatabaseReaderParams; result: DatabaseReaderResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  database_reader_add: { params: DatabaseReaderAddParams; result: DatabaseReaderAddResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_reader_password: { params: DatabaseReaderPasswordParams; result: DatabaseReaderPasswordResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_reader_rotate: { params: DatabaseReaderRotateParams; result: DatabaseReaderRotateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  database_reader_remove: { params: DatabaseReaderRemoveParams; result: DatabaseReaderRemoveResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  backups_list: { params: BackupsListParams; result: BackupsListResult; readOnly: true; destructive: false; permission: "backups"; localOnly: false };
  backup_create: { params: BackupCreateParams; result: BackupCreateResult; readOnly: false; destructive: false; permission: "backups"; localOnly: false };
  backup_restore: { params: BackupRestoreParams; result: BackupRestoreResult; readOnly: false; destructive: true; permission: "backups.restore"; localOnly: false };
  backup_files: { params: BackupFilesParams; result: BackupFilesResult; readOnly: true; destructive: false; permission: "backups"; localOnly: false };
  backup_restore_files: { params: BackupRestoreFilesParams; result: BackupRestoreFilesResult; readOnly: false; destructive: true; permission: "backups.restore"; localOnly: false };
  backups_overview: { params: BackupsOverviewParams; result: BackupsOverviewResult; readOnly: true; destructive: false; permission: "backups"; localOnly: false };
  backup_settings_set: { params: BackupSettingsSetParams; result: BackupSettingsSetResult; readOnly: false; destructive: false; permission: "backups"; localOnly: false };
  backup_copy: { params: BackupCopyParams; result: BackupCopyResult; readOnly: false; destructive: false; permission: "backups"; localOnly: false };
  backup_label: { params: BackupLabelParams; result: BackupLabelResult; readOnly: false; destructive: false; permission: "backups"; localOnly: false };
  backup_destinations_list: { params: BackupDestinationsListParams; result: BackupDestinationsListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  backup_destination_test: { params: BackupDestinationTestParams; result: BackupDestinationTestResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  backup_destination_save: { params: BackupDestinationSaveParams; result: BackupDestinationSaveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  backup_destination_delete: { params: BackupDestinationDeleteParams; result: BackupDestinationDeleteResult; readOnly: false; destructive: true; permission: "admin"; localOnly: false };
  update_check: { params: UpdateCheckParams; result: UpdateCheckResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  update_server: { params: UpdateServerParams; result: UpdateServerResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  settings_get: { params: SettingsGetParams; result: SettingsGetResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  storage_get: { params: StorageGetParams; result: StorageGetResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  storage_move: { params: StorageMoveParams; result: StorageMoveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  storage_open: { params: StorageOpenParams; result: StorageOpenResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  uninstall_plan: { params: UninstallPlanParams; result: UninstallPlanResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  uninstall: { params: UninstallParams; result: UninstallResult; readOnly: false; destructive: true; permission: "admin"; localOnly: true };
  players_list: { params: PlayersListParams; result: PlayersListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  player_action: { params: PlayerActionParams; result: PlayerActionResult; readOnly: false; destructive: false; permission: "console.send"; localOnly: false };
  worlds_list: { params: WorldsListParams; result: WorldsListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  world_switch: { params: WorldSwitchParams; result: WorldSwitchResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  world_reset: { params: WorldResetParams; result: WorldResetResult; readOnly: false; destructive: true; permission: "files.write"; localOnly: false };
  subscribe: { params: SubscribeParams; result: SubscribeResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  unsubscribe: { params: UnsubscribeParams; result: UnsubscribeResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  world_seed: { params: WorldSeedParams; result: WorldSeedResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  server_settings: { params: ServerSettingsParams; result: ServerSettingsResult; readOnly: true; destructive: false; permission: "settings"; localOnly: false };
  server_settings_set: { params: ServerSettingsSetParams; result: ServerSettingsSetResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  change_version: { params: ChangeVersionParams; result: ChangeVersionResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  reinstall: { params: ReinstallParams; result: ReinstallResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  disk_usage: { params: DiskUsageParams; result: DiskUsageResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  file_create: { params: FileCreateParams; result: FileCreateResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_rename: { params: FileRenameParams; result: FileRenameResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  files_move: { params: FilesMoveParams; result: FilesMoveResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_duplicate: { params: FileDuplicateParams; result: FileDuplicateResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  files_compress: { params: FilesCompressParams; result: FilesCompressResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_extract: { params: FileExtractParams; result: FileExtractResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  files_import: { params: FilesImportParams; result: FilesImportResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  files_export: { params: FilesExportParams; result: FilesExportResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  server_export: { params: ServerExportParams; result: ServerExportResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  export_download: { params: ExportDownloadParams; result: ExportDownloadResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  files_pull: { params: FilesPullParams; result: FilesPullResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  transfers_list: { params: TransfersListParams; result: TransfersListResult; readOnly: true; destructive: false; permission: "files.read"; localOnly: false };
  transfer_cancel: { params: TransferCancelParams; result: TransferCancelResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  sftp_host_key: { params: SftpHostKeyParams; result: SftpHostKeyResult; readOnly: true; destructive: false; permission: "files.write"; localOnly: false };
  files_sftp_import: { params: FilesSftpImportParams; result: FilesSftpImportResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  trash_list: { params: TrashListParams; result: TrashListResult; readOnly: true; destructive: false; permission: "files.read"; localOnly: false };
  trash_restore: { params: TrashRestoreParams; result: TrashRestoreResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  trash_purge: { params: TrashPurgeParams; result: TrashPurgeResult; readOnly: false; destructive: true; permission: "files.write"; localOnly: false };
  trash_empty: { params: TrashEmptyParams; result: TrashEmptyResult; readOnly: false; destructive: true; permission: "files.write"; localOnly: false };
  open_path: { params: OpenPathParams; result: OpenPathResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  backup_delete: { params: BackupDeleteParams; result: BackupDeleteResult; readOnly: false; destructive: true; permission: "backups"; localOnly: false };
  addon_update: { params: AddonUpdateParams; result: AddonUpdateResult; readOnly: false; destructive: false; permission: "addons"; localOnly: false };
  addon_set_enabled: { params: AddonSetEnabledParams; result: AddonSetEnabledResult; readOnly: false; destructive: false; permission: "addons"; localOnly: false };
  addon_remove: { params: AddonRemoveParams; result: AddonRemoveResult; readOnly: false; destructive: true; permission: "addons"; localOnly: false };
  schedules_list: { params: SchedulesListParams; result: SchedulesListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  schedule_templates: { params: ScheduleTemplatesParams; result: ScheduleTemplatesResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  schedule_preview: { params: SchedulePreviewParams; result: SchedulePreviewResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  schedule_save: { params: ScheduleSaveParams; result: ScheduleSaveResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  schedule_set_enabled: { params: ScheduleSetEnabledParams; result: ScheduleSetEnabledResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  schedule_delete: { params: ScheduleDeleteParams; result: ScheduleDeleteResult; readOnly: false; destructive: true; permission: "settings"; localOnly: false };
  schedule_run: { params: ScheduleRunParams; result: ScheduleRunResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  activity_list: { params: ActivityListParams; result: ActivityListResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  activity_export: { params: ActivityExportParams; result: ActivityExportResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  share_log_preview: { params: ShareLogPreviewParams; result: ShareLogPreviewResult; readOnly: true; destructive: false; permission: "console.read"; localOnly: false };
  share_log: { params: ShareLogParams; result: ShareLogResult; readOnly: false; destructive: false; permission: "console.read"; localOnly: false };
  apply_fix: { params: ApplyFixParams; result: ApplyFixResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  ask_ai: { params: AskAiParams; result: AskAiResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  network_info: { params: NetworkInfoParams; result: NetworkInfoResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  connection_test: { params: ConnectionTestParams; result: ConnectionTestResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  router_info: { params: RouterInfoParams; result: RouterInfoResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  playit_share: { params: PlayitShareParams; result: PlayitShareResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  playit_unshare: { params: PlayitUnshareParams; result: PlayitUnshareResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  network_check: { params: NetworkCheckParams; result: NetworkCheckResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  port_check: { params: PortCheckParams; result: PortCheckResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  upnp_mappings: { params: UpnpMappingsParams; result: UpnpMappingsResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  upnp_forward: { params: UpnpForwardParams; result: UpnpForwardResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  upnp_unforward: { params: UpnpUnforwardParams; result: UpnpUnforwardResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  domain_check: { params: DomainCheckParams; result: DomainCheckResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  server_list_ping: { params: ServerListPingParams; result: ServerListPingResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  activity_summary: { params: ActivitySummaryParams; result: ActivitySummaryResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  playit_account: { params: PlayitAccountParams; result: PlayitAccountResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  playit_link: { params: PlayitLinkParams; result: PlayitLinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  playit_cancel_link: { params: PlayitCancelLinkParams; result: PlayitCancelLinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  playit_unlink: { params: PlayitUnlinkParams; result: PlayitUnlinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  settings_set: { params: SettingsSetParams; result: SettingsSetResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  tools_list: { params: ToolsListParams; result: ToolsListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  ai_tools_list: { params: AiToolsListParams; result: AiToolsListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  ai_tool_setup: { params: AiToolSetupParams; result: AiToolSetupResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  container_engines: { params: ContainerEnginesParams; result: ContainerEnginesResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  doctor: { params: DoctorParams; result: DoctorResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  crash_report: { params: CrashReportParams; result: CrashReportResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  crash_dismiss: { params: CrashDismissParams; result: CrashDismissResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  github_status: { params: GithubStatusParams; result: GithubStatusResult; readOnly: true; destructive: false; permission: "admin"; localOnly: false };
  github_connect: { params: GithubConnectParams; result: GithubConnectResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  github_disconnect: { params: GithubDisconnectParams; result: GithubDisconnectResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  blueprint_servers: { params: BlueprintServersParams; result: BlueprintServersResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  blueprint_link: { params: BlueprintLinkParams; result: BlueprintLinkResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_unlink: { params: BlueprintUnlinkParams; result: BlueprintUnlinkResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_status: { params: BlueprintStatusParams; result: BlueprintStatusResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  blueprint_preview: { params: BlueprintPreviewParams; result: BlueprintPreviewResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  blueprint_sync: { params: BlueprintSyncParams; result: BlueprintSyncResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_secret_set: { params: BlueprintSecretSetParams; result: BlueprintSecretSetResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_save: { params: BlueprintSaveParams; result: BlueprintSaveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  blueprint_releases: { params: BlueprintReleasesParams; result: BlueprintReleasesResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  blueprint_pin: { params: BlueprintPinParams; result: BlueprintPinResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_promote: { params: BlueprintPromoteParams; result: BlueprintPromoteResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_create: { params: BlueprintCreateParams; result: BlueprintCreateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  blueprint_network: { params: BlueprintNetworkParams; result: BlueprintNetworkResult; readOnly: true; destructive: false; permission: "status"; localOnly: false };
  blueprint_network_power: { params: BlueprintNetworkPowerParams; result: BlueprintNetworkPowerResult; readOnly: false; destructive: false; permission: "power"; localOnly: false };
  blueprint_dev: { params: BlueprintDevParams; result: BlueprintDevResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  blueprint_settings: { params: BlueprintSettingsParams; result: BlueprintSettingsResult; readOnly: false; destructive: false; permission: "settings"; localOnly: false };
  blueprint_trust: { params: BlueprintTrustParams; result: BlueprintTrustResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  file_upload_begin: { params: FileUploadBeginParams; result: FileUploadBeginResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  staging_upload_begin: { params: StagingUploadBeginParams; result: StagingUploadBeginResult; readOnly: false; destructive: false; permission: "admin"; localOnly: false };
  file_upload_chunk: { params: FileUploadChunkParams; result: FileUploadChunkResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_upload_end: { params: FileUploadEndParams; result: FileUploadEndResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_upload_abort: { params: FileUploadAbortParams; result: FileUploadAbortResult; readOnly: false; destructive: false; permission: "files.write"; localOnly: false };
  file_download: { params: FileDownloadParams; result: FileDownloadResult; readOnly: true; destructive: false; permission: "files.read"; localOnly: false };
  machines_list: { params: MachinesListParams; result: MachinesListResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  machine_add: { params: MachineAddParams; result: MachineAddResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  machine_rename: { params: MachineRenameParams; result: MachineRenameResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  machine_remove: { params: MachineRemoveParams; result: MachineRemoveResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  machine_install: { params: MachineInstallParams; result: MachineInstallResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  machine_start: { params: MachineStartParams; result: MachineStartResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  machine_update: { params: MachineUpdateParams; result: MachineUpdateResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  link_status: { params: LinkStatusParams; result: LinkStatusResult; readOnly: true; destructive: false; permission: "admin"; localOnly: true };
  link_start: { params: LinkStartParams; result: LinkStartResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  link_confirm: { params: LinkConfirmParams; result: LinkConfirmResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  link_cancel: { params: LinkCancelParams; result: LinkCancelResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
  unlink: { params: UnlinkParams; result: UnlinkResult; readOnly: false; destructive: false; permission: "admin"; localOnly: true };
}

export type MethodName = keyof Methods;

export const METHOD_NAMES = ["hello","show_window","handoff","list_servers","server_status","eggs_search","versions","create_server","import_server","modpacks_search","modpack_versions","modpack_plan","modpack_create","egg_import","egg_export","delete_server","start","start_without_databases","stop","restart","kill","send_command","console_tail","list_files","read_file","write_file","delete_file","addons_search","addon_project","addon_categories","addons_install","addons_list","game_mods_search","game_mods_list","game_mods_install","game_mods_remove","game_worlds_list","game_world_switch","game_world_delete","workshop_list","workshop_set","db_hosts_list","db_host_create","db_host_power","db_host_settings","db_host_delete","db_host_logs","db_host_keep_data","db_host_reach","db_host_reach_set","db_host_ca","db_host_backups","db_host_backup","db_host_restore","db_host_updates","db_host_update","db_host_go_back","databases_list","database_create","database_delete","database_link","database_unlink","database_connection","database_password","database_password_rotate","database_plugins","database_use_plugin","database_backups","database_restore","database_import","database_export","database_jobs","database_job_cancel","db_host_metrics","db_host_activity","database_tables","database_table","database_rows","database_row_save","database_row_delete","database_query","database_queries","database_query_kill","database_keys","database_key","database_key_set","database_key_delete","database_documents","database_document_save","database_document_delete","database_find","database_reader","database_reader_add","database_reader_password","database_reader_rotate","database_reader_remove","backups_list","backup_create","backup_restore","backup_files","backup_restore_files","backups_overview","backup_settings_set","backup_copy","backup_label","backup_destinations_list","backup_destination_test","backup_destination_save","backup_destination_delete","update_check","update_server","settings_get","storage_get","storage_move","storage_open","uninstall_plan","uninstall","players_list","player_action","worlds_list","world_switch","world_reset","subscribe","unsubscribe","world_seed","server_settings","server_settings_set","change_version","reinstall","disk_usage","file_create","file_rename","files_move","file_duplicate","files_compress","file_extract","files_import","files_export","server_export","export_download","files_pull","transfers_list","transfer_cancel","sftp_host_key","files_sftp_import","trash_list","trash_restore","trash_purge","trash_empty","open_path","backup_delete","addon_update","addon_set_enabled","addon_remove","schedules_list","schedule_templates","schedule_preview","schedule_save","schedule_set_enabled","schedule_delete","schedule_run","activity_list","activity_export","share_log_preview","share_log","apply_fix","ask_ai","network_info","connection_test","router_info","playit_share","playit_unshare","network_check","port_check","upnp_mappings","upnp_forward","upnp_unforward","domain_check","server_list_ping","activity_summary","playit_account","playit_link","playit_cancel_link","playit_unlink","settings_set","tools_list","ai_tools_list","ai_tool_setup","container_engines","doctor","crash_report","crash_dismiss","github_status","github_connect","github_disconnect","blueprint_servers","blueprint_link","blueprint_unlink","blueprint_status","blueprint_preview","blueprint_sync","blueprint_secret_set","blueprint_save","blueprint_releases","blueprint_pin","blueprint_promote","blueprint_create","blueprint_network","blueprint_network_power","blueprint_dev","blueprint_settings","blueprint_trust","file_upload_begin","staging_upload_begin","file_upload_chunk","file_upload_end","file_upload_abort","file_download","machines_list","machine_add","machine_rename","machine_remove","machine_install","machine_start","machine_update","link_status","link_start","link_confirm","link_cancel","unlink"] as const satisfies readonly MethodName[];

/** What a caller must be allowed to do to call a method (decision 0005's permissions). */
export type Permission = "addons" | "admin" | "backups" | "backups.restore" | "console.read" | "console.send" | "delete" | "files.read" | "files.write" | "kill" | "power" | "settings" | "status";

/** The permission each method needs. */
export const PERMISSIONS: { readonly [M in MethodName]: Methods[M]["permission"] } = {"hello":"status","show_window":"admin","handoff":"admin","list_servers":"status","server_status":"status","eggs_search":"status","versions":"status","create_server":"admin","import_server":"admin","modpacks_search":"status","modpack_versions":"status","modpack_plan":"admin","modpack_create":"admin","egg_import":"admin","egg_export":"status","delete_server":"delete","start":"power","start_without_databases":"power","stop":"power","restart":"power","kill":"kill","send_command":"console.send","console_tail":"console.read","list_files":"files.read","read_file":"files.read","write_file":"files.write","delete_file":"files.write","addons_search":"status","addon_project":"status","addon_categories":"status","addons_install":"addons","addons_list":"status","game_mods_search":"status","game_mods_list":"status","game_mods_install":"addons","game_mods_remove":"addons","game_worlds_list":"status","game_world_switch":"settings","game_world_delete":"files.write","workshop_list":"status","workshop_set":"addons","db_hosts_list":"admin","db_host_create":"admin","db_host_power":"admin","db_host_settings":"admin","db_host_delete":"admin","db_host_logs":"admin","db_host_keep_data":"admin","db_host_reach":"admin","db_host_reach_set":"admin","db_host_ca":"admin","db_host_backups":"admin","db_host_backup":"admin","db_host_restore":"admin","db_host_updates":"admin","db_host_update":"admin","db_host_go_back":"admin","databases_list":"admin","database_create":"admin","database_delete":"admin","database_link":"admin","database_unlink":"admin","database_connection":"admin","database_password":"admin","database_password_rotate":"admin","database_plugins":"admin","database_use_plugin":"admin","database_backups":"admin","database_restore":"admin","database_import":"admin","database_export":"admin","database_jobs":"admin","database_job_cancel":"admin","db_host_metrics":"admin","db_host_activity":"admin","database_tables":"admin","database_table":"admin","database_rows":"admin","database_row_save":"admin","database_row_delete":"admin","database_query":"admin","database_queries":"admin","database_query_kill":"admin","database_keys":"admin","database_key":"admin","database_key_set":"admin","database_key_delete":"admin","database_documents":"admin","database_document_save":"admin","database_document_delete":"admin","database_find":"admin","database_reader":"admin","database_reader_add":"admin","database_reader_password":"admin","database_reader_rotate":"admin","database_reader_remove":"admin","backups_list":"backups","backup_create":"backups","backup_restore":"backups.restore","backup_files":"backups","backup_restore_files":"backups.restore","backups_overview":"backups","backup_settings_set":"backups","backup_copy":"backups","backup_label":"backups","backup_destinations_list":"admin","backup_destination_test":"admin","backup_destination_save":"admin","backup_destination_delete":"admin","update_check":"status","update_server":"settings","settings_get":"admin","storage_get":"admin","storage_move":"admin","storage_open":"admin","uninstall_plan":"admin","uninstall":"admin","players_list":"status","player_action":"console.send","worlds_list":"status","world_switch":"settings","world_reset":"files.write","subscribe":"status","unsubscribe":"status","world_seed":"settings","server_settings":"settings","server_settings_set":"settings","change_version":"settings","reinstall":"settings","disk_usage":"status","file_create":"files.write","file_rename":"files.write","files_move":"files.write","file_duplicate":"files.write","files_compress":"files.write","file_extract":"files.write","files_import":"admin","files_export":"admin","server_export":"admin","export_download":"admin","files_pull":"files.write","transfers_list":"files.read","transfer_cancel":"files.write","sftp_host_key":"files.write","files_sftp_import":"files.write","trash_list":"files.read","trash_restore":"files.write","trash_purge":"files.write","trash_empty":"files.write","open_path":"admin","backup_delete":"backups","addon_update":"addons","addon_set_enabled":"addons","addon_remove":"addons","schedules_list":"status","schedule_templates":"status","schedule_preview":"status","schedule_save":"settings","schedule_set_enabled":"settings","schedule_delete":"settings","schedule_run":"settings","activity_list":"status","activity_export":"status","share_log_preview":"console.read","share_log":"console.read","apply_fix":"settings","ask_ai":"admin","network_info":"status","connection_test":"status","router_info":"admin","playit_share":"settings","playit_unshare":"settings","network_check":"status","port_check":"status","upnp_mappings":"admin","upnp_forward":"settings","upnp_unforward":"settings","domain_check":"status","server_list_ping":"status","activity_summary":"status","playit_account":"admin","playit_link":"admin","playit_cancel_link":"admin","playit_unlink":"admin","settings_set":"admin","tools_list":"admin","ai_tools_list":"admin","ai_tool_setup":"admin","container_engines":"admin","doctor":"admin","crash_report":"admin","crash_dismiss":"admin","github_status":"admin","github_connect":"admin","github_disconnect":"admin","blueprint_servers":"status","blueprint_link":"settings","blueprint_unlink":"settings","blueprint_status":"status","blueprint_preview":"status","blueprint_sync":"settings","blueprint_secret_set":"settings","blueprint_save":"admin","blueprint_releases":"status","blueprint_pin":"settings","blueprint_promote":"settings","blueprint_create":"admin","blueprint_network":"status","blueprint_network_power":"power","blueprint_dev":"admin","blueprint_settings":"settings","blueprint_trust":"admin","file_upload_begin":"files.write","staging_upload_begin":"admin","file_upload_chunk":"files.write","file_upload_end":"files.write","file_upload_abort":"files.write","file_download":"files.read","machines_list":"admin","machine_add":"admin","machine_rename":"admin","machine_remove":"admin","machine_install":"admin","machine_start":"admin","machine_update":"admin","link_status":"admin","link_start":"admin","link_confirm":"admin","link_cancel":"admin","unlink":"admin"};

/** Methods that need the computer the person is sitting at (they open an app or a
 * window there, or take a path on it): hidden for a machine reached over the network. */
export const LOCAL_ONLY: ReadonlySet<MethodName> = new Set<MethodName>(["show_window","handoff","import_server","egg_import","database_import","database_export","storage_get","storage_move","storage_open","uninstall_plan","uninstall","files_import","files_export","open_path","ask_ai","tools_list","ai_tools_list","ai_tool_setup","blueprint_save","blueprint_dev","machines_list","machine_add","machine_rename","machine_remove","machine_install","machine_start","machine_update","link_status","link_start","link_confirm","link_cancel","unlink"]);

/** How many minor versions an app and an engine may be apart (see `compatible`). */
export const COMPAT_MINOR_SKEW = 1;

/** The engine's worked examples of the version rule: [app, engine, result]. */
export const COMPAT_EXAMPLES: readonly (readonly [string, string, "ok" | "update_engine" | "update_app"])[] = [["0.1.0","0.1.0","ok"],["0.1.3","0.1.0","ok"],["0.2.0","0.1.5","ok"],["0.1.0","0.2.0","ok"],["0.3.0","0.1.9","update_engine"],["0.1.0","0.3.0","update_app"],["1.0.0","0.9.0","update_engine"],["0.9.0","1.0.0","update_app"],["0.2.0-rc.1","0.1.0","ok"],["v0.4.0","0.2.0","update_engine"],["0.1.0","nonsense","update_engine"],["dev","0.1.0","ok"]];
