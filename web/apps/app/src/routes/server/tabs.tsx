// The server page's tabs. A tab shows only when the server's egg has it: the engine
// says which (players and worlds for Minecraft servers, not proxies; add-ons when the
// game takes them), and through Raptr Cloud only when the person may use it (`perm`).
// Heavy tabs load lazily.
import type { Permission } from "@raptr/protocol";
import { type ComponentType, lazy } from "react";
import type { Can } from "@/lib/caller";
import type { ServerDetails } from "@/lib/types";

export interface Tab {
  id: string;
  label: string;
  component: ComponentType<{ server: ServerDetails }>;
  shows?: (s: ServerDetails) => boolean;
  /** What the person needs to see it (status when not given). */
  perm?: Permission;
}

type Feature = ServerDetails["features"][number];

/** Whether the server's egg has this feature. */
export const has = (s: ServerDetails, f: Feature) => s.features.includes(f);

export const TABS: Tab[] = [
  { id: "console", label: "Console", component: lazy(() => import("./console-tab")) },
  { id: "files", label: "Files", perm: "files.read", component: lazy(() => import("./files")) },
  {
    id: "players",
    label: "Players",
    component: lazy(() => import("./players-tab")),
    shows: (s) => has(s, "players"),
  },
  {
    id: "worlds",
    label: "Worlds",
    perm: "settings",
    component: lazy(() => import("./worlds-tab")),
    // Minecraft's worlds page, or another game's worlds by their files.
    shows: (s) => has(s, "worlds") || s.game_worlds,
  },
  {
    id: "config",
    label: "Config",
    perm: "files.read",
    component: lazy(() => import("./config")),
    // Minecraft's server.properties page, or any game's own config files.
    shows: (s) => has(s, "properties") || s.config_files.length > 0,
  },
  {
    id: "mods",
    label: "Mods",
    perm: "addons",
    component: lazy(() => import("./mods-tab")),
    // Other games' mods (Thunderstore, uMod) and Steam Workshop items.
    shows: (s) => s.mods != null || s.workshop != null,
  },
  {
    id: "addons",
    label: "Add-ons",
    perm: "addons",
    component: lazy(() => import("./addons")),
    shows: (s) => s.addon_kinds.length > 0,
  },
  { id: "backups", label: "Backups", perm: "backups", component: lazy(() => import("./backups")) },
  // Every server, Minecraft or not: anything can use a database.
  {
    id: "databases",
    label: "Databases",
    perm: "admin",
    component: lazy(() => import("./databases-tab")),
  },
  {
    id: "schedules",
    label: "Schedules",
    perm: "settings",
    component: lazy(() => import("./schedules")),
  },
  { id: "network", label: "Network", perm: "settings", component: lazy(() => import("./network")) },
  { id: "activity", label: "Activity", component: lazy(() => import("./activity-tab")) },
  {
    id: "settings",
    label: "Settings",
    perm: "settings",
    component: lazy(() => import("./settings")),
  },
];

export function tabsFor(server: ServerDetails, can: Can): Tab[] {
  return TABS.filter((t) => (!t.shows || t.shows(server)) && can(t.perm ?? "status", server.id));
}
