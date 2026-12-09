// The server page's tabs. A tab shows only when it applies to the server (players and
// worlds for Minecraft, add-ons when the game takes them). Heavy tabs load lazily.
import { type ComponentType, lazy } from "react";
import type { ServerDetails } from "@/lib/types";

export interface Tab {
  id: string;
  label: string;
  component: ComponentType<{ server: ServerDetails }>;
  shows?: (s: ServerDetails) => boolean;
}

const isMinecraft = (s: ServerDetails) =>
  s.recipe.startsWith("minecraft") || (s.game ?? "").toLowerCase().startsWith("minecraft");

export const TABS: Tab[] = [
  { id: "console", label: "Console", component: lazy(() => import("./console-tab")) },
  { id: "files", label: "Files", component: lazy(() => import("./files")) },
  {
    id: "players",
    label: "Players",
    component: lazy(() => import("./players-tab")),
    shows: isMinecraft,
  },
  {
    id: "worlds",
    label: "Worlds",
    component: lazy(() => import("./worlds-tab")),
    shows: isMinecraft,
  },
  {
    id: "config",
    label: "Config",
    component: lazy(() => import("./config")),
    shows: isMinecraft,
  },
  {
    id: "addons",
    label: "Add-ons",
    component: lazy(() => import("./addons-tab")),
    shows: (s) => s.addon_kinds.length > 0,
  },
  { id: "backups", label: "Backups", component: lazy(() => import("./backups-tab")) },
  { id: "schedules", label: "Schedules", component: lazy(() => import("./schedules-tab")) },
  { id: "network", label: "Network", component: lazy(() => import("./network-tab")) },
  { id: "activity", label: "Activity", component: lazy(() => import("./activity-tab")) },
  { id: "settings", label: "Settings", component: lazy(() => import("./settings-tab")) },
];

export function tabsFor(server: ServerDetails): Tab[] {
  return TABS.filter((t) => !t.shows || t.shows(server));
}

export { isMinecraft };
