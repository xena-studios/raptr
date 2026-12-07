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

const isMinecraft = (s: ServerDetails) => s.recipe.startsWith("minecraft");

export const TABS: Tab[] = [
  { id: "console", label: "Console", component: lazy(() => import("./console-tab")) },
];

export function tabsFor(server: ServerDetails): Tab[] {
  return TABS.filter((t) => !t.shows || t.shows(server));
}

export { isMinecraft };
