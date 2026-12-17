// The fake engine's add-ons: a small Modrinth-like catalog with icons and galleries
// drawn as SVG (so it works offline), searching, project pages, and what's installed
// in each server.
import type { MethodName, Methods } from "../gen/protocol";
import { ErrorCode, RpcError } from "../transport";

type Result<M extends MethodName> = Methods[M]["result"];
type Params<M extends MethodName> = Methods[M]["params"];
type Kind = NonNullable<Params<"addons_search">["kind"]>;
export type InstalledAddon = Result<"addons_list">[number] & { kind: Kind };
type Project = Result<"addon_project">;
type Version = Project["versions"][number];

const svg = (body: string, w: number, h: number) =>
  `data:image/svg+xml,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}">${body}</svg>`,
  )}`;

const hex = (c: number) => `#${c.toString(16).padStart(6, "0")}`;

/** A square icon: the colour, and a glyph. */
function icon(color: number, glyph: string): string {
  return svg(
    `<rect width="96" height="96" rx="20" fill="${hex(color)}"/><text x="48" y="64" font-family="Helvetica,Arial" font-size="46" font-weight="700" fill="#fff" text-anchor="middle">${glyph}</text>`,
    96,
    96,
  );
}

/** A screenshot-ish picture: sky, hills and a caption. */
function picture(color: number, caption: string, seed: number): string {
  const hill = (y: number, o: number) =>
    `<path d="M0 ${y} Q ${200 + seed * 40} ${y - 90} 480 ${y - 20} T 960 ${y - 40} V 540 H 0 Z" fill="${hex(color)}" opacity="${o}"/>`;
  return svg(
    `<defs><linearGradient id="s" x2="0" y2="1"><stop offset="0" stop-color="#8ec5ff"/><stop offset="1" stop-color="#e8f4ff"/></linearGradient></defs><rect width="960" height="540" fill="url(#s)"/>${hill(380, 0.55)}${hill(450, 0.85)}<text x="40" y="500" font-family="Helvetica,Arial" font-size="34" font-weight="700" fill="#fff">${caption}</text>`,
    960,
    540,
  );
}

type Entry = {
  id: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  kind: Kind;
  color: number;
  glyph: string;
  downloads: number;
  follows: number;
  categories: string[];
  updatedDaysAgo: number;
  publishedYear: number;
  license: Project["license"];
  links: Omit<Project["links"], "page">;
  gallery: string[];
  body: string;
  /** Game versions it has builds for. */
  games: string[];
  requires?: string[];
  beta?: boolean;
};

const MIT = { id: "MIT", name: "MIT License", url: "https://opensource.org/licenses/MIT" };
const GPL = { id: "GPL-3.0-only", name: "GNU General Public License v3.0", url: null };
const NO_LINKS = { source: null, issues: null, wiki: null, discord: null, donate: [] };
const NOW = ["1.21.4", "1.21.3", "1.21.1", "1.20.6"];

