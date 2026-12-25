// Every read the screens make, as TanStack Query options, so each piece of engine state
// has one key and one place it's fetched. `live.ts` keeps them fresh from the engine's
// events; nothing polls.

import type { RaptrClient } from "@raptr/protocol";
import { infiniteQueryOptions, QueryClient, queryOptions } from "@tanstack/react-query";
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

export type AddonSortKey = "relevance" | "downloads" | "follows" | "newest" | "updated";

/** Modrinth search, 30 a page, for "Show more". */
function addonSearch(
  raptr: RaptrClient,
  id: string,
  kind: AddonKind | null,
  query: string,
  sort: AddonSortKey,
  categories: string[],
) {
  return infiniteQueryOptions({
    queryKey: ["addon-search", id, kind, query, sort, categories],
    queryFn: ({ pageParam }) =>
      raptr.call("addons_search", {
        id,
        kind,
        query: query || null,
        sort,
        categories,
        offset: pageParam,
      }),
    initialPageParam: 0,
    getNextPageParam: (last, pages) => (last.length < 30 ? undefined : pages.length * 30),
    staleTime: 5 * 60_000,
  });
}

/** Every read, against one machine's engine (each machine has its own query cache). */
export function queriesFor(raptr: RaptrClient) {
  return {
    hello: () => queryOptions({ queryKey: ["hello"], queryFn: () => raptr.call("hello") }),
    /** This computer and the machines added to it; machines_changed refreshes it. */
    machines: () =>
      queryOptions({ queryKey: ["machines"], queryFn: () => raptr.call("machines_list") }),
    servers: () =>
      queryOptions({ queryKey: ["servers"], queryFn: () => raptr.call("list_servers") }),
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
      queryOptions({
        queryKey: ["backups", id],
        queryFn: () => raptr.call("backups_list", { id }),
      }),
    /** Under ["backups", id] so a backups_changed event refreshes it too. */
    backupsOverview: (id: string) =>
      queryOptions({
        queryKey: ["backups", id, "overview"],
        queryFn: () => raptr.call("backups_overview", { id }),
      }),
    backupFiles: (id: string, name: string, path: string) =>
      queryOptions({
        queryKey: ["backups", id, "files", name, path],
        queryFn: () => raptr.call("backup_files", { id, name, path: path || null }),
        staleTime: 60_000,
      }),
    destinations: () =>
      queryOptions({
        queryKey: ["destinations"],
        queryFn: () => raptr.call("backup_destinations_list"),
      }),
    addons: (id: string, kind: AddonKind | null, checkUpdates = false) =>
      queryOptions({
        queryKey: ["addons", id, kind, checkUpdates],
        queryFn: () => raptr.call("addons_list", { id, kind, check_updates: checkUpdates }),
      }),
    addonCategories: (id: string, kind: AddonKind | null) =>
      queryOptions({
        queryKey: ["addon-categories", id, kind],
        queryFn: () => raptr.call("addon_categories", { id, kind }),
        staleTime: 60 * 60_000,
      }),
    addonProject: (id: string, kind: AddonKind | null, project: string) =>
      queryOptions({
        queryKey: ["addons", id, "project", kind, project],
        queryFn: () => raptr.call("addon_project", { id, kind, project }),
        staleTime: 5 * 60_000,
      }),
    players: (id: string) =>
      queryOptions({
        queryKey: ["players", id],
        queryFn: () => raptr.call("players_list", { id }),
      }),
    worlds: (id: string) =>
      queryOptions({ queryKey: ["worlds", id], queryFn: () => raptr.call("worlds_list", { id }) }),
    serverSettings: (id: string) =>
      queryOptions({
        queryKey: ["server-settings", id],
        queryFn: () => raptr.call("server_settings", { id }),
      }),
    schedules: (id: string) =>
      queryOptions({
        queryKey: ["schedules", id],
        queryFn: () => raptr.call("schedules_list", { id }),
      }),
    scheduleTemplates: (id: string) =>
      queryOptions({
        queryKey: ["schedule-templates", id],
        queryFn: () => raptr.call("schedule_templates", { id }),
      }),
    trash: (id: string) =>
      queryOptions({ queryKey: ["trash", id], queryFn: () => raptr.call("trash_list", { id }) }),
    network: (id: string) =>
      queryOptions({
        queryKey: ["network", id],
        queryFn: () => raptr.call("network_info", { id }),
      }),
    networkCheck: (id: string) =>
      queryOptions({
        queryKey: ["network", id, "check"],
        queryFn: () => raptr.call("network_check", { id }),
        enabled: false,
        retry: false,
        staleTime: Number.POSITIVE_INFINITY,
      }),
    upnpMappings: () =>
      queryOptions({
        queryKey: ["router", "mappings"],
        queryFn: () => raptr.call("upnp_mappings"),
        retry: false,
        staleTime: 30_000,
      }),
    listPing: (id: string, running: boolean) =>
      queryOptions({
        queryKey: ["network", id, "ping", running],
        queryFn: () => raptr.call("server_list_ping", { id }),
        enabled: running,
        retry: false,
        refetchInterval: running ? 15_000 : false,
      }),
    activitySummary: (id: string) =>
      queryOptions({
        queryKey: ["activity", id, "summary"],
        queryFn: () => raptr.call("activity_summary", { id, days: 7 }),
      }),
    diskUsage: (id: string) =>
      queryOptions({
        queryKey: ["disk-usage", id],
        queryFn: () => raptr.call("disk_usage", { id }),
        staleTime: 60_000,
      }),
    router: () =>
      queryOptions({
        queryKey: ["router"],
        queryFn: () => raptr.call("router_info"),
        retry: false,
        staleTime: 5 * 60_000,
      }),
    playit: () =>
      queryOptions({ queryKey: ["playit"], queryFn: () => raptr.call("playit_account") }),
    tools: () =>
      queryOptions({
        queryKey: ["tools"],
        queryFn: () => raptr.call("tools_list"),
        staleTime: 60_000,
      }),
    aiTools: () =>
      queryOptions({ queryKey: ["ai-tools"], queryFn: () => raptr.call("ai_tools_list") }),
    engines: () =>
      queryOptions({ queryKey: ["engines"], queryFn: () => raptr.call("container_engines") }),
    doctor: () => queryOptions({ queryKey: ["doctor"], queryFn: () => raptr.call("doctor") }),
    /** The machine's GitHub sign-in, for private repos. */
    github: () =>
      queryOptions({ queryKey: ["github"], queryFn: () => raptr.call("github_status") }),
    /** Whether it's linked to a blueprint, and its last sync. The engine looks for new
     *  changes on its branch every 10 minutes by itself, so this is read again as often
     *  (it's only the engine's note, no fetch). */
    blueprint: (id: string) =>
      queryOptions({
        queryKey: ["blueprint", id],
        queryFn: () => raptr.call("blueprint_status", { id }),
        refetchInterval: 10 * 60_000,
      }),
    /** Its syncs, newest first. */
    blueprintReleases: (id: string, linked: boolean) =>
      queryOptions({
        queryKey: ["blueprint", id, "releases"],
        queryFn: () => raptr.call("blueprint_releases", { id }),
        enabled: linked,
      }),
    /** The servers here following the same blueprint, in start order (its network). */
    blueprintNetwork: (id: string, linked: boolean) =>
      queryOptions({
        queryKey: ["blueprint", id, "network"],
        queryFn: () => raptr.call("blueprint_network", { id }),
        enabled: linked,
      }),
    /** What a sync would change now. It fetches the blueprint's repo, so it's kept a while;
     *  under ["blueprint", id] so a link, sync or secret refreshes it too. */
    blueprintPreview: (id: string, linked: boolean) =>
      queryOptions({
        queryKey: ["blueprint", id, "preview"],
        // Reading the repo also settles whether it can be read (the status's problem).
        queryFn: ({ client }) =>
          raptr
            .call("blueprint_preview", { id })
            .finally(() => client.invalidateQueries({ queryKey: ["blueprint", id], exact: true })),
        enabled: linked,
        retry: false,
        staleTime: 5 * 60_000,
      }),
    /** Database hosts; databases_changed refreshes everything under ["db-hosts"]. */
    dbHosts: () =>
      queryOptions({ queryKey: ["db-hosts"], queryFn: () => raptr.call("db_hosts_list") }),
    dbBackups: (host: string) =>
      queryOptions({
        queryKey: ["db-hosts", host, "backups"],
        queryFn: () => raptr.call("db_host_backups", { id: host }),
      }),
    /** What a host can update to, and how its latest update is going. */
    dbUpdates: (host: string) =>
      queryOptions({
        queryKey: ["db-hosts", host, "updates"],
        queryFn: () => raptr.call("db_host_updates", { id: host }),
      }),
    /** Fetched when asked (the Logs section's Refresh), not on every change. */
    dbLogs: (host: string) =>
      queryOptions({
        queryKey: ["db-logs", host],
        queryFn: () => raptr.call("db_host_logs", { id: host, lines: 200 }),
        staleTime: 0,
      }),
    /** A host's numbers. Asking keeps it watched for a minute, so db_host_stats events
     *  (which patch this) keep coming; asked again every half minute while shown. */
    dbMetrics: (host: string) =>
      queryOptions({
        queryKey: ["db-metrics", host],
        queryFn: () => raptr.call("db_host_metrics", { id: host }),
        refetchInterval: 30_000,
        refetchIntervalInBackground: false,
      }),
    /** What happened to a host; its state, alert and backup events refresh it. */
    dbActivity: (host: string) =>
      queryOptions({
        queryKey: ["db-activity", host],
        queryFn: () => raptr.call("db_host_activity", { id: host, limit: 50 }),
      }),
    /** A host's backups under way (and just finished); database_job events patch it. */
    dbJobs: (host: string) =>
      queryOptions({
        queryKey: ["db-jobs", host],
        queryFn: () => raptr.call("database_jobs", { id: host }),
      }),
    /** Every database, or one server's; databases_changed refreshes everything under ["databases"]. */
    databases: (server: string | null = null) =>
      queryOptions({
        queryKey: ["databases", "list", server],
        queryFn: () => raptr.call("databases_list", { server }),
      }),
    dbConnection: (id: string, server: string | null = null) =>
      queryOptions({
        queryKey: ["databases", "connection", id, server],
        queryFn: () => raptr.call("database_connection", { id, server }),
      }),
    /** Every backup that holds one database (its host's and its servers'). */
    databaseBackups: (id: string) =>
      queryOptions({
        queryKey: ["databases", "backups", id],
        queryFn: () => raptr.call("database_backups", { id }),
      }),
    /** One database's imports and exports. */
    databaseJobs: (id: string) =>
      queryOptions({
        queryKey: ["databases", "jobs", id],
        queryFn: () => raptr.call("database_jobs", { id }),
      }),
    dbPlugins: (server: string) =>
      queryOptions({
        queryKey: ["databases", "plugins", server],
        queryFn: () => raptr.call("database_plugins", { server }),
      }),
    updateCheck: (id: string) =>
      queryOptions({
        queryKey: ["update-check", id],
        queryFn: () => raptr.call("update_check", { id }),
        staleTime: 30 * 60_000,
      }),
    addonSearch: (
      id: string,
      kind: AddonKind | null,
      query: string,
      sort: AddonSortKey,
      categories: string[],
    ) => addonSearch(raptr, id, kind, query, sort, categories),
  };
}

export type Queries = ReturnType<typeof queriesFor>;

/** This computer's engine's reads (screens use `useMachine().q`, for theirs). */
export const q = queriesFor(raptr);

/** Everything about one server, after it changed a lot (a restore, a switch of world). */
export function refreshServer(id: string, client: QueryClient = queryClient): void {
  for (const key of [
    "server",
    "server-settings",
    "files",
    "trash",
    "backups",
    "addons",
    "players",
    "worlds",
    "config",
    "schedules",
    "activity",
    "update-check",
  ]) {
    void client.invalidateQueries({ queryKey: [key, id] });
  }
  void client.invalidateQueries({ queryKey: ["servers"] });
}
