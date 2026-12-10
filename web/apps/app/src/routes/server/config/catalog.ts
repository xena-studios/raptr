// What server.properties' settings mean, in plain words: a label, a line of help, the
// kind of control, and the group it's shown in. Keys the catalog doesn't know are shown
// too, under "Other", with a control guessed from their value.

export type Group = "gameplay" | "world" | "players" | "performance" | "network" | "other";

export const GROUPS: { id: Group; title: string; description: string }[] = [
  { id: "gameplay", title: "Gameplay", description: "How the game plays for everyone." },
  { id: "world", title: "World", description: "How new worlds are made, and what's in them." },
  { id: "players", title: "Players", description: "Who can join, and what they're allowed." },
  {
    id: "performance",
    title: "Performance",
    description: "How much of the world the server keeps loaded and sends.",
  },
  {
    id: "network",
    title: "Network",
    description: "The server list, connections and remote access.",
  },
  { id: "other", title: "Other", description: "Everything else in server.properties." },
];

export type Kind =
  | { type: "bool" }
  | { type: "number"; min?: number; max?: number; unit?: string }
  | { type: "choice"; options: [value: string, label: string][] }
  | { type: "text"; secret?: boolean };

export interface Setting {
  key: string;
  label: string;
  help?: string;
  group: Group;
  kind: Kind;
  /** Shown even before the server has written it. */
  core?: boolean;
  /** Raptr keeps it in step from another tab: shown, but changed there. */
  managed?: { tab: string; label: string };
  /** Worth a second thought. */
  caution?: string;
}

const bool: Kind = { type: "bool" };
const num = (min?: number, max?: number, unit?: string): Kind => ({
  type: "number",
  min,
  max,
  unit,
});
const text: Kind = { type: "text" };

const GAMEMODES: [string, string][] = [
  ["survival", "Survival"],
  ["creative", "Creative"],
  ["adventure", "Adventure"],
  ["spectator", "Spectator"],
];
const DIFFICULTIES: [string, string][] = [
  ["peaceful", "Peaceful"],
  ["easy", "Easy"],
  ["normal", "Normal"],
  ["hard", "Hard"],
];

