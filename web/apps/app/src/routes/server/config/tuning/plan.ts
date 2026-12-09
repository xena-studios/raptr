// From a few answers about the server to the settings that suit it. The values follow
// two community guides, YouHaveTrouble's "minecraft-optimization" and Paper Chan's
// optimization guide, and where they disagree it leans to Paper Chan's rule of keeping
// the game playing like Minecraft: farms keep working unless the answers say they don't
// matter. Each change says why, and where the advice comes from.
import {
  Boxes,
  Building2,
  Cpu,
  Globe,
  Hammer,
  HardDrive,
  Laptop,
  Lock,
  type LucideIcon,
  Mountain,
  Server,
  Skull,
  Sprout,
  Swords,
  Tractor,
  User,
  Users,
  UsersRound,
  Zap,
} from "lucide-react";
import { CHUNK_SAVE_LIMITS, JUNK_ITEMS } from "./settings";

export type Kind = "survival" | "skyblock" | "creative" | "minigame" | "lobby";
export type Players = "few" | "some" | "many" | "lots";
export type Machine = "small" | "medium" | "large";
export type Farms = "technical" | "some" | "casual";
export type Mobs = "none" | "few";
export type Audience = "friends" | "public";

export interface Answers {
  kind: Kind;
  players: Players;
  machine: Machine;
  farms: Farms;
  mobs: Mobs;
  audience: Audience;
}

export type Source = "YouHaveTrouble" | "Paper Chan" | "both guides" | "Raptr";

export interface Planned {
  id: string;
  value: string;
  why: string;
  source: Source;
}

export interface Option<T extends string> {
  value: T;
  label: string;
  line: string;
  icon: LucideIcon;
}

export interface Question<K extends keyof Answers = keyof Answers> {
  key: K;
  title: string;
  help: string;
  options: Option<Answers[K]>[];
  /** Asked only for some kinds of server. */
  asks?: (a: Partial<Answers>) => boolean;
}

export const QUESTIONS: Question[] = [
  {
    key: "kind",
    title: "What kind of server is it?",
    help: "This decides the most: a survival world needs mobs and farms that work; a KitPvP arena needs neither.",
    options: [
      {
        value: "survival",
        label: "Survival",
        line: "SMP, towny, a world people live in: farms, villagers, redstone.",
        icon: Mountain,
      },
      {
        value: "skyblock",
        label: "Skyblock or OneBlock",
        line: "Islands in the void, built up from very little.",
        icon: Sprout,
      },
      {
        value: "creative",
        label: "Creative or building",
        line: "Plots and builds; mobs barely matter.",
        icon: Hammer,
      },
      {
        value: "minigame",
        label: "Minigames or PvP",
        line: "KitPvP, Box, duels, Bedwars: small arenas, lots of fighting.",
        icon: Swords,
      },
      {
        value: "lobby",
        label: "Lobby or hub",
        line: "Where players land before a game, behind a proxy.",
        icon: Building2,
      },
    ],
  },
  {
    key: "players",
    title: "How many people play at once, on a busy evening?",
    help: "Every player keeps the world around them loaded and moving, so this sets how far that can reach.",
    options: [
      { value: "few", label: "Up to 10", line: "Friends, a small group.", icon: User },
      { value: "some", label: "10 to 30", line: "A community server.", icon: Users },
      { value: "many", label: "30 to 80", line: "A busy public server.", icon: UsersRound },
      { value: "lots", label: "More than 80", line: "Big; every bit counts.", icon: Globe },
    ],
  },
  {
    key: "machine",
    title: "What does it run on?",
    help: "Minecraft runs the world on one core, so a fast processor matters more than many of them.",
    options: [
      {
        value: "small",
        label: "A laptop or small computer",
        line: "4 cores or fewer, or a shared host.",
        icon: Laptop,
      },
      {
        value: "medium",
        label: "A desktop",
        line: "6 to 8 cores, the server isn't the only thing on it.",
        icon: Cpu,
      },
      {
        value: "large",
        label: "A strong machine",
        line: "A recent fast processor, plenty of memory, mostly for the server.",
        icon: Server,
      },
    ],
  },
  {
    key: "farms",
    title: "How much do players rely on farms and redstone?",
    help: "Most of the saving comes from mobs far from players sleeping, and fewer of them. Big farms notice.",
    asks: (a) => a.kind === "survival" || a.kind === "skyblock",
    options: [
      {
        value: "technical",
        label: "A lot",
        line: "Iron and mob farms, technical redstone: they must work exactly like vanilla.",
        icon: Zap,
      },
      {
        value: "some",
        label: "Some",
        line: "A few farms; slightly smaller yields are fine.",
        icon: Tractor,
      },
      {
        value: "casual",
        label: "Hardly",
        line: "Building and exploring; smoothness matters more than farms.",
        icon: Boxes,
      },
    ],
  },
  {
    key: "mobs",
    title: "Should mobs spawn by themselves?",
    help: "Arenas and lobbies usually don't want monsters wandering in.",
    asks: (a) => a.kind === "minigame" || a.kind === "lobby" || a.kind === "creative",
    options: [
      { value: "none", label: "No", line: "Only mobs your plugins or maps place.", icon: Lock },
      { value: "few", label: "A few", line: "Some animals and monsters around.", icon: Skull },
    ],
  },
  {
    key: "audience",
    title: "Who plays?",
    help: "Public servers get the protections against cheats and crash exploits.",
    options: [
      { value: "friends", label: "People I know", line: "Friends, family, a group.", icon: Users },
      {
        value: "public",
        label: "Anyone",
        line: "It's listed, or the address is shared widely.",
        icon: HardDrive,
      },
    ],
  },
];

