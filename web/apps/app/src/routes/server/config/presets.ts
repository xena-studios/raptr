// Presets that tune a Minecraft server for how it's used: how far players see, how far
// the world moves around them, how many mobs there are and how soon far-off ones fall
// asleep, and Paper's lighter ways of doing the same work. Each says exactly what it
// changes, file by file; settings a server doesn't have (no Paper, or a file not made
// yet) are skipped. Nothing here changes how farms, redstone timing or villagers play,
// except where a setting says so.
import { Feather, Gauge, Sparkles, Users } from "lucide-react";

export type ConfigPath =
  | "server.properties"
  | "spigot.yml"
  | "bukkit.yml"
  | "config/paper-world-defaults.yml";

export const PRESET_FILES: ConfigPath[] = [
  "server.properties",
  "spigot.yml",
  "bukkit.yml",
  "config/paper-world-defaults.yml",
];

export interface Tunable {
  id: string;
  file: ConfigPath;
  /** The key (server.properties) or `a.b.c` path (YAML). */
  key: string;
  label: string;
}

const spigot = (key: string) => `world-settings.default.${key}`;

/** Everything a preset sets, in the order the preview shows it. */
export const TUNABLES: Tunable[] = [
  { id: "view", file: "server.properties", key: "view-distance", label: "View distance" },
  {
    id: "sim",
    file: "server.properties",
    key: "simulation-distance",
    label: "Simulation distance",
  },
  {
    id: "broadcast",
    file: "server.properties",
    key: "entity-broadcast-range-percentage",
    label: "How far away mobs are seen (%)",
  },
  {
    id: "spawnRange",
    file: "spigot.yml",
    key: spigot("mob-spawn-range"),
    label: "Mobs spawn within (chunks)",
  },
  {
    id: "actAnimals",
    file: "spigot.yml",
    key: spigot("entity-activation-range.animals"),
    label: "Animals wake up within (blocks)",
  },
  {
    id: "actMonsters",
    file: "spigot.yml",
    key: spigot("entity-activation-range.monsters"),
    label: "Monsters wake up within (blocks)",
  },
  {
    id: "actRaiders",
    file: "spigot.yml",
    key: spigot("entity-activation-range.raiders"),
    label: "Raiders wake up within (blocks)",
  },
  {
    id: "actMisc",
    file: "spigot.yml",
    key: spigot("entity-activation-range.misc"),
    label: "Items and the rest wake up within (blocks)",
  },
  {
    id: "actWater",
    file: "spigot.yml",
    key: spigot("entity-activation-range.water"),
    label: "Fish and squid wake up within (blocks)",
  },
  {
    id: "actVillagers",
    file: "spigot.yml",
    key: spigot("entity-activation-range.villagers"),
    label: "Villagers wake up within (blocks)",
  },
  {
    id: "mergeItem",
    file: "spigot.yml",
    key: spigot("merge-radius.item"),
    label: "Dropped items stack within (blocks)",
  },
  {
    id: "mergeExp",
    file: "spigot.yml",
    key: spigot("merge-radius.exp"),
    label: "Experience orbs merge within (blocks)",
  },
  {
    id: "monsters",
    file: "bukkit.yml",
    key: "spawn-limits.monsters",
    label: "Most monsters per player",
  },
  {
    id: "animals",
    file: "bukkit.yml",
    key: "spawn-limits.animals",
    label: "Most animals per player",
  },
  {
    id: "waterAnimals",
    file: "bukkit.yml",
    key: "spawn-limits.water-animals",
    label: "Most squid and dolphins per player",
  },
  {
    id: "waterAmbient",
    file: "bukkit.yml",
    key: "spawn-limits.water-ambient",
    label: "Most fish per player",
  },
  { id: "ambient", file: "bukkit.yml", key: "spawn-limits.ambient", label: "Most bats per player" },
  {
    id: "explosions",
    file: "config/paper-world-defaults.yml",
    key: "environment.optimize-explosions",
    label: "Faster explosions",
  },
  {
    id: "collisions",
    file: "config/paper-world-defaults.yml",
    key: "collisions.max-entity-collisions",
    label: "Most mobs one mob pushes at once",
  },
  {
    id: "redstone",
    file: "config/paper-world-defaults.yml",
    key: "misc.redstone-implementation",
    label: "Redstone engine (Alternate Current is faster)",
  },
  {
    id: "grass",
    file: "config/paper-world-defaults.yml",
    key: "tick-rates.grass-spread",
    label: "Grass spreads every (ticks)",
  },
  {
    id: "armorStands",
    file: "config/paper-world-defaults.yml",
    key: "entities.armor-stands.do-collision-entity-lookups",
    label: "Armor stands check what bumps them",
  },
  {
    id: "autosave",
    file: "config/paper-world-defaults.yml",
    key: "chunks.max-auto-save-chunks-per-tick",
    label: "Most chunks saved per tick",
  },
  {
    id: "unloaded",
    file: "config/paper-world-defaults.yml",
    key: "chunks.prevent-moving-into-unloaded-chunks",
    label: "Stop players outrunning the world loading",
  },
];