const CATALOG: Entry[] = [
  {
    id: "Vebnzrzj",
    slug: "luckperms",
    title: "LuckPerms",
    description: "A permissions plugin: who can use which commands, in groups.",
    author: "Luck",
    kind: "plugin",
    color: 0x2e8b57,
    glyph: "LP",
    downloads: 4_200_000,
    follows: 3_900,
    categories: ["management", "utility"],
    updatedDaysAgo: 6,
    publishedYear: 2021,
    license: MIT,
    links: {
      source: "https://github.com/LuckPerms/LuckPerms",
      issues: "https://github.com/LuckPerms/LuckPerms/issues",
      wiki: "https://luckperms.net/wiki",
      discord: "https://discord.gg/luckperms",
      donate: [{ platform: "GitHub Sponsors", url: "https://github.com/sponsors/lucko" }],
    },
    gallery: ["The web editor", "Groups and tracks", "In game"],
    body: `## Permissions, made simple

LuckPerms lets you decide **who can do what** on your server.

- Put players in *groups* (members, mods, admins)
- Give groups permissions, with inheritance
- Edit everything in a web editor

### Getting started

1. Install it and start the server once.
2. Run \`/lp editor\` and open the link.

\`\`\`
/lp user Steve parent add admin
\`\`\`

> Changes apply at once: no restart needed.

| Command | What it does |
| --- | --- |
| \`/lp editor\` | Opens the web editor |
| \`/lp info\` | Shows the version |

See [the wiki](https://luckperms.net/wiki) for more.

<script>window.__addonScriptRan = true</script>
<img src="x" onerror="window.__addonScriptRan = true">`,
    games: NOW,
  },
  {
    id: "hXiIvTyT",
    slug: "essentialsx",
    title: "EssentialsX",
    description: "The essential plugin suite: homes, warps, kits, an economy and more.",
    author: "EssentialsX",
    kind: "plugin",
    color: 0xd9822b,
    glyph: "E",
    downloads: 3_100_000,
    follows: 2_400,
    categories: ["utility", "economy", "management"],
    updatedDaysAgo: 21,
    publishedYear: 2022,
    license: GPL,
    links: { ...NO_LINKS, source: "https://github.com/EssentialsX/Essentials" },
    gallery: ["Homes and warps"],
    body: "## EssentialsX\n\nOver 130 commands for running a server: `/home`, `/warp`, `/kit`, `/tpa`, `/msg` and an economy other plugins can use.",
    games: NOW,
    beta: true,
  },
  {
    id: "EssChat1",
    slug: "essentialsx-chat",
    title: "EssentialsX Chat",
    description: "Chat formatting for EssentialsX: prefixes, colours and channels.",
    author: "EssentialsX",
    kind: "plugin",
    color: 0xc0632a,
    glyph: "EC",
    downloads: 1_200_000,
    follows: 640,
    categories: ["social", "utility"],
    updatedDaysAgo: 21,
    publishedYear: 2022,
    license: GPL,
    links: NO_LINKS,
    gallery: [],
    body: "Formats chat with group prefixes from your permissions plugin. **Needs EssentialsX.**",
    games: NOW,
    requires: ["hXiIvTyT"],
  },
  {
    id: "1u6JkXh5",
    slug: "worldedit",
    title: "WorldEdit",
    description: "Build faster: select an area and fill, copy, paste or reshape it.",
    author: "EngineHub",
    kind: "plugin",
    color: 0x6b4fbb,
    glyph: "WE",
    downloads: 6_800_000,
    follows: 5_200,
    categories: ["utility", "world-generation"],
    updatedDaysAgo: 40,
    publishedYear: 2020,
    license: GPL,
    links: { ...NO_LINKS, wiki: "https://worldedit.enginehub.org" },
    gallery: ["A castle in seconds", "Brushes"],
    body: "## WorldEdit\n\nUse the wooden axe to select two corners, then `//set stone`, `//copy`, `//paste`.",
    games: NOW,
  },
  {
    id: "Chunky01",
    slug: "chunky",
    title: "Chunky",
    description: "Pre-generates the world so exploring doesn't lag the server.",
    author: "pop4959",
    kind: "plugin",
    color: 0x3b82c4,
    glyph: "C",
    downloads: 2_300_000,
    follows: 1_800,
    categories: ["optimization", "world-generation"],
    updatedDaysAgo: 3,
    publishedYear: 2021,
    license: GPL,
    links: NO_LINKS,
    gallery: [],
    body: "Run `/chunky radius 5000` then `/chunky start`. It pauses when players are on if you like.",
    games: NOW,
  },
  {
    id: "OldMap01",
    slug: "classic-map",
    title: "Classic Map",
    description: "A web map of your world. Not updated for recent versions.",
    author: "someone",
    kind: "plugin",
    color: 0x7a7a7a,
    glyph: "M",
    downloads: 90_000,
    follows: 120,
    categories: ["utility"],
    updatedDaysAgo: 700,
    publishedYear: 2019,
    license: MIT,
    links: NO_LINKS,
    gallery: [],
    body: "A map in your browser.",
    games: ["1.19.4", "1.18.2"],
  },
  {
    id: "Graves01",
    slug: "graves",
    title: "Graves",
    description: "Your items wait in a grave where you died, instead of on the floor.",
    author: "vanillatweaks",
    kind: "datapack",
    color: 0x5c6b73,
    glyph: "✝",
    downloads: 540_000,
    follows: 900,
    categories: ["game-mechanics", "utility"],
    updatedDaysAgo: 12,
    publishedYear: 2023,
    license: MIT,
    links: NO_LINKS,
    gallery: ["A grave"],
    body: "Die, find your grave, punch it to get everything back.",
    games: NOW,
  },
  {
    id: "Coords01",
    slug: "coordinates-hud",
    title: "Coordinates HUD",
    description: "Shows your coordinates and the time above the hotbar.",
    author: "vanillatweaks",
    kind: "datapack",
    color: 0x2f9e8f,
    glyph: "XY",
    downloads: 410_000,
    follows: 500,
    categories: ["utility"],
    updatedDaysAgo: 30,
    publishedYear: 2023,
    license: MIT,
    links: NO_LINKS,
    gallery: [],
    body: "Turn it on for yourself with `/trigger ch_toggle`.",
    games: NOW,
  },
];