/** Every server is asked this many: either farms or mobs is asked, never both. */
export const QUESTION_COUNT = QUESTIONS.length - 1;

/** The questions for these answers so far (some only apply to some servers). */
export function questionsFor(a: Partial<Answers>): Question[] {
  return QUESTIONS.filter((q) => !q.asks || q.asks(a));
}

const LEVEL: Record<Players, number> = { few: 0, some: 1, many: 2, lots: 3 };
const POWER: Record<Machine, number> = { small: 0, medium: 1, large: 2 };

const clamp = (n: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, n));

/** Paper Chan's table: a lower monster cap wants a smaller spawn range, so mobs stay as dense around players. */
function rangeForCap(cap: number): number {
  if (cap >= 70) return 8;
  if (cap >= 56) return 7;
  if (cap >= 42) return 6;
  if (cap >= 28) return 5;
  if (cap >= 14) return 4;
  return 3;
}

/** The plan for these answers. `sim` is a simulation distance chosen instead of the
 *  suggested one: what depends on it (spawn and despawn ranges, how far mobs wake)
 *  follows it. */
export function plan(a: Answers, chosen: { sim?: number } = {}): Planned[] {
  const out: Planned[] = [];
  const add = (id: string, value: string | number, why: string, source: Source) =>
    out.push({ id, value: String(value), why, source });

  // How hard the server is pushed: players against the machine (−2 roomy … 3 strained).
  const load = LEVEL[a.players] - POWER[a.machine];
  const survivalish = a.kind === "survival" || a.kind === "skyblock";
  const farms: Farms = survivalish ? a.farms : "casual";
  const technical = survivalish && farms === "technical";
  const mobs = survivalish ? "few" : a.mobs;

  // Distances
  let sim: number;
  let view: number;
  if (a.kind === "survival") {
    sim = load <= -1 ? 10 : load === 0 ? 8 : load === 1 ? 6 : 5;
    if (farms === "technical") sim = Math.min(10, sim + 2);
    if (farms === "casual") sim = Math.max(5, sim - 1);
    view = Math.max(sim, load <= 0 ? 10 : load === 1 ? 8 : 7);
  } else if (a.kind === "skyblock") {
    sim = load <= 0 ? 6 : 5;
    if (farms === "technical") sim += 2;
    view = Math.max(sim, load <= 0 ? 8 : 6);
  } else if (a.kind === "creative") {
    sim = load <= 0 ? 6 : 4;
    view = load <= 0 ? 10 : load === 1 ? 8 : 7;
  } else if (a.kind === "minigame") {
    sim = load >= 2 ? 3 : 4;
    view = load >= 2 ? 5 : 6;
  } else {
    sim = 3;
    view = 6;
  }
  const live = chosen.sim && chosen.sim >= 3 && chosen.sim <= 32 ? chosen.sim : sim;
  add(
    "sim",
    sim,
    a.kind === "survival" || a.kind === "skyblock"
      ? `The biggest lever there is. ${sim} keeps farms working within ${(sim - 1) * 16} blocks of a player${technical ? ", as big farms need" : ""}.`
      : "Almost nothing needs to move far from players here, so the world only runs close to them.",
    "both guides",
  );
  add(
    "view",
    view,
    view >= 10
      ? "Players see as far as in vanilla; this machine has room for it."
      : "How far players see. It costs memory more than processor; below 5 looks foggy, so it stays above that.",
    "both guides",
  );
  add(
    "syncChunks",
    "false",
    "Saves chunks off the main thread. Paper already does; this is for vanilla, Fabric and Spigot.",
    "YouHaveTrouble",
  );
  add(
    "preventUnloaded",
    "true",
    "Players flying fast wait for the world to load instead of forcing it to load on the spot, which freezes the server.",
    "both guides",
  );

  // Mobs
  let monsters: number;
  let animals: number;
  let squid: number;
  let fish: number;
  if (mobs === "none") {
    monsters = animals = squid = fish = 0;
  } else if (a.kind === "survival") {
    let pct = farms === "technical" ? 100 : farms === "some" ? 80 : 60;
    if (load >= 2 && farms !== "technical") pct -= 10;
    monsters = Math.round((70 * pct) / 100);
    animals = farms === "casual" ? 8 : 10;
    squid = technical ? 5 : 3;
    fish = technical ? 20 : farms === "some" ? 10 : 5;
  } else if (a.kind === "skyblock") {
    monsters = farms === "technical" ? 50 : farms === "some" ? 35 : 28;
    animals = farms === "casual" ? 8 : 10;
    squid = 3;
    fish = 5;
  } else {
    monsters = a.kind === "minigame" ? 15 : a.kind === "lobby" ? 0 : 10;
    animals = a.kind === "lobby" ? 3 : 5;
    squid = 0;
    fish = 0;
  }
  const monsterWhy =
    mobs === "none"
      ? "No mobs spawn on their own; ones placed by plugins and spawners still work."
      : a.kind === "survival" && farms === "technical"
        ? "Kept at vanilla so mob farms yield what players expect."
        : a.kind === "skyblock"
          ? "Islands rarely reach the usual cap, so a lower one costs nothing and saves the work of trying."
          : `About ${Math.round((monsters / 70) * 100)}% of vanilla. Up to half fewer is hardly noticed, and it's the most direct saving.`;
  add("monsters", monsters, monsterWhy, "Paper Chan");
  add(
    "animals",
    animals,
    mobs === "none"
      ? "No animals spawn on their own."
      : "Animals pile up in pens; a little lower keeps that in check.",
    "YouHaveTrouble",
  );
  add("bats", 0, "Bats do nothing for the game; there's no reason to tick them.", "Paper Chan");
  add("squid", squid, "Squid and dolphins far out at sea that nobody sees.", "YouHaveTrouble");
  add("fish", fish, "Tropical fish, mostly unseen; fish farms still fill.", "YouHaveTrouble");
  if (mobs !== "none") {
    const range = clamp(Math.min(live - 1, rangeForCap(monsters)), 3, 8);
    add(
      "spawnRange",
      range,
      `Mobs spawn closer to players: with a ${live}-chunk simulation distance and this many monsters, mobs stay as dense around players as before.`,
      "Paper Chan",
    );
    add(
      "despawnMonster",
      live >= 9 ? "default" : Math.max(36, (live - 1) * 16),
      live >= 9
        ? "Vanilla's 128 blocks matches this simulation distance."
        : `Monsters beyond ${Math.max(36, (live - 1) * 16)} blocks despawn, matching the simulation distance, so they spawn where players are instead of piling up out of reach. Only sideways: AFK spots high above farms work as before.`,
      "Paper Chan",
    );
  }

  // Activation ranges, never beyond where the world moves.
  const reach = Math.max(16, (live - 1) * 16);
  const act: Record<string, number> = technical
    ? {
        actAnimals: 32,
        actMonsters: 32,
        actRaiders: 64,
        actMisc: 16,
        actWater: 16,
        actVillagers: 32,
        actFlying: 32,
      }
    : farms === "some"
      ? {
          actAnimals: 24,
          actMonsters: 32,
          actRaiders: 48,
          actMisc: 12,
          actWater: 12,
          actVillagers: 24,
          actFlying: 32,
        }
      : {
          actAnimals: 16,
          actMonsters: 24,
          actRaiders: 48,
          actMisc: 8,
          actWater: 8,
          actVillagers: 16,
          actFlying: 32,
        };
  for (const [id, n] of Object.entries(act)) {
    add(
      id,
      Math.min(n, reach),
      technical
        ? "Vanilla-like, so farms that rely on mobs far from players keep working."
        : "Mobs further away than this tick less until a player comes near. Too low and farms slow down, so it's kept to where it's safe.",
      technical ? "Paper Chan" : "YouHaveTrouble",
    );
  }
  add(
    "villagersAsleep",
    technical || farms === "some" ? "true" : "false",
    technical || farms === "some"
      ? "Kept on: iron farms and trade restocking need villagers working when nobody's beside them."
      : "Villagers nobody's near stop working. Iron farms slow down and trades restock only with someone around.",
    "both guides",
  );
  add(
    "collisions",
    technical ? 8 : farms === "some" ? 4 : 3,
    technical
      ? "Vanilla: farms that crowd mobs together behave as expected."
      : "Crowded mobs push fewer of each other at once; Paper Chan advises not going below 3.",
    technical ? "Paper Chan" : "both guides",
  );
  if (!technical) {
    add(
      "climbing",
      "true",
      "Spiders and other climbers can't escape the crowding limit by climbing.",
      "both guides",
    );
  }
  if (!survivalish)
    add(
      "pathfinding",
      "false",
      "Mobs re-plan their path every few ticks instead of at every block change; here nobody will notice.",
      "YouHaveTrouble",
    );
  add(
    "dab",
    technical ? "false" : "true",
    technical
      ? "Off: it slows far-off mobs on a sliding scale, and big farms can notice."
      : "Far-off mobs think less often, on a sliding scale, instead of sleeping at a hard line.",
    "YouHaveTrouble",
  );

  // Items and projectiles
  if (a.kind === "minigame" || a.kind === "lobby") {
    add("mergeItem", "3.5", "Drops from fights stack into fewer item entities.", "YouHaveTrouble");
    add("mergeExp", "4.0", "Experience from fights merges into fewer orbs.", "YouHaveTrouble");
  }
  if (!technical && a.kind !== "creative") {
    add(
      "altDespawn",
      "true",
      "Common junk on the ground disappears sooner than the usual 5 minutes; valuable drops don't.",
      "Paper Chan",
    );
    for (const [item, , ticks] of JUNK_ITEMS) {
      // Cobblestone is what Skyblock is built from.
      if (a.kind === "skyblock" && (item === "cobblestone" || item === "cobbled_deepslate"))
        continue;
      add(
        `despawn-${item}`,
        ticks,
        `After ${ticks / 20} seconds instead of 5 minutes.`,
        "Paper Chan",
      );
    }
  }
  const saveLimits: Record<string, number> = {
    experience_orb: 50,
    arrow: 20,
    trident: 10,
    snowball: 20,
    egg: 20,
    ender_pearl: 20,
    fireball: 10,
    small_fireball: 10,
    wither_skull: 10,
    area_effect_cloud: 10,
  };
  for (const [entity] of CHUNK_SAVE_LIMITS) {
    const n = saveLimits[entity];
    if (n === undefined) continue;
    add(
      `save-${entity}`,
      n,
      "Thousands of these piled in one chunk can stall or crash the server when it loads. Farms aren't affected.",
      "Paper Chan",
    );
  }

  // Blocks, redstone and physics
  add(
    "redstone",
    technical ? "VANILLA" : "ALTERNATE_CURRENT",
    technical
      ? "Technical redstone needs vanilla's exact update order."
      : "Alternate Current does the same work much faster; only the most technical contraptions can tell.",
    "both guides",
  );
  add(
    "explosions",
    technical ? "false" : "true",
    technical
      ? "Vanilla explosions, for TNT duping and blast-chamber farms."
      : "Explosions are worked out faster, with tiny differences in damage.",
    technical ? "Paper Chan" : "YouHaveTrouble",
  );
  if (!technical)
    add("grass", 4, "Grass spreads a little slower; nobody can tell.", "YouHaveTrouble");

  // Protection
  if (survivalish) {
    add(
      "mapsVillager",
      "true",
      "Cartographer maps point to the nearest treasure, found or not, instead of searching ever further, which can freeze the server.",
      "both guides",
    );
    add("mapsLoot", "true", "The same for maps found in chests.", "YouHaveTrouble");
  }
  if (a.audience === "public") {
    if (a.kind === "survival")
      add(
        "antiXray",
        "true",
        "Hides ores that aren't next to air, so X-ray mods show nothing. It costs very little.",
        "both guides",
      );
    add(
      "bookPage",
      1280,
      "Half the usual size: stops players writing books big enough to kick others or bloat chunks.",
      "Paper Chan",
    );
  }
  if (a.kind === "survival" && a.audience === "public")
    add(
      "lootRefill",
      "true",
      "World-made chests refill now and then, so late joiners still find loot. Each player can loot each chest once.",
      "Paper Chan",
    );

  return out;
}

