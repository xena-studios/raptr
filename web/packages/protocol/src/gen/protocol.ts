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
  pid: number;
  data_dir: string;
  methods: string[];
}

/** Bring the Raptr window forward. */
/**
 * No parameters.
 */
export interface ShowWindowParams {}

export interface ShowWindowResult {
  shown: boolean;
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
       * The values it takes, when it's a choice.
       */
      options?: string[];
      required?: boolean;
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

/** Make a new server from an egg (or a preset) and start installing it (downloads happen in the background). Returns its id. Poll server_status until it's "stopped" (installed) or "install_failed". If it has a EULA, show it to the user and only pass accept_eula when they agree. */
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

/** Bring an existing server into Raptr: a server folder on this computer, or a .zip/.tar.gz of one (a Pterodactyl backup, a Raptr export). Raptr detects the type (Paper, Purpur, Spigot, Fabric, Forge, NeoForge, Vanilla, Velocity, Bedrock; other jars run as a custom Java server) and version, copies the files in (never moving the original) with its worlds, plugins, mods and settings, then installs. If it has a EULA, show it to the user and only pass accept_eula when they agree. */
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

/** Import an egg so servers can be made from it: a Pterodactyl or Pelican egg (PTDL_v1/PTDL_v2, JSON or YAML) or a Raptr egg folder, from a path on this computer or an https URL. Returns its egg id for create_server and anything that couldn't be translated. */
export interface EggImportParams {
  /**
   * A file or egg folder on this computer.
   */
  path?: string | null;
  /**
   * An https address of an egg file.
   */
  url?: string | null;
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

/** Start a server. It goes to "starting", then "running" when ready; poll server_status and read console_tail. */
export interface StartParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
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
}

/** Stop a server gracefully (saves the world). It's killed if it hasn't exited in 30 seconds. */
export interface StopParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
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
}

/** Stop a server gracefully, then start it again. */
export interface RestartParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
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
}

/** End a server's process right away. Unsaved changes are lost; use stop unless it's stuck. */
export interface KillParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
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
}

/** Type a command into a running server's console (e.g. "say hi", "op Steve", "whitelist add Alex"). Read the answer with console_tail, passing the returned cursor as since. */
export interface SendCommandParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * One console command, without a leading slash.
   */
  command: string;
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

/** Read a text file in a server's folder (up to 1 MB), e.g. server.properties or logs/latest.log. */
export interface ReadFileParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
  /**
   * The file, relative to the server's folder.
   */
  path: string;
}

export interface ReadFileResult {
  path: string;
  content: string;
}

/** Write a text file in a server's folder (replacing it). Config changes apply on the next start. Stop the server before editing world files. */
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
}

export interface WriteFileResult {
  path: string;
  bytes: number;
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

/** Search Modrinth for plugins, mods or datapacks that fit a server's game version and loader. */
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
   * relevance (default), downloads or updated.
   */
  sort?: "relevance" | "downloads" | "updated";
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
}[];

/** Install an add-on from Modrinth (and what it requires) into a server. Loads on the next start. */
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
  version: string | null;
  /**
   * A newer version for this server.
   */
  update: string | null;
}[];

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
  size: number;
  automatic: boolean;
}[];

/** Back a server up now. A running Minecraft server keeps running while it's copied. */
export interface BackupCreateParams {
  /**
   * The server's id, from list_servers.
   */
  id: string;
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
  size: number;
  automatic: boolean;
}

/** Replace a stopped server's files with a backup (the current files are backed up first). Destructive: ask the user first. */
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
   * Must be true. Ask the user first.
   */
  confirm?: true;
}

export interface BackupRestoreResult {
  restored: string;
}

/** Whether a newer build of the server's game version is out (Paper/Purpur/Folia/Velocity builds, Fabric loader, Forge/NeoForge, Bedrock), and whether a newer game version exists (reported only: changing version is the user's call). Cached for a few hours unless force is true. */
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

/** Change a Minecraft player's access: kick, ban, unban, op, deop, whitelist_add, whitelist_remove, or whitelist_on/whitelist_off (no player). Uses console commands while the server runs and edits its files while it's stopped. Returns outcome (done, unchanged, failed, sent) and the server's message. Bedrock: allowlist and kick only. */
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
   * CPU, memory and player counts (default true).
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
      type: "lagged";
      missed: number;
    };