const CATEGORIES: Record<Kind, Result<"addon_categories">> = {
  plugin: [
    "economy",
    "game-mechanics",
    "management",
    "minigame",
    "optimization",
    "social",
    "utility",
    "world-generation",
  ].map((name) => ({ name, header: "categories" })),
  mod: ["optimization", "utility"].map((name) => ({ name, header: "categories" })),
  datapack: ["game-mechanics", "utility", "worldgen"].map((name) => ({
    name,
    header: "categories",
  })),
};

const DAY = 86_400_000;
const iso = (daysAgo: number) => new Date(Date.now() - daysAgo * DAY).toISOString();

function find(project: string): Entry {
  const e = CATALOG.find((c) => c.id === project || c.slug === project);
  if (!e) throw new RpcError(ErrorCode.NotFound, `Modrinth has no add-on called ${project}.`);
  return e;
}

function versions(e: Entry, game: string): Version[] {
  if (!e.games.includes(game)) return [];
  const loaders = e.kind === "datapack" ? ["datapack"] : ["paper", "spigot"];
  const base = [
    {
      n: "5.4.2",
      days: e.updatedDaysAgo,
      channel: "release",
      note: "Fixes a rare crash on start.",
    },
    { n: "5.4.1", days: e.updatedDaysAgo + 20, channel: "release", note: "Works with 1.21.4." },
    {
      n: "5.4.0",
      days: e.updatedDaysAgo + 45,
      channel: "release",
      note: "New: a `/info` command.",
    },
  ];
  if (e.beta)
    base.unshift({
      n: "5.5.0-beta.1",
      days: Math.max(0, e.updatedDaysAgo - 2),
      channel: "beta",
      note: "Trying out a faster storage format. **Back up first.**",
    });
  return base.map((v, i) => ({
    id: `${e.id}-${v.n}`,
    name: `${e.title} ${v.n}`,
    number: v.n,
    channel: v.channel,
    published: iso(v.days),
    downloads: Math.round(e.downloads / (4 + i * 3)),
    changelog: `### ${v.n}\n\n- ${v.note}`,
    game_versions: e.games.slice(0, 3),
    loaders,
  }));
}

export function hit(e: Entry): Result<"addons_search">[number] {
  return {
    project_id: e.id,
    slug: e.slug,
    title: e.title,
    description: e.description,
    author: e.author,
    downloads: e.downloads,
    follows: e.follows,
    icon_url: icon(e.color, e.glyph),
    categories: e.categories,
    updated: iso(e.updatedDaysAgo),
    gallery: e.gallery[0] ? picture(e.color, e.gallery[0], 0) : null,
    color: e.color,
  };
}

/** One server's add-ons and the catalog, Modrinth-like. */
export class FakeAddons {
  installed: InstalledAddon[] = [];

  constructor(private game: string) {}

  private add(e: Entry, version: string | null) {
    const vs = versions(e, this.game);
    const v = vs.find((x) => x.id === version) ?? vs.find((x) => x.channel === "release") ?? vs[0];
    if (!v)
      throw new RpcError(ErrorCode.InvalidParams, `${e.title} has no version for ${this.game}.`);
    const file = `${e.title.replace(/\s+/g, "")}-${v.number}.${e.kind === "datapack" ? "zip" : "jar"}`;
    this.installed = this.installed.filter((i) => i.project_id !== e.id);
    const newest = vs.find((x) => x.channel === "release");
    this.installed.push({
      kind: e.kind,
      file,
      name: e.title,
      enabled: true,
      project_id: e.id,
      slug: e.slug,
      description: e.description,
      icon_url: icon(e.color, e.glyph),
      version: v.number,
      update: newest && newest.number !== v.number ? newest.number : null,
    });
    return file;
  }