export const SETTINGS: Setting[] = [
  // Gameplay
  {
    key: "gamemode",
    label: "Game mode",
    help: "What new players start in.",
    group: "gameplay",
    kind: { type: "choice", options: GAMEMODES },
    core: true,
  },
  {
    key: "force-gamemode",
    label: "Put players back in that mode each time they join",
    group: "gameplay",
    kind: bool,
  },
  {
    key: "difficulty",
    label: "Difficulty",
    group: "gameplay",
    kind: { type: "choice", options: DIFFICULTIES },
    core: true,
  },
  {
    key: "hardcore",
    label: "Hardcore",
    help: "Hard, and players who die become spectators.",
    group: "gameplay",
    kind: bool,
    core: true,
  },
  { key: "pvp", label: "Players can hurt each other", group: "gameplay", kind: bool, core: true },
  {
    key: "allow-flight",
    label: "Allow flying in survival",
    help: "Needed by some mods and plugins (jetpacks, gliders); otherwise fliers are kicked.",
    group: "gameplay",
    kind: bool,
  },
  {
    key: "spawn-protection",
    label: "Spawn protection",
    help: "Blocks around spawn only operators can change. 0 turns it off.",
    group: "gameplay",
    kind: num(0, 1000, "blocks"),
  },
  { key: "spawn-monsters", label: "Monsters spawn", group: "gameplay", kind: bool },
  { key: "spawn-animals", label: "Animals spawn", group: "gameplay", kind: bool },
  { key: "spawn-npcs", label: "Villagers spawn", group: "gameplay", kind: bool },
  {
    key: "enable-command-block",
    label: "Command blocks work",
    group: "gameplay",
    kind: bool,
  },
  // Bedrock
  { key: "allow-cheats", label: "Allow cheats (commands)", group: "gameplay", kind: bool },

  // World
  {
    key: "level-name",
    label: "World",
    group: "world",
    kind: text,
    managed: { tab: "worlds", label: "Switch it in Worlds" },
  },
  {
    key: "level-seed",
    label: "Seed for new worlds",
    help: "Empty for a random one. Worlds already made don't change.",
    group: "world",
    kind: text,
    core: true,
  },
  {
    key: "level-type",
    label: "World type",
    help: "For worlds made from now on.",
    group: "world",
    kind: {
      type: "choice",
      options: [
        ["minecraft:normal", "Normal"],
        ["minecraft:flat", "Superflat"],
        ["minecraft:large_biomes", "Large biomes"],
        ["minecraft:amplified", "Amplified"],
        ["minecraft:single_biome_surface", "Single biome"],
      ],
    },
  },
  {
    key: "generate-structures",
    label: "Villages, temples and other structures",
    group: "world",
    kind: bool,
  },
  {
    key: "allow-nether",
    label: "The Nether",
    help: "Portals to it work.",
    group: "world",
    kind: bool,
  },
  {
    key: "max-world-size",
    label: "World border",
    help: "How far from the middle the world goes, in blocks.",
    group: "world",
    kind: num(1, 29999984, "blocks"),
  },
  {
    key: "generator-settings",
    label: "Generator settings",
    help: "JSON for Superflat and other custom worlds.",
    group: "world",
    kind: text,
  },

  // Players
  {
    key: "max-players",
    label: "Most players at once",
    group: "players",
    kind: num(1, 1000),
    core: true,
  },
  {
    key: "white-list",
    label: "Whitelist",
    group: "players",
    kind: bool,
    managed: { tab: "players", label: "Turn it on or off in Players" },
  },
  {
    key: "allow-list",
    label: "Allowlist",
    group: "players",
    kind: bool,
    managed: { tab: "players", label: "Turn it on or off in Players" },
  },
  {
    key: "enforce-whitelist",
    label: "Kick people who aren't on the whitelist when it's turned on",
    group: "players",
    kind: bool,
  },
  {
    key: "online-mode",
    label: "Check accounts with Mojang",
    help: "Only real Minecraft accounts can join, as themselves.",
    caution:
      "Turned off, anyone can join under any name, an operator's included. Only for servers behind a proxy (Velocity, BungeeCord).",
    group: "players",
    kind: bool,
    core: true,
  },
  {
    key: "enforce-secure-profile",
    label: "Only players with signed chat",
    group: "players",
    kind: bool,
  },
  {
    key: "player-idle-timeout",
    label: "Kick idle players after",
    help: "0 never kicks them.",
    group: "players",
    kind: num(0, 10000, "minutes"),
  },
  {
    key: "op-permission-level",
    label: "What operators can do",
    group: "players",
    kind: {
      type: "choice",
      options: [
        ["1", "1 · Build in spawn protection"],
        ["2", "2 · Cheat commands, command blocks"],
        ["3", "3 · Kick, ban and make operators"],
        ["4", "4 · Everything, stopping the server too"],
      ],
    },
  },
  {
    key: "function-permission-level",
    label: "What functions can do",
    group: "players",
    kind: {
      type: "choice",
      options: [
        ["1", "1"],
        ["2", "2"],
        ["3", "3"],
        ["4", "4"],
      ],
    },
  },
  {
    key: "hide-online-players",
    label: "Hide who's online in the server list",
    group: "players",
    kind: bool,
  },
  {
    key: "prevent-proxy-connections",
    label: "Turn away players on VPNs",
    group: "players",
    kind: bool,
  },
  {
    key: "default-player-permission-level",
    label: "New players are",
    group: "players",
    kind: {
      type: "choice",
      options: [
        ["visitor", "Visitors"],
        ["member", "Members"],
        ["operator", "Operators"],
      ],
    },
  },

  // Performance
  {
    key: "view-distance",
    label: "View distance",
    help: "How far players see, in chunks. The biggest cost on a busy server.",
    group: "performance",
    kind: num(3, 32, "chunks"),
    core: true,
  },
  {
    key: "simulation-distance",
    label: "Simulation distance",
    help: "How far from players the world moves (mobs, crops, redstone), in chunks.",
    group: "performance",
    kind: num(3, 32, "chunks"),
    core: true,
  },
  {
    key: "tick-distance",
    label: "Simulation distance",
    help: "How far from players the world moves, in chunks.",
    group: "performance",
    kind: num(4, 12, "chunks"),
  },
  {
    key: "entity-broadcast-range-percentage",
    label: "How far away mobs are seen",
    help: "Percent of the usual distance. Lower is lighter on the server.",
    group: "performance",
    kind: num(10, 1000, "%"),
  },
  {
    key: "max-tick-time",
    label: "Stop a frozen server after",
    help: "Milliseconds one tick may take before the server shuts itself down. -1 never.",
    group: "performance",
    kind: num(-1, undefined, "ms"),
  },
  {
    key: "pause-when-empty-seconds",
    label: "Pause the world when nobody's on, after",
    help: "0 never pauses.",
    group: "performance",
    kind: num(0, undefined, "seconds"),
  },
  {
    key: "sync-chunk-writes",
    label: "Save chunks before moving on",
    help: "Safer if the computer loses power; a little slower.",
    group: "performance",
    kind: bool,
  },
  {
    key: "network-compression-threshold",
    label: "Compress packets bigger than",
    help: "In bytes. -1 sends everything uncompressed (best on a local network).",
    group: "performance",
    kind: num(-1, undefined, "bytes"),
  },
  {
    key: "max-chained-neighbor-updates",
    label: "Most chained block updates",
    group: "performance",
    kind: num(-1),
  },
  {
    key: "region-file-compression",
    label: "World file compression",
    group: "performance",
    kind: {
      type: "choice",
      options: [
        ["deflate", "Deflate (usual)"],
        ["lz4", "LZ4 (faster, bigger)"],
        ["none", "None"],
      ],
    },
  },
  {
    key: "max-threads",
    label: "Most threads",
    help: "0 uses them all.",
    group: "performance",
    kind: num(0),
  },

  // Network
  {
    key: "motd",
    label: "Message in the server list",
    help: "§ codes add colour: §a green, §c red, §l bold.",
    group: "network",
    kind: text,
    core: true,
  },
  {
    key: "server-port",
    label: "Port",
    group: "network",
    kind: num(1, 65535),
    managed: { tab: "settings", label: "Raptr sets it from the server's settings" },
  },
  {
    key: "server-portv6",
    label: "IPv6 port",
    group: "network",
    kind: num(1, 65535),
    managed: { tab: "settings", label: "Raptr sets it from the server's settings" },
  },
  {
    key: "server-ip",
    label: "Only listen on this address",
    help: "Empty listens everywhere, which is almost always right.",
    group: "network",
    kind: text,
  },
  { key: "enable-status", label: "Show in server lists", group: "network", kind: bool },
  {
    key: "enable-query",
    label: "Answer server-list sites (GameSpy query)",
    group: "network",
    kind: bool,
  },
  { key: "query.port", label: "Query port", group: "network", kind: num(1, 65535) },
  {
    key: "enable-rcon",
    label: "Remote console (RCON)",
    caution: "Anyone with the password can run any command. Keep its port closed to the internet.",
    group: "network",
    kind: bool,
  },
  { key: "rcon.port", label: "Remote console port (RCON)", group: "network", kind: num(1, 65535) },
  {
    key: "rcon.password",
    label: "Remote console password",
    group: "network",
    kind: { type: "text", secret: true },
  },
  {
    key: "resource-pack",
    label: "Resource pack",
    help: "A link to a .zip players download when they join.",
    group: "network",
    kind: text,
  },
  { key: "resource-pack-sha1", label: "Resource pack SHA-1", group: "network", kind: text },
  {
    key: "require-resource-pack",
    label: "Players must accept the resource pack",
    group: "network",
    kind: bool,
  },
  { key: "resource-pack-prompt", label: "Resource pack message", group: "network", kind: text },
  {
    key: "accepts-transfers",
    label: "Accept players sent from other servers",
    group: "network",
    kind: bool,
  },
  { key: "log-ips", label: "Write players' IP addresses in the log", group: "network", kind: bool },
  {
    key: "texturepack-required",
    label: "Players must accept the texture pack",
    group: "network",
    kind: bool,
  },
];

const BY_KEY = new Map(SETTINGS.map((s) => [s.key, s]));

/** The setting for a key: from the catalog, or guessed from its value. */
export function settingFor(key: string, value: string): Setting {
  const known = BY_KEY.get(key);
  if (known) return known;
  const kind: Kind =
    value === "true" || value === "false" ? bool : /^-?\d+$/.test(value) ? num() : text;
  return { key, label: key, group: "other", kind };
}

/** A value as words: "Survival", "On", "8 chunks". */
export function describeValue(s: Setting, value: string): string {
  if (s.kind.type === "bool") return value === "true" ? "On" : "Off";
  if (s.kind.type === "choice") return s.kind.options.find(([v]) => v === value)?.[1] ?? value;
  if (s.kind.type === "number" && s.kind.unit && value) return `${value} ${s.kind.unit}`;
  if (s.kind.type === "text" && s.kind.secret && value) return "••••••";
  return value || "—";
}
