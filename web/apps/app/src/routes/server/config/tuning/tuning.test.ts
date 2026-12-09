import { describe, expect, it } from "vitest";
import { yamlGet } from "@/lib/yaml-lines";
import { type Answers, plan } from "./plan";
import { edits, resolve, type Texts } from "./resolve";

const file = (text: string) => ({ text, modified: "2026-12-01T00:00:00Z" });

/** Paper 1.21: spigot.yml and bukkit.yml still hold their settings. */
const OLD: Texts = {
  "server.properties": file("view-distance=10\nsimulation-distance=10\nsync-chunk-writes=true\n"),
  "bukkit.yml": file("spawn-limits:\n  monsters: 70\n  animals: 10\n  ambient: 15\n"),
  "spigot.yml": file(
    "world-settings:\n  default:\n    mob-spawn-range: 8\n    entity-activation-range:\n      animals: 32\n      tick-inactive-villagers: true\n",
  ),
  "config/paper-world-defaults.yml": file(
    "chunks:\n  entity-per-chunk-save-limit:\n    arrow: -1\nentities:\n  spawning:\n    spawn-limits:\n      monster: -1\n      ambient: -1\n    despawn-ranges:\n      monster:\n        hard: default\n        soft: default\nmisc:\n  redstone-implementation: VANILLA\n",
  ),
};

/** Newer Paper (config version 32): it's all in Paper's files. */
const NEW: Texts = {
  "server.properties": file("view-distance=10\nsimulation-distance=10\n"),
  "config/paper-world-defaults.yml": file(
    "entities:\n  activation-range:\n    animals: 32\n    tick-inactive-villagers: true\n  spawning:\n    mob-spawn-range: 8\n    spawn-limits:\n      monster: 70\n      ambient: 15\n",
  ),
};

const survival: Answers = {
  kind: "survival",
  players: "some",
  machine: "small",
  farms: "some",
  mobs: "few",
  audience: "public",
};

const where = (texts: Texts, id: string) =>
  resolve(plan(survival), texts).find((r) => r.setting.id === id);

describe("the optimizer", () => {
  it("finds each setting where this server keeps it", () => {
    // Paper's -1 means "as bukkit.yml says": bukkit.yml is the one to change.
    expect(where(OLD, "monsters")?.where?.file).toBe("bukkit.yml");
    expect(where(OLD, "spawnRange")?.where?.file).toBe("spigot.yml");
    expect(where(OLD, "syncChunks")?.where).toBeNull();
    expect(where(NEW, "monsters")?.where?.path).toBe("entities.spawning.spawn-limits.monster");
    expect(where(NEW, "actAnimals")?.where?.path).toBe("entities.activation-range.animals");
    expect(where(NEW, "villagersAsleep")?.now).toBe("true");
    // Paper only, and this one has no Paper.
    expect(
      where({ "server.properties": OLD["server.properties"] }, "syncChunks")?.where?.file,
    ).toBe("server.properties");
  });

  it("writes despawn ranges sideways only, and adds map entries", () => {
    const rows = resolve(plan(survival), OLD).filter((r) => r.where);
    const out = edits(
      rows.map((row) => ({ row, value: row.planned.value })),
      OLD,
    );
    const paper = out.find((e) => e.file === "config/paper-world-defaults.yml")?.text ?? "";
    const got = yamlGet(paper, [
      "entities.spawning.despawn-ranges.monster.hard.horizontal",
      "entities.spawning.despawn-ranges.monster.hard.vertical",
      "chunks.entity-per-chunk-save-limit.arrow",
      "chunks.entity-per-chunk-save-limit.trident",
      "misc.redstone-implementation",
    ]);
    expect(Object.fromEntries(got)).toEqual({
      "entities.spawning.despawn-ranges.monster.hard.horizontal": "80",
      "entities.spawning.despawn-ranges.monster.hard.vertical": "default",
      "chunks.entity-per-chunk-save-limit.arrow": "20",
      "chunks.entity-per-chunk-save-limit.trident": "10",
      "misc.redstone-implementation": "ALTERNATE_CURRENT",
    });
    // bukkit.yml's value changed; Paper's "follow bukkit.yml" stayed.
    expect(paper).toContain("monster: -1");
    expect(out.find((e) => e.file === "bukkit.yml")?.text).toContain("monsters: 56");
  });

  it("keeps vanilla behaviour for technical farms", () => {
    const p = plan({ ...survival, farms: "technical", machine: "large", players: "few" });
    const v = (id: string) => p.find((x) => x.id === id)?.value;
    expect(v("sim")).toBe("10");
    expect(v("monsters")).toBe("70");
    expect(v("redstone")).toBe("VANILLA");
    expect(v("villagersAsleep")).toBe("true");
    expect(p.some((x) => x.id === "altDespawn")).toBe(false);
  });

  it("strips arenas down", () => {
    const p = plan({
      ...survival,
      kind: "minigame",
      mobs: "none",
      players: "lots",
      machine: "medium",
    });
    const v = (id: string) => p.find((x) => x.id === id)?.value;
    expect(v("monsters")).toBe("0");
    expect(v("sim")).toBe("3");
    expect(p.some((x) => x.id === "spawnRange")).toBe(false);
    expect(v("mergeItem")).toBe("3.5");
  });

  it("never spawns mobs beyond where the world moves", () => {
    for (const kind of ["survival", "skyblock"] as const)
      for (const players of ["few", "some", "many", "lots"] as const)
        for (const machine of ["small", "medium", "large"] as const)
          for (const farms of ["technical", "some", "casual"] as const) {
            const p = plan({ ...survival, kind, players, machine, farms });
            const sim = Number(p.find((x) => x.id === "sim")?.value);
            const range = Number(p.find((x) => x.id === "spawnRange")?.value);
            expect(sim).toBeGreaterThanOrEqual(5);
            expect(range).toBeLessThanOrEqual(Math.max(3, sim - 1));
            expect(range).toBeGreaterThanOrEqual(3);
          }
  });
});