/** Everything back as Minecraft, Spigot and Paper ship it. */
export function defaults(initial: (id: string) => string, ids: string[]): Planned[] {
  return ids.map((id) => ({
    id,
    value: initial(id),
    why: "As it comes.",
    source: "Raptr" as Source,
  }));
}

/** The answers as a short line: "Survival · 10 to 30 players · a desktop". */
export function describeAnswers(a: Answers): string {
  const pick = <K extends keyof Answers>(k: K) =>
    QUESTIONS.find((q) => q.key === k)?.options.find((o) => o.value === a[k])?.label ?? "";
  const parts = [
    pick("kind"),
    `${pick("players").toLowerCase()} players`,
    pick("machine").toLowerCase(),
  ];
  if (a.kind === "survival" || a.kind === "skyblock")
    parts.push(`${pick("farms").toLowerCase()} farming`.replace("a lot farming", "big farms"));
  parts.push(a.audience === "public" ? "public" : "friends");
  return parts.join(" · ");
}

/** Advice that isn't a setting: what else makes the biggest difference. */
export interface Tip {
  title: string;
  body: string;
  link?: { label: string; href: string };
}

export function tips(a: Answers, paper: boolean): Tip[] {
  const out: Tip[] = [];
  if (!paper)
    out.push({
      title: "Run Paper (or Purpur)",
      body: "Most of these settings only exist in Paper. It runs the same worlds and plugins, much faster than vanilla or Spigot. Make a new Paper server and copy the world over.",
    });
  if (a.kind === "survival" || a.kind === "skyblock")
    out.push({
      title: "Pregenerate the world",
      body: "Making new land is the heaviest thing a server does. Set a world border and let Chunky generate it all ahead of time, overnight, so players only ever load.",
      link: { label: "Chunky on Modrinth", href: "https://modrinth.com/plugin/chunky" },
    });
  if (a.kind === "survival" && a.farms !== "casual")
    out.push({
      title: "Tame trading halls",
      body: "Hundreds of villagers are the classic lag source. The VillagerLobotomizer plugin stops villagers stuck in trading cells from thinking, without breaking their trades.",
    });
  out.push({
    title: "Measure before guessing",
    body: "If it still lags, spark shows exactly what's taking the time: run /spark profiler for a few minutes while it's slow.",
    link: { label: "spark", href: "https://spark.lucko.me" },
  });
  out.push({
    title: "Skip lag-clearing and mob-stacking plugins",
    body: "Clearing items on a timer and stacking mobs cost more than they save and annoy players; the settings above do the job better.",
  });
  const memory =
    a.players === "few"
      ? "4 GB"
      : a.players === "some"
        ? "6 GB"
        : a.players === "many"
          ? "8 to 10 GB"
          : "10 GB or more";
  out.push({
    title: `Give it ${memory} of memory`,
    body: "More than it needs doesn't make it faster, and makes pauses for clean-up longer. Change it in the server's Settings.",
  });
  return out;
}
