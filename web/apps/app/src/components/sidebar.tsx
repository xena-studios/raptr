// The sidebar: every server with its state, in groups if you make them (right-click a
// server or a group for what you can do), a way to make another, and at the bottom the
// settings and, when there's one, Raptr's update.
// On macOS the window buttons sit in a strip at the top that drags the window;
// the full logo goes below them.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronRight, Plus, Settings } from "lucide-react";
import { useEffect, useState } from "react";
import { UpdateButton } from "@/components/app-update";
import { Wordmark } from "@/components/logo";
import { GroupContextMenu, ServerContextMenu } from "@/components/server-menu";
import { StateDot } from "@/components/state";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { isUp } from "@/lib/format";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr, usingFake } from "@/lib/raptr";
import type { ServerSummary } from "@/lib/types";
import { useAppUpdate } from "@/lib/updates";

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl+";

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

/** Whether the window is full screen, where macOS hides the window buttons. */
function useFullscreen(): boolean {
  const [full, setFull] = useState(false);
  useEffect(() => {
    if (!inDesktop || !isMac) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
      const win = getCurrentWindow();
      const check = () => void win.isFullscreen().then((f) => !gone && setFull(f));
      check();
      const unlisten = await win.onResized(check);
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, []);
  return full;
}

export function Sidebar() {
  const servers = useQuery(q.servers());
  const list = servers.data ?? [];
  const up = list.filter((s) => isUp(s.state)).length;
  const checks = useQuery(q.settings()).data?.settings.check_for_updates !== false;
  const update = useAppUpdate(checks);
  const fullscreen = useFullscreen();
  const version = useQuery(q.hello()).data?.version;
  const flavor = import.meta.env.DEV ? "DEV" : version?.includes("-") ? "BETA" : null;
  const collapsed = names(useQuery(q.settings()).data?.settings.collapsed_groups);
  const { loose, groups, flat } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);

  return (
    <nav aria-label="Servers" className="flex h-full w-60 shrink-0 flex-col border-r bg-sunken">
      {inDesktop && isMac && !fullscreen && <div data-tauri-drag-region className="h-9 shrink-0" />}
      <div data-tauri-drag-region className="flex h-14 shrink-0 items-center px-4">
        <Link to="/" aria-label="Raptr home" className="rounded-md">
          <Wordmark />
        </Link>
        {flavor && <FlavorBadge label={flavor} />}
      </div>

      <div className="px-2 pb-2">
        <Link
          to="/new"
          className="flex h-8 items-center gap-2 rounded-md border border-dashed px-2.5 font-mono text-[0.7rem] tracking-wider text-muted-foreground uppercase transition-colors hover:border-brand/60 hover:text-foreground"
          activeProps={{ className: "border-brand/60 text-foreground bg-brand-wash" }}
          title={`New server (${modKey}N)`}
        >
          <Plus className="size-3.5" />
          New server
        </Link>
      </div>

      <div className="flex items-center justify-between px-4 pt-2 pb-1">
        <span className="font-mono text-[0.65rem] tracking-[0.2em] text-muted-foreground uppercase">
          Servers
        </span>
        {list.length > 0 && (
          <span className="font-mono text-[0.65rem] text-muted-foreground tabular-nums">
            {up}/{list.length} on
          </span>
        )}
      </div>

      <ul className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {loose.map((s) => (
          <ServerRow key={s.id} server={s} index={flat.indexOf(s)} groups={groupNames} />
        ))}
        {groups.map(([name, members]) => {
          const shut = collapsed.includes(name);
          const on = members.filter((m) => isUp(m.state)).length;
          return (
            <li key={name} className="mt-2">
              <GroupContextMenu group={name} servers={members} collapsed={collapsed}>
                <button
                  type="button"
                  aria-expanded={!shut}
                  onClick={() => void toggleGroup(name, !shut)}
                  className="flex w-full items-center gap-1.5 rounded-md px-2 py-1 text-left text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                >
                  <ChevronRight
                    className={cn("size-3.5 shrink-0 transition-transform", !shut && "rotate-90")}
                  />
                  <span className="min-w-0 flex-1 truncate font-mono text-[0.65rem] tracking-[0.16em] uppercase">
                    {name}
                  </span>
                  <span className="font-mono text-[0.65rem] tabular-nums">
                    {on > 0 ? `${on}/${members.length}` : members.length}
                  </span>
                </button>
              </GroupContextMenu>
              {!shut && (
                <ul className="mt-0.5 ml-3 border-l pl-1">
                  {members.map((s) => (
                    <ServerRow key={s.id} server={s} index={flat.indexOf(s)} groups={groupNames} />
                  ))}
                </ul>
              )}
            </li>
          );
        })}
        {servers.isSuccess && list.length === 0 && (
          <li className="px-2 py-3 text-xs text-muted-foreground">No servers yet.</li>
        )}
      </ul>

      <div className="flex h-12 shrink-0 items-center gap-2 border-t px-2">
        <Link
          to="/settings/$section"
          params={{ section: "general" }}
          aria-label="Settings"
          title={`Settings (${modKey},)`}
          className="grid size-8 shrink-0 place-items-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          activeProps={{ className: "bg-muted text-foreground" }}
        >
          <Settings className="size-4" />
        </Link>
        {update.data && <UpdateButton update={update.data} />}
      </div>
    </nav>
  );
}