export interface Preset {
  id: string;
  name: string;
  icon: typeof Gauge;
  /** Who it's for, in a line. */
  summary: string;
  values: Record<string, string>;
}

/** Minecraft's, Spigot's and Paper's own defaults for every tunable. */
const DEFAULTS: Record<string, string> = {
  view: "10",
  sim: "10",
  broadcast: "100",
  spawnRange: "8",
  actAnimals: "32",
  actMonsters: "32",
  actRaiders: "64",
  actMisc: "16",
  actWater: "16",
  actVillagers: "32",
  mergeItem: "2.5",
  mergeExp: "3.0",
  monsters: "70",
  animals: "10",
  waterAnimals: "5",
  waterAmbient: "20",
  ambient: "15",
  explosions: "false",
  collisions: "8",
  redstone: "VANILLA",
  grass: "1",
  armorStands: "true",
  autosave: "24",
  unloaded: "false",
};

export const PRESETS: Preset[] = [
  {
    id: "light",
    name: "Light",
    icon: Feather,
    summary: "A few friends on a laptop or a small computer.",
    values: {
      view: "7",
      sim: "5",
      broadcast: "75",
      spawnRange: "4",
      actAnimals: "16",
      actMonsters: "24",
      actRaiders: "48",
      actMisc: "8",
      actWater: "8",
      actVillagers: "16",
      mergeItem: "3.5",
      mergeExp: "4.0",
      monsters: "50",
      animals: "8",
      waterAnimals: "3",
      waterAmbient: "10",
      ambient: "5",
      explosions: "true",
      collisions: "2",
      redstone: "ALTERNATE_CURRENT",
      grass: "4",
      armorStands: "false",
      autosave: "8",
      unloaded: "true",
    },
  },
  {
    id: "balanced",
    name: "Balanced",
    icon: Gauge,
    summary: "Smooth for most servers, and plays like Minecraft.",
    values: {
      view: "8",
      sim: "6",
      broadcast: "100",
      spawnRange: "6",
      actAnimals: "24",
      actMonsters: "32",
      actRaiders: "48",
      actMisc: "12",
      actWater: "12",
      actVillagers: "24",
      mergeItem: "3.0",
      mergeExp: "4.0",
      monsters: "60",
      animals: "10",
      waterAnimals: "4",
      waterAmbient: "15",
      ambient: "8",
      explosions: "true",
      collisions: "4",
      redstone: "ALTERNATE_CURRENT",
      grass: "2",
      armorStands: "false",
      autosave: "12",
      unloaded: "true",
    },
  },
  {
    id: "busy",
    name: "Busy",
    icon: Users,
    summary: "Lots of players at once, spread around the world.",
    values: {
      view: "6",
      sim: "4",
      broadcast: "80",
      spawnRange: "3",
      actAnimals: "16",
      actMonsters: "24",
      actRaiders: "48",
      actMisc: "8",
      actWater: "8",
      actVillagers: "16",
      mergeItem: "4.0",
      mergeExp: "6.0",
      monsters: "40",
      animals: "8",
      waterAnimals: "3",
      waterAmbient: "8",
      ambient: "3",
      explosions: "true",
      collisions: "2",
      redstone: "ALTERNATE_CURRENT",
      grass: "4",
      armorStands: "false",
      autosave: "6",
      unloaded: "true",
    },
  },
  {
    id: "vanilla",
    name: "Minecraft's defaults",
    icon: Sparkles,
    summary: "Everything back as Minecraft, Spigot and Paper ship it.",
    values: DEFAULTS,
  },
];

/** Two values the same, as numbers when both are ("3" and "3.0"). */
export function same(a: string | undefined, b: string): boolean {
  if (a === undefined) return false;
  const x = Number(a);
  const y = Number(b);
  if (a.trim() !== "" && !Number.isNaN(x) && !Number.isNaN(y)) return x === y;
  return a.trim().toLowerCase() === b.toLowerCase();
}