/** Every method: its parameters and result. */
export interface Methods {
  hello: { params: HelloParams; result: HelloResult; readOnly: true; destructive: false };
  show_window: { params: ShowWindowParams; result: ShowWindowResult; readOnly: false; destructive: false };
  list_servers: { params: ListServersParams; result: ListServersResult; readOnly: true; destructive: false };
  server_status: { params: ServerStatusParams; result: ServerStatusResult; readOnly: true; destructive: false };
  eggs_search: { params: EggsSearchParams; result: EggsSearchResult; readOnly: true; destructive: false };
  versions: { params: VersionsParams; result: VersionsResult; readOnly: true; destructive: false };
  create_server: { params: CreateServerParams; result: CreateServerResult; readOnly: false; destructive: false };
  import_server: { params: ImportServerParams; result: ImportServerResult; readOnly: false; destructive: false };
  egg_import: { params: EggImportParams; result: EggImportResult; readOnly: false; destructive: false };
  egg_export: { params: EggExportParams; result: EggExportResult; readOnly: true; destructive: false };
  delete_server: { params: DeleteServerParams; result: DeleteServerResult; readOnly: false; destructive: true };
  start: { params: StartParams; result: StartResult; readOnly: false; destructive: false };
  stop: { params: StopParams; result: StopResult; readOnly: false; destructive: false };
  restart: { params: RestartParams; result: RestartResult; readOnly: false; destructive: false };
  kill: { params: KillParams; result: KillResult; readOnly: false; destructive: false };
  send_command: { params: SendCommandParams; result: SendCommandResult; readOnly: false; destructive: false };
  console_tail: { params: ConsoleTailParams; result: ConsoleTailResult; readOnly: true; destructive: false };
  list_files: { params: ListFilesParams; result: ListFilesResult; readOnly: true; destructive: false };
  read_file: { params: ReadFileParams; result: ReadFileResult; readOnly: true; destructive: false };
  write_file: { params: WriteFileParams; result: WriteFileResult; readOnly: false; destructive: false };
  delete_file: { params: DeleteFileParams; result: DeleteFileResult; readOnly: false; destructive: true };
  addons_search: { params: AddonsSearchParams; result: AddonsSearchResult; readOnly: true; destructive: false };
  addons_install: { params: AddonsInstallParams; result: AddonsInstallResult; readOnly: false; destructive: false };
  addons_list: { params: AddonsListParams; result: AddonsListResult; readOnly: true; destructive: false };
  backups_list: { params: BackupsListParams; result: BackupsListResult; readOnly: true; destructive: false };
  backup_create: { params: BackupCreateParams; result: BackupCreateResult; readOnly: false; destructive: false };
  backup_restore: { params: BackupRestoreParams; result: BackupRestoreResult; readOnly: false; destructive: true };
  update_check: { params: UpdateCheckParams; result: UpdateCheckResult; readOnly: true; destructive: false };
  update_server: { params: UpdateServerParams; result: UpdateServerResult; readOnly: false; destructive: false };
  settings_get: { params: SettingsGetParams; result: SettingsGetResult; readOnly: true; destructive: false };
  players_list: { params: PlayersListParams; result: PlayersListResult; readOnly: true; destructive: false };
  player_action: { params: PlayerActionParams; result: PlayerActionResult; readOnly: false; destructive: false };
  worlds_list: { params: WorldsListParams; result: WorldsListResult; readOnly: true; destructive: false };
  world_switch: { params: WorldSwitchParams; result: WorldSwitchResult; readOnly: false; destructive: false };
  world_reset: { params: WorldResetParams; result: WorldResetResult; readOnly: false; destructive: true };
  subscribe: { params: SubscribeParams; result: SubscribeResult; readOnly: true; destructive: false };
  world_seed: { params: WorldSeedParams; result: WorldSeedResult; readOnly: false; destructive: false };
}

export type MethodName = keyof Methods;

export const METHOD_NAMES = ["hello","show_window","list_servers","server_status","eggs_search","versions","create_server","import_server","egg_import","egg_export","delete_server","start","stop","restart","kill","send_command","console_tail","list_files","read_file","write_file","delete_file","addons_search","addons_install","addons_list","backups_list","backup_create","backup_restore","update_check","update_server","settings_get","players_list","player_action","worlds_list","world_switch","world_reset","subscribe","world_seed"] as const satisfies readonly MethodName[];
