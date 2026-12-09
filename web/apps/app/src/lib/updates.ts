// Raptr updating itself (the desktop app's updater). In a browser there's nothing to
// update.
import { queryOptions, useQuery } from "@tanstack/react-query";
import { inDesktop } from "./raptr";

export interface AppUpdate {
  version: string;
  current: string;
  notes: string | null;
  date: string | null;
}

export type Progress =
  | { type: "downloading"; done: number; total: number | null }
  | { type: "stopping" }
  | { type: "installing" };

export async function checkForUpdate(): Promise<AppUpdate | null> {
  if (!inDesktop) return null;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<AppUpdate | null>("app_update_check");
}

/** Installs `version` (the one the person confirmed), stopping the servers, and
 *  restarts. Doesn't return on success. */
export async function installUpdate(
  version: string,
  onProgress: (p: Progress) => void,
): Promise<void> {
  const { Channel, invoke } = await import("@tauri-apps/api/core");
  const channel = new Channel<Progress>();
  channel.onmessage = onProgress;
  await invoke("app_update_install", { version, progress: channel });
}

/** The one query for Raptr's update (the sidebar, Settings and the menu bar share it). */
export const appUpdateQuery = queryOptions({
  queryKey: ["app-update"],
  queryFn: checkForUpdate,
  retry: false,
});

/** The update on offer, checked at start and twice a day while checks are on. */
export function useAppUpdate(enabled: boolean) {
  return useQuery({
    ...appUpdateQuery,
    enabled: enabled && inDesktop,
    staleTime: 12 * 60 * 60_000,
    refetchInterval: 12 * 60 * 60_000,
  });
}
