// The servers as the sidebar and Home show them: their order and groups, and the line
// under each name.
import type { ServerSummary } from "./types";

/** The servers as the sidebar lists them: ungrouped first, then each group by name.
 *  ⌘1–9 follow this order. */
export function sidebarOrder(list: ServerSummary[]): {
  loose: ServerSummary[];
  groups: [string, ServerSummary[]][];
  flat: ServerSummary[];
} {
  const loose = list.filter((s) => !s.group);
  const byGroup = new Map<string, ServerSummary[]>();
  for (const s of list) if (s.group) byGroup.set(s.group, [...(byGroup.get(s.group) ?? []), s]);
  const groups = [...byGroup.entries()].sort(([a], [b]) =>
    a.localeCompare(b, undefined, { sensitivity: "base" }),
  );
  return { loose, groups, flat: [...loose, ...groups.flatMap(([, g]) => g)] };
}

/** The second line of a server: for Minecraft its loader and version ("Paper 1.21.4"),
 *  otherwise the game and its version. */
export function serverLine(s: ServerSummary): string {
  const game = s.game ?? "";
  if (/^minecraft/i.test(game) && s.recipe.startsWith("minecraft-")) {
    const loader = s.recipe
      .slice("minecraft-".length)
      .split("-")
      .map((w) => w.charAt(0).toUpperCase() + w.slice(1))
      .join(" ");
    return [loader, s.version].filter(Boolean).join(" ");
  }
  return [game || s.recipe, s.version].filter(Boolean).join(" ");
}