  search(p: Params<"addons_search">): Result<"addons_search"> {
    const words = (p.query ?? "").toLowerCase().split(/\s+/).filter(Boolean);
    const cats = p.categories ?? [];
    const list = CATALOG.filter(
      (e) =>
        e.kind === (p.kind ?? "plugin") &&
        e.games.includes(this.game) &&
        cats.every((c) => e.categories.includes(c)) &&
        words.every((w) => `${e.title} ${e.description}`.toLowerCase().includes(w)),
    );
    const sort = p.sort ?? "relevance";
    if (sort === "downloads" || (sort === "relevance" && !words.length))
      list.sort((a, b) => b.downloads - a.downloads);
    if (sort === "follows") list.sort((a, b) => b.follows - a.follows);
    if (sort === "updated") list.sort((a, b) => a.updatedDaysAgo - b.updatedDaysAgo);
    if (sort === "newest") list.sort((a, b) => b.publishedYear - a.publishedYear);
    return list.slice(p.offset ?? 0, (p.offset ?? 0) + 30).map(hit);
  }

  categories(kind: Kind): Result<"addon_categories"> {
    return CATEGORIES[kind];
  }

  project(project: string): Project {
    const e = find(project);
    const vs = versions(e, this.game);
    const installed = this.installed.find((i) => i.project_id === e.id) ?? null;
    return {
      project_id: e.id,
      slug: e.slug,
      title: e.title,
      description: e.description,
      body: e.body,
      icon_url: icon(e.color, e.glyph),
      color: e.color,
      downloads: e.downloads,
      follows: e.follows,
      categories: e.categories,
      license: e.license,
      links: { ...e.links, page: `https://modrinth.com/${e.kind}/${e.slug}` },
      gallery: e.gallery.map((caption, i) => ({
        url: picture(e.color, caption, i),
        title: caption,
        description: i === 0 ? `${e.title}: ${caption.toLowerCase()}.` : null,
        featured: i === 0,
      })),
      published: new Date(Date.UTC(e.publishedYear, 2, 14)).toISOString(),
      updated: iso(e.updatedDaysAgo),
      authors: [
        { name: e.author, role: "Owner", avatar_url: null },
        ...(e.follows > 1000 ? [{ name: "helper", role: "Developer", avatar_url: null }] : []),
      ],
      versions: vs,
      fits: vs.length > 0,
      requires: (e.requires ?? []).map((id) => {
        const r = find(id);
        return {
          project_id: r.id,
          slug: r.slug,
          title: r.title,
          icon_url: icon(r.color, r.glyph),
          installed: this.installed.some((i) => i.project_id === r.id),
        };
      }),
      installed: installed ? stripKind(installed) : null,
    };
  }

  install(project: string, version: string | null | undefined): Result<"addons_install"> {
    const e = find(project);
    const files = [this.add(e, version ?? null)];
    for (const id of e.requires ?? [])
      if (!this.installed.some((i) => i.project_id === id)) files.push(this.add(find(id), null));
    return { installed: files, note: "Add-ons load the next time the server starts." };
  }

  list(kind: Kind | null | undefined): Result<"addons_list"> {
    return this.installed
      .filter((i) => i.kind === (kind ?? "plugin"))
      .sort((a, b) => a.name.localeCompare(b.name))
      .map(stripKind);
  }

  update(file: string): string {
    const i = this.installed.find((x) => x.file === file);
    if (!i?.project_id) throw new RpcError(ErrorCode.InvalidParams, `${file} isn't from Modrinth.`);
    this.add(find(i.project_id), null);
    return i.name;
  }

  setEnabled(file: string, enabled: boolean) {
    const i = this.installed.find((x) => x.file === file);
    if (i) i.enabled = enabled;
  }

  remove(file: string) {
    this.installed = this.installed.filter((x) => x.file !== file);
  }
}

function stripKind({ kind: _, ...rest }: InstalledAddon): Result<"addons_list">[number] {
  return rest;
}
