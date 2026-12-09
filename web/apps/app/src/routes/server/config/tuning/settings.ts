// Every setting the optimizer can change: what it's called, where it lives, and its
// default. Paper keeps moving settings between files (in config version 32 spigot.yml's
// world settings and bukkit.yml's spawn limits moved into Paper's own files), so each
// setting lists the places it can be, and the first one this server has is used.

export type ConfigPath =
  | "server.properties"
  | "spigot.yml"
  | "bukkit.yml"
  | "config/paper-world-defaults.yml"
  | "config/paper-global.yml"
  | "pufferfish.yml";

export const TUNING_FILES: ConfigPath[] = [
  "server.properties",
  "spigot.yml",
  "bukkit.yml",
  "config/paper-world-defaults.yml",
  "config/paper-global.yml",
  "pufferfish.yml",
];

export const PAPER_WORLD = "config/paper-world-defaults.yml";

export type Group = "distance" | "mobs" | "items" | "blocks" | "safety";

export const GROUPS: { id: Group; title: string }[] = [
  { id: "distance", title: "How far the world loads and moves" },
  { id: "mobs", title: "Mobs" },
  { id: "items", title: "Items and projectiles" },
  { id: "blocks", title: "Blocks, redstone and physics" },
  { id: "safety", title: "Protection" },
];

export type Kind =
  | { type: "number"; min?: number; max?: number; unit?: string; step?: number }
  | { type: "bool" }
  | { type: "choice"; options: [string, string][] }
  /** A despawn range: a number of blocks (written as Paper's long form, horizontal
   *  only, so the vertical range players' AFK spots rely on stays vanilla). */
  | { type: "despawn" };

export interface Where {
  file: ConfigPath;
  /** The key (server.properties) or `a.b.c` path (YAML). */
  path: string;
  /** Values that mean "set somewhere else": the next place is tried first. */
  defer?: string[];
  /** It may be added when missing (an entry in a map). */
  add?: boolean;
  /** Only when Paper's configs aren't there (vanilla, Fabric, Spigot). */
  withoutPaper?: boolean;
}

export interface TuneSetting {
  id: string;
  label: string;
  group: Group;
  kind: Kind;
  where: Where[];
  /** What it is out of the box (Minecraft, Spigot and Paper). */
  initial: string;
}

const PW = PAPER_WORLD;
const SPIGOT = (k: string) => `world-settings.default.${k}`;
const num = (min?: number, max?: number, unit?: string, step?: number): Kind => ({
  type: "number",
  min,
  max,
  unit,
  step,
});
const bool: Kind = { type: "bool" };

/** A spawn limit: bukkit.yml (Paper up to 1.21) or Paper's world config (newer). */
function spawnLimit(
  id: string,
  label: string,
  bukkit: string,
  paper: string,
  initial: string,
): TuneSetting {
  return {
    id,
    label,
    group: "mobs",
    kind: num(0, 200, "per player"),
    where: [
      { file: PW, path: `entities.spawning.spawn-limits.${paper}`, defer: ["-1", "default"] },
      { file: "bukkit.yml", path: `spawn-limits.${bukkit}` },
    ],
    initial,
  };
}

/** How near a player a kind of mob must be to be fully awake. */
function activation(id: string, key: string, label: string, initial: string): TuneSetting {
  return {
    id,
    label,
    group: "mobs",
    kind: num(0, 256, "blocks"),
    where: [
      { file: "spigot.yml", path: SPIGOT(`entity-activation-range.${key}`) },
      { file: PW, path: `entities.activation-range.${key}` },
    ],
    initial,
  };
}

function chunkSaveLimit(entity: string, label: string): TuneSetting {
  return {
    id: `save-${entity}`,
    label: `Most ${label} kept per chunk`,
    group: "items",
    kind: num(-1, 1000),
    where: [{ file: PW, path: `chunks.entity-per-chunk-save-limit.${entity}`, add: true }],
    initial: "-1",
  };
}

function altDespawn(item: string, label: string): TuneSetting {
  return {
    id: `despawn-${item}`,
    label: `${label} on the ground disappear after`,
    group: "items",
    kind: num(0, 6000, "ticks", 20),
    where: [{ file: PW, path: `entities.spawning.alt-item-despawn-rate.items.${item}`, add: true }],
    initial: "6000",
  };
}

