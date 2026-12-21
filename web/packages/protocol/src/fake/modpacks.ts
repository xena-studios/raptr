// Modrinth modpacks and shared logs for the fake engine: a few believable packs with
// their versions, and the redaction a shared log gets.
import type { Methods } from "../gen/protocol";

type Hit = Methods["modpacks_search"]["result"][number];
type Version = Methods["modpack_versions"]["result"][number];
type Plan = Methods["modpack_plan"]["result"];

interface FakePack extends Hit {
  versions: (Version & { files: number; client: number; loaderVersion: string })[];
}

function version(
  id: string,
  number: string,
  minecraft: string,
  loader: "Fabric" | "Forge" | "NeoForge",
  loaderVersion: string,
  date: string,
  files: number,
  type = "release",
): FakePack["versions"][number] {
  return {
    id,
    name: number,
    version_number: number,
    game_versions: [minecraft],
    loaders: [loader],
    version_type: type,
    date_published: date,
    files,
    client: Math.round(files / 6),
    loaderVersion,
  };
}

export const FAKE_PACKS: FakePack[] = [
  {
    project_id: "cobblepack",
    slug: "cobblemon-official",
    title: "Cobblemon Official Modpack",
    description: "Catch, train and battle Pokémon in Minecraft, with a few mods that fit.",
    author: "Cobblemon",
    downloads: 4_812_330,
    icon_url: null,
    loaders: ["Fabric"],
    versions: [
      version("cobv150", "1.5.0", "1.21.1", "Fabric", "0.16.9", "2026-11-02T10:00:00Z", 48),
      version("cobv141", "1.4.1", "1.20.1", "Fabric", "0.15.11", "2026-03-14T10:00:00Z", 44),
    ],
  },
  {
    project_id: "atmpack",
    slug: "all-the-mods-10",
    title: "All the Mods 10",
    description: "Over 400 mods: tech, magic, exploration and a goal to work towards.",
    author: "ATMTeam",
    downloads: 2_904_118,
    icon_url: null,
    loaders: ["NeoForge"],
    versions: [
      version("atm32", "3.2", "1.21.1", "NeoForge", "21.1.80", "2026-12-01T09:00:00Z", 412),
      version(
        "atm33b",
        "3.3-beta",
        "1.21.1",
        "NeoForge",
        "21.1.90",
        "2026-12-12T09:00:00Z",
        418,
        "beta",
      ),
      version("atm31", "3.1", "1.21.1", "NeoForge", "21.1.66", "2026-10-20T09:00:00Z", 405),
    ],
  },
  {
    project_id: "bmcpack",
    slug: "better-mc-forge",
    title: "Better MC [FORGE]",
    description: "Minecraft, but better: new biomes, dungeons and quality-of-life mods.",
    author: "Luna Pixel Studios",
    downloads: 1_720_554,
    icon_url: null,
    loaders: ["Forge"],
    versions: [version("bmc28", "v28", "1.20.1", "Forge", "47.3.0", "2026-09-30T09:00:00Z", 230)],
  },
];

export function searchPacks(query: string, sort: string | null | undefined): Hit[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const hits = FAKE_PACKS.filter((p) =>
    words.every((w) => `${p.title} ${p.description}`.toLowerCase().includes(w)),
  ).map(({ versions: _, ...hit }) => hit);
  if (sort === "newest")
    return hits.sort((a, b) => (newest(b.project_id) > newest(a.project_id) ? 1 : -1));
  return words.length && sort !== "downloads"
    ? hits
    : hits.sort((a, b) => b.downloads - a.downloads);
}

function newest(project: string): string {
  return FAKE_PACKS.find((p) => p.project_id === project)?.versions[0]?.date_published ?? "";
}

export function packVersions(project: string): Version[] | null {
  const pack = FAKE_PACKS.find((p) => p.project_id === project);
  if (!pack) return null;
  return pack.versions
    .map(({ files: _, client: __, loaderVersion: ___, ...v }) => v)
    .sort((a, b) => (b.date_published > a.date_published ? 1 : -1));
}

/** A version's plan, the egg its server runs, and the pack's Modrinth project. */
export function packPlan(versionId: string): { plan: Plan; egg: string; project?: string } | null {
  for (const pack of FAKE_PACKS) {
    const v = pack.versions.find((v) => v.id === versionId);
    if (!v) continue;
    const loader = v.loaders[0] ?? "Fabric";
    return {
      plan: {
        title: pack.title,
        version_number: v.version_number,
        loader,
        loader_version: v.loaderVersion,
        minecraft: v.game_versions[0] ?? "1.21.1",
        memory: v.files > 200 ? 6144 : 4096,
        server_files: v.files,
        client_only: v.client,
      },
      egg: `minecraft/${loader.toLowerCase()}`,
      project: pack.project_id,
    };
  }
  return null;
}

/** A .mrpack file's plan: named after the file. */
export function filePlan(path: string): { plan: Plan; egg: string; project?: string } {
  const name = path.split(/[\\/]/).at(-1) ?? "pack.mrpack";
  if (!/\.mrpack$/i.test(name))
    throw new Error("That isn't a Modrinth modpack (.mrpack): Raptr couldn't open it.");
  return {
    plan: {
      title: name.replace(/\.mrpack$/i, ""),
      version_number: "1.0.0",
      loader: "Fabric",
      loader_version: "0.16.9",
      minecraft: "1.21.1",
      memory: 4096,
      server_files: 32,
      client_only: 5,
    },
    egg: "minecraft/fabric",
  };
}

/** What a shared log hides: passwords and tokens, and players' addresses. */
export function redactLog(text: string): string {
  return text
    .replace(
      /\b((?:rcon[_.-]?)?password|passwd|secret|token|api[_-]?key|auth(?:orization)?)(\s*[=:]\s*)("[^"]*"|\S+)/gi,
      "$1$2[hidden]",
    )
    .replace(/\b(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}\b/g, (ip) =>
      ip === "0.0.0.0" || ip.startsWith("127.") ? ip : "[ip hidden]",
    );
}
