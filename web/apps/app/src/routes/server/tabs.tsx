// The server page's tabs. A tab shows only when the server's egg has it: the engine
// says which (players and worlds for Minecraft servers, not proxies; add-ons when the
// game takes them), and through Raptr Cloud only when the person may use it (`perm`).
// Each tab's code is its own chunk, fetched ahead (lib/preload.ts): all of them once a
// server's page has settled, and a tab's own (with its first data) when the pointer or
// focus comes to it, so switching tabs shows the tab at once.
import type { Permission } from "@raptr/protocol";
import type { Can } from "@/lib/caller";
import type { Machine } from "@/lib/machine";
import { lazyPreload, type Preloadable, preloadWhenIdle } from "@/lib/preload";
import type { ServerDetails } from "@/lib/types";

type TabProps = { server: ServerDetails };
/** Query options from lib/queries.ts (any of them). */
type Prefetch = { queryKey: readonly unknown[] };

export interface Tab {
  id: string;
  label: string;
  component: Preloadable<TabProps>;
  /** The reads the tab starts with, fetched ahead with its code. */
  data?: (m: Machine, id: string) => Prefetch[];
  shows?: (s: ServerDetails) => boolean;
  /** What the person needs to see it (status when not given). */
  perm?: Permission;
}

type Feature = ServerDetails["features"][number];

/** Whether the server's egg has this feature. */
export const has = (s: ServerDetails, f: Feature) => s.features.includes(f);

export const TABS: Tab[] = [
  { id: "console", label: "Console", component: lazyPreload(() => import("./console-tab")) },
  {
    id: "files",
    label: "Files",
    perm: "files.read",
    component: lazyPreload(() => import("./files")),
    data: (m, id) => [m.q.files(id, ""), m.q.trash(id)],
  },
  {
    id: "players",
    label: "Players",
    component: lazyPreload(() => import("./players-tab")),
    shows: (s) => has(s, "players"),
  },
  {
    id: "worlds",
    label: "Worlds",
    perm: "settings",
    component: lazyPreload(() => import("./worlds-tab")),
    data: (m, id) => [m.q.worlds(id)],
    // Minecraft's worlds page, or another game's worlds by their files.
    shows: (s) => has(s, "worlds") || s.game_worlds,
  },
  {
    id: "config",
    label: "Config",
    perm: "files.read",
    component: lazyPreload(() => import("./config")),
    // Minecraft's server.properties page, or any game's own config files.
    shows: (s) => has(s, "properties") || s.config_files.length > 0,
  },
  {
    id: "mods",
    label: "Mods",
    perm: "addons",
    component: lazyPreload(() => import("./mods-tab")),
    // Other games' mods (Thunderstore, uMod) and Steam Workshop items.
    shows: (s) => s.mods != null || s.workshop != null,
  },
  {
    id: "addons",
    label: "Add-ons",
    perm: "addons",
    component: lazyPreload(() => import("./addons")),
    shows: (s) => s.addon_kinds.length > 0,
  },
  {
    id: "backups",
    label: "Backups",
    perm: "backups",
    component: lazyPreload(() => import("./backups")),
    data: (m, id) => [
      m.q.backups(id),
      m.q.backupsOverview(id),
      m.q.destinations(),
      m.q.databases(id),
    ],
  },
  // Every server, Minecraft or not: anything can use a database.
  {
    id: "databases",
    label: "Databases",
    perm: "admin",
    component: lazyPreload(() => import("./databases-tab")),
    data: (m, id) => [m.q.databases(id), m.q.dbHosts(), m.q.dbPlugins(id)],
  },
  {
    id: "schedules",
    label: "Schedules",
    perm: "settings",
    component: lazyPreload(() => import("./schedules")),
    data: (m, id) => [m.q.schedules(id), m.q.scheduleTemplates(id)],
  },
  {
    id: "network",
    label: "Network",
    perm: "settings",
    component: lazyPreload(() => import("./network")),
    data: (m, id) => [m.q.network(id)],
  },
  {
    id: "activity",
    label: "Activity",
    component: lazyPreload(() => import("./activity-tab")),
    data: (m, id) => [m.q.activitySummary(id)],
  },
  {
    id: "settings",
    label: "Settings",
    perm: "settings",
    component: lazyPreload(() => import("./settings")),
    data: (m, id) => [m.q.serverSettings(id)],
  },
];

export function tabsFor(server: ServerDetails, can: Can): Tab[] {
  return TABS.filter((t) => (!t.shows || t.shows(server)) && can(t.perm ?? "status", server.id));
}

/** Fetches a tab's code and its first data ahead (the pointer or focus is on its link). */
export function preloadTab(tab: Tab, m: Machine, id: string): void {
  void tab.component.preload();
  for (const options of tab.data?.(m, id) ?? []) void m.queryClient.prefetchQuery(options as never);
}

/** Every tab's code, one per idle moment. */
export function preloadTabs(): void {
  preloadWhenIdle(TABS.map((t) => () => t.component.preload()));
}