export const CHUNK_SAVE_LIMITS: [string, string][] = [
  ["experience_orb", "experience orbs"],
  ["arrow", "arrows"],
  ["trident", "tridents"],
  ["snowball", "snowballs"],
  ["egg", "thrown eggs"],
  ["ender_pearl", "ender pearls"],
  ["fireball", "fireballs"],
  ["small_fireball", "small fireballs"],
  ["wither_skull", "wither skulls"],
  ["area_effect_cloud", "lingering clouds"],
];

export const JUNK_ITEMS: [string, string, number][] = [
  ["cobblestone", "Cobblestone", 600],
  ["cobbled_deepslate", "Cobbled deepslate", 600],
  ["netherrack", "Netherrack", 600],
  ["rotten_flesh", "Rotten flesh", 900],
  ["leather", "Leather", 900],
  ["egg", "Eggs", 900],
  ["feather", "Feathers", 900],
  ["arrow", "Arrows", 900],
  ["bone", "Bones", 1200],
  ["string", "String", 1200],
];

export const SETTINGS: TuneSetting[] = [
  // How far the world loads and moves
  {
    id: "view",
    label: "View distance",
    group: "distance",
    kind: num(3, 32, "chunks"),
    where: [{ file: "server.properties", path: "view-distance" }],
    initial: "10",
  },
  {
    id: "sim",
    label: "Simulation distance",
    group: "distance",
    kind: num(3, 32, "chunks"),
    where: [{ file: "server.properties", path: "simulation-distance" }],
    initial: "10",
  },
  {
    id: "spawnRange",
    label: "Mobs spawn within",
    group: "mobs",
    kind: num(1, 8, "chunks"),
    where: [
      { file: "spigot.yml", path: SPIGOT("mob-spawn-range") },
      { file: PW, path: "entities.spawning.mob-spawn-range" },
    ],
    initial: "8",
  },
  {
    id: "despawnMonster",
    label: "Monsters despawn beyond",
    group: "mobs",
    kind: { type: "despawn" },
    where: [{ file: PW, path: "entities.spawning.despawn-ranges.monster.hard" }],
    initial: "default",
  },
  {
    id: "syncChunks",
    label: "Save chunks before moving on",
    group: "distance",
    kind: bool,
    where: [{ file: "server.properties", path: "sync-chunk-writes", withoutPaper: true }],
    initial: "true",
  },
  {
    id: "preventUnloaded",
    label: "Stop players outrunning the world loading",
    group: "distance",
    kind: bool,
    where: [{ file: PW, path: "chunks.prevent-moving-into-unloaded-chunks" }],
    initial: "false",
  },

  // Mobs
  spawnLimit("monsters", "Most monsters", "monsters", "monster", "70"),
  spawnLimit("animals", "Most animals", "animals", "creature", "10"),
  spawnLimit("bats", "Most bats", "ambient", "ambient", "15"),
  spawnLimit("squid", "Most squid and dolphins", "water-animals", "water_creature", "5"),
  spawnLimit("fish", "Most fish", "water-ambient", "water_ambient", "20"),
  activation("actAnimals", "animals", "Animals wake up within", "32"),
  activation("actMonsters", "monsters", "Monsters wake up within", "32"),
  activation("actRaiders", "raiders", "Raiders wake up within", "64"),
  activation("actMisc", "misc", "Other entities wake up within", "16"),
  activation("actWater", "water", "Fish and squid wake up within", "16"),
  activation("actVillagers", "villagers", "Villagers wake up within", "32"),
  activation("actFlying", "flying-monsters", "Flying monsters wake up within", "32"),
  {
    id: "villagersAsleep",
    label: "Villagers far from players keep working",
    group: "mobs",
    kind: bool,
    where: [
      { file: "spigot.yml", path: SPIGOT("entity-activation-range.tick-inactive-villagers") },
      { file: PW, path: "entities.activation-range.tick-inactive-villagers" },
    ],
    initial: "true",
  },
  {
    id: "collisions",
    label: "Most mobs one mob pushes at once",
    group: "mobs",
    kind: num(0, 24),
    where: [
      { file: PW, path: "collisions.max-entity-collisions" },
      { file: "spigot.yml", path: SPIGOT("max-entity-collisions") },
    ],
    initial: "8",
  },
  {
    id: "climbing",
    label: "Climbing mobs count toward crowding",
    group: "mobs",
    kind: bool,
    where: [{ file: PW, path: "collisions.fix-climbing-bypassing-cramming-rule" }],
    initial: "false",
  },
  {
    id: "pathfinding",
    label: "Mobs re-plan their path whenever a block changes",
    group: "mobs",
    kind: bool,
    where: [{ file: PW, path: "misc.update-pathfinding-on-block-update" }],
    initial: "true",
  },
  {
    id: "dab",
    label: "Far-off mobs think less often (Pufferfish DAB)",
    group: "mobs",
    kind: bool,
    where: [{ file: "pufferfish.yml", path: "dab.enabled" }],
    initial: "true",
  },

  // Items and projectiles
  {
    id: "mergeItem",
    label: "Dropped items stack within",
    group: "items",
    kind: num(-1, 8, "blocks", 0.5),
    where: [
      { file: "spigot.yml", path: SPIGOT("merge-radius.item") },
      { file: PW, path: "entities.behavior.merge-radius.item" },
    ],
    initial: "0.5",
  },
  {
    id: "mergeExp",
    label: "Experience orbs merge within",
    group: "items",
    kind: num(-1, 8, "blocks", 0.5),
    where: [
      { file: "spigot.yml", path: SPIGOT("merge-radius.exp") },
      { file: PW, path: "entities.behavior.merge-radius.experience" },
    ],
    initial: "-1",
  },
  {
    id: "altDespawn",
    label: "Junk items disappear sooner",
    group: "items",
    kind: bool,
    where: [{ file: PW, path: "entities.spawning.alt-item-despawn-rate.enabled" }],
    initial: "false",
  },
  ...JUNK_ITEMS.map(([item, label]) => altDespawn(item, label)),
  ...CHUNK_SAVE_LIMITS.map(([entity, label]) => chunkSaveLimit(entity, label)),

  // Blocks, redstone and physics
  {
    id: "redstone",
    label: "Redstone engine",
    group: "blocks",
    kind: {
      type: "choice",
      options: [
        ["VANILLA", "Vanilla"],
        ["ALTERNATE_CURRENT", "Alternate Current (fast)"],
        ["EIGENCRAFT", "Eigencraft"],
      ],
    },
    where: [{ file: PW, path: "misc.redstone-implementation" }],
    initial: "VANILLA",
  },
  {
    id: "explosions",
    label: "Faster explosions",
    group: "blocks",
    kind: bool,
    where: [{ file: PW, path: "environment.optimize-explosions" }],
    initial: "false",
  },
  {
    id: "grass",
    label: "Grass and mycelium spread every",
    group: "blocks",
    kind: num(1, 20, "ticks"),
    where: [{ file: PW, path: "tick-rates.grass-spread" }],
    initial: "1",
  },

  // Protection
  {
    id: "mapsVillager",
    label: "Villagers' treasure maps can point to found treasure",
    group: "safety",
    kind: bool,
    where: [{ file: PW, path: "environment.treasure-maps.find-already-discovered.villager-trade" }],
    initial: "false",
  },
  {
    id: "mapsLoot",
    label: "Chest treasure maps can point to found treasure",
    group: "safety",
    kind: {
      type: "choice",
      options: [
        ["default", "Minecraft decides"],
        ["true", "Yes"],
        ["false", "No"],
      ],
    },
    where: [{ file: PW, path: "environment.treasure-maps.find-already-discovered.loot-tables" }],
    initial: "default",
  },
  {
    id: "antiXray",
    label: "Hide ores from X-ray cheats",
    group: "safety",
    kind: bool,
    where: [{ file: PW, path: "anticheat.anti-xray.enabled" }],
    initial: "false",
  },
  {
    id: "lootRefill",
    label: "Dungeon and structure chests refill",
    group: "safety",
    kind: bool,
    where: [{ file: PW, path: "lootables.auto-replenish" }],
    initial: "false",
  },
  {
    id: "bookPage",
    label: "Biggest book page",
    group: "safety",
    kind: num(256, 8192, "bytes"),
    where: [{ file: "config/paper-global.yml", path: "item-validation.book-size.page-max" }],
    initial: "2560",
  },
];

export const BY_ID = new Map(SETTINGS.map((s) => [s.id, s]));