/** Development and beta builds say so, and say when they're on the test servers. */
function FlavorBadge({ label }: { label: string }) {
  return (
    <span
      className="ml-auto flex flex-col items-end gap-0.5"
      title={
        usingFake
          ? `${label === "DEV" ? "Development" : "Beta"} build, on made-up test servers (Develop → Use Real Servers)`
          : `${label === "DEV" ? "Development" : "Beta"} build: Develop menu has the Web Inspector`
      }
    >
      <span className="rounded border border-brand/50 bg-brand-wash px-1.5 py-px font-mono text-[0.6rem] font-semibold tracking-[0.2em] text-brand">
        {label}
      </span>
      {inDesktop && usingFake && (
        <span className="font-mono text-[0.55rem] tracking-wider text-muted-foreground uppercase">
          Test servers
        </span>
      )}
    </span>
  );
}

/** The folded groups, as the settings keep them. */
const names = (v: unknown): string[] =>
  Array.isArray(v) ? v.filter((g): g is string => typeof g === "string") : [];

/** Folds a group shut or open; remembered in the settings. */
async function toggleGroup(group: string, shut: boolean): Promise<void> {
  const key = q.settings().queryKey;
  const current = queryClient.getQueryData(key);
  const list = names(current?.settings.collapsed_groups);
  const next = shut ? [...list.filter((g) => g !== group), group] : list.filter((g) => g !== group);
  if (current)
    queryClient.setQueryData(key, {
      ...current,
      settings: { ...current.settings, collapsed_groups: next },
    });
  try {
    queryClient.setQueryData(key, await raptr.call("settings_set", { collapsed_groups: next }));
  } catch (e) {
    toast.error("Couldn't fold the group", message(e));
    void queryClient.invalidateQueries({ queryKey: key });
  }
}

function ServerRow({
  server: s,
  index,
  groups,
}: {
  server: ServerSummary;
  index: number;
  groups: string[];
}) {
  return (
    <li>
      <ServerContextMenu server={s} groups={groups}>
        <Link
          to="/servers/$id"
          params={{ id: s.id }}
          className="group flex items-center gap-2.5 rounded-md px-2 py-1.5 text-sm transition-colors hover:bg-muted data-popup-open:bg-muted"
          activeProps={{ className: "bg-muted [&_.name]:text-foreground" }}
          title={index >= 0 && index < 9 ? `${s.name} (${modKey}${index + 1})` : s.name}
        >
          <StateDot state={s.state} />
          <span className="min-w-0 flex-1">
            <span className="name block truncate text-foreground/85">{s.name}</span>
            <span className="block truncate text-xs text-muted-foreground">
              {s.game ?? s.recipe}
            </span>
          </span>
          {s.players && s.state === "running" && (
            <span className="font-mono text-[0.65rem] text-muted-foreground tabular-nums">
              {s.players.online}/{s.players.max}
            </span>
          )}
        </Link>
      </ServerContextMenu>
    </li>
  );
}
