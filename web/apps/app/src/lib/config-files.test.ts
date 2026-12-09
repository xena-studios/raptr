import { describe, expect, it } from "vitest";
import { parseProperties, setProperties } from "./properties";
import { yamlCanSet, yamlGet, yamlSet } from "./yaml-lines";

describe("properties", () => {
  const text =
    "#Minecraft server properties\n#Mon Dec 07 10:00:00 UTC 2026\nmotd=A \\u00A7aMinecraft Server\nlevel-type=minecraft\\:normal\nmax-players=20\nlevel-seed=\n";

  it("reads values, unescaped", () => {
    const p = parseProperties(text);
    expect(p.get("motd")).toBe("A §aMinecraft Server");
    expect(p.get("level-type")).toBe("minecraft:normal");
    expect(p.get("level-seed")).toBe("");
    expect([...p.keys()]).toEqual(["motd", "level-type", "max-players", "level-seed"]);
  });

  it("changes lines in place, keeps comments, adds new keys at the end", () => {
    const out = setProperties(text, {
      "max-players": "8",
      pvp: "false",
      "level-type": "minecraft:flat",
    });
    expect(out).toBe(
      "#Minecraft server properties\n#Mon Dec 07 10:00:00 UTC 2026\nmotd=A \\u00A7aMinecraft Server\nlevel-type=minecraft\\:flat\nmax-players=8\nlevel-seed=\npvp=false\n",
    );
    expect(parseProperties(out).get("level-type")).toBe("minecraft:flat");
  });

  it("round-trips anything", () => {
    const motd = "Hi = there: §c\\ ünïcode\ttab";
    expect(parseProperties(setProperties("", { motd })).get("motd")).toBe(motd);
  });
});

describe("yaml lines", () => {
  const text = `# Spigot
settings:
  debug: false
world-settings:
  default:
    mob-spawn-range: 8 # near players
    entity-activation-range:
      animals: 32
      'monsters': 32
    merge-radius:
      item: 2.5
    hopper-amount: 1
  my_world:
    mob-spawn-range: 4
messages:
  whitelist: "You are not whitelisted on this server!"
list:
- a
- b
`;

  it("reads nested values", () => {
    const got = yamlGet(text, [
      "world-settings.default.mob-spawn-range",
      "world-settings.default.entity-activation-range.monsters",
      "world-settings.my_world.mob-spawn-range",
      "messages.whitelist",
      "nope.nothing",
    ]);
    expect(Object.fromEntries(got)).toEqual({
      "world-settings.default.mob-spawn-range": "8",
      "world-settings.default.entity-activation-range.monsters": "32",
      "world-settings.my_world.mob-spawn-range": "4",
      "messages.whitelist": "You are not whitelisted on this server!",
    });
  });

  it("sets values where they are, keeping comments, and says what's missing", () => {
    const { text: out, missing } = yamlSet(text, {
      "world-settings.default.mob-spawn-range": "4",
      "world-settings.default.entity-activation-range.animals": "16",
      "messages.whitelist": "Ask Steve: he'll add you",
      "world-settings.nowhere.nope": "1",
    });
    expect(missing).toEqual(["world-settings.nowhere.nope"]);
    expect(out).toContain("    mob-spawn-range: 4 # near players\n");
    expect(out).toContain("      animals: 16\n");
    expect(out).toContain('  whitelist: "Ask Steve: he\'ll add you"\n');
    expect(out).toContain("  my_world:\n    mob-spawn-range: 4\n");
    expect(yamlGet(out, ["messages.whitelist"]).get("messages.whitelist")).toBe(
      "Ask Steve: he'll add you",
    );
  });

  const paper = `_version: 31
chunks:
  entity-per-chunk-save-limit:
    arrow: -1
    snowball: -1
  prevent-moving-into-unloaded-chunks: false
entities:
  spawning:
    alt-item-despawn-rate:
      enabled: false
      items: {}
    despawn-ranges:
      monster:
        hard: default
        soft: default
`;

  it("adds missing entries to a map, lined up with their siblings", () => {
    expect(yamlCanSet(paper, "chunks.entity-per-chunk-save-limit.trident")).toBe(true);
    expect(yamlCanSet(paper, "chunks.nope.trident")).toBe(false);
    const { text: out, missing } = yamlSet(paper, {
      "chunks.entity-per-chunk-save-limit.arrow": "20",
      "chunks.entity-per-chunk-save-limit.trident": "10",
      "entities.spawning.alt-item-despawn-rate.items.cobblestone": "600",
      "entities.spawning.alt-item-despawn-rate.items.netherrack": "600",
    });
    expect(missing).toEqual([]);
    expect(out).toContain(
      "  entity-per-chunk-save-limit:\n    arrow: 20\n    snowball: -1\n    trident: 10\n  prevent-moving",
    );
    expect(out).toContain(
      "      items:\n        cobblestone: 600\n        netherrack: 600\n    despawn-ranges:",
    );
  });

  it("turns a plain value into a map", () => {
    const { text: out } = yamlSet(paper, {
      "entities.spawning.despawn-ranges.monster.hard": { horizontal: "64", vertical: "default" },
    });
    expect(out).toContain(
      "      monster:\n        hard:\n          horizontal: 64\n          vertical: default\n        soft: default",
    );
    // And sets it in place once it is one.
    const again = yamlSet(out, {
      "entities.spawning.despawn-ranges.monster.hard": { horizontal: "80", vertical: "default" },
    }).text;
    expect(
      yamlGet(again, ["entities.spawning.despawn-ranges.monster.hard.horizontal"]).get(
        "entities.spawning.despawn-ranges.monster.hard.horizontal",
      ),
    ).toBe("80");
  });
});
