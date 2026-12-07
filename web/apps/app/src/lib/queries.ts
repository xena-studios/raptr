// Every read the screens make, as TanStack Query options, so each piece of engine state
// has one key and one place it's fetched. `live.ts` keeps them fresh from the engine's
// events; nothing polls.

import { QueryClient, queryOptions } from "@tanstack/react-query";
import { raptr } from "./raptr";
import type { AddonKind } from "./types";

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      // Events invalidate what changed; there's no network to go stale on.
      staleTime: Number.POSITIVE_INFINITY,
      retry: 1,
      refetchOnWindowFocus: false,
    },
  },
});

export const q = {
  hello: () => queryOptions({ queryKey: ["hello"], queryFn: () => raptr.call("hello") }),
  servers: () => queryOptions({ queryKey: ["servers"], queryFn: () => raptr.call("list_servers") }),
  server: (id: string) =>
    queryOptions({
      queryKey: ["server", id],
      queryFn: () => raptr.call("server_status", { id }),
    }),
  settings: () =>
    queryOptions({ queryKey: ["settings"], queryFn: () => raptr.call("settings_get") }),
  eggs: (query = "", category: string | null = null) =>
    queryOptions({
      queryKey: ["eggs", query, category],
      queryFn: () =>
        raptr.call("eggs_search", {
          query: query || null,
          category: (category as never) ?? null,
          limit: 200,
        }),
    }),
  versions: (egg: string, unstable = false) =>
    queryOptions({
      queryKey: ["versions", egg, unstable],
      queryFn: () => raptr.call("versions", { egg, include_unstable: unstable, limit: 100 }),
      staleTime: 10 * 60_000,
    }),
  files: (id: string, path: string) =>
    queryOptions({
      queryKey: ["files", id, path],
      queryFn: () => raptr.call("list_files", { id, path }),
    }),
  file: (id: string, path: string) =>
    queryOptions({
      queryKey: ["file", id, path],
      queryFn: () => raptr.call("read_file", { id, path }),
      gcTime: 0,
    }),
  backups: (id: string) =>
    queryOptions({ queryKey: ["backups", id], queryFn: () => raptr.call("backups_list", { id }) }),
  addons: (id: string, kind: AddonKind | null, checkUpdates = false) =>
    queryOptions({
      queryKey: ["addons", id, kind, checkUpdates],
      queryFn: () => raptr.call("addons_list", { id, kind, check_updates: checkUpdates }),
    }),
  addonSearch: (id: string, kind: AddonKind | null, query: string) =>
    queryOptions({
      queryKey: ["addon-search", id, kind, query],
      queryFn: () => raptr.call("addons_search", { id, kind, query: query || null }),
      staleTime: 5 * 60_000,
    }),
  players: (id: string) =>
    queryOptions({ queryKey: ["players", id], queryFn: () => raptr.call("players_list", { id }) }),
  worlds: (id: string) =>
    queryOptions({ queryKey: ["worlds", id], queryFn: () => raptr.call("worlds_list", { id }) }),
  updateCheck: (id: string) =>
    queryOptions({
      queryKey: ["update-check", id],
      queryFn: () => raptr.call("update_check", { id }),
      staleTime: 30 * 60_000,
    }),
};

/** Everything about one server, after it changed a lot (a restore, a switch of world). */
export function refreshServer(id: string): void {
  for (const key of ["server", "files", "backups", "addons", "players", "worlds", "update-check"]) {
    void queryClient.invalidateQueries({ queryKey: [key, id] });
  }
  void queryClient.invalidateQueries({ queryKey: ["servers"] });
}
