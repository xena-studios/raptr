// The sidebar: a title strip (the window buttons, Raptr, back and forward), a search and
// New server, the servers in sections (ungrouped, then each group; right-click or "…"
// for what you can do), and at the bottom Settings and Raptr's update. It can be dragged
// wider or narrower by its edge, and folded away (⌘B).
import { useQuery } from "@tanstack/react-query";
import { Link, useRouter } from "@tanstack/react-router";
import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  Play,
  Plus,
  Search,
  Settings,
  Square,
  Users,
  X,
} from "lucide-react";
import { type PointerEvent, type ReactNode, useState } from "react";
import { UpdateControl } from "@/components/app-update";
import { Dino } from "@/components/logo";
import { GroupContextMenu, ServerContextMenu, ServerMoreButton } from "@/components/server-menu";
import { StateDot } from "@/components/state";
import { Tip } from "@/components/tip";
import { toast } from "@/components/ui/toast";
import { usePower } from "@/lib/actions";
import {
  clampSidebarWidth,
  modKey,
  SIDEBAR_DEFAULT,
  SIDEBAR_MIN,
  setSidebarWidth,
  TOPBAR,
  toggleSidebar,
  useControlsLeft,
  useHistoryPosition,
  useSidebarWidth,
} from "@/lib/chrome";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { isUp } from "@/lib/format";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr, usingFake } from "@/lib/raptr";
import { openSettings, useSettingsOpen } from "@/lib/settings-modal";
import type { ServerSummary } from "@/lib/types";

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

const LOOSE = "\u0000servers";

export function Sidebar() {
  const servers = useQuery(q.servers());
  const list = servers.data ?? [];
  const width = useSidebarWidth();
  const [query, setQuery] = useState("");
  const folded = useFolded();
  const { loose, groups, flat } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);
  const needle = query.trim().toLowerCase();
  const matches = needle
    ? flat.filter((s) =>
        [s.name, s.game, s.version, s.group, serverLine(s)].some((v) =>
          v?.toLowerCase().includes(needle),
        ),
      )
    : null;

  const row = (s: ServerSummary) => (
    <ServerRow key={s.id} server={s} index={flat.indexOf(s)} groups={groupNames} />
  );

  return (
    <nav
      aria-label="Servers"
      style={{ width }}
      className="relative flex h-full shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground"
    >
      <TitleStrip />

      <div className="flex items-center gap-1 px-2 pb-2">
        <label className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-md px-2 text-sm text-sidebar-muted transition-colors focus-within:bg-sidebar-row-hover focus-within:ring-1 focus-within:ring-ring/60 focus-within:ring-inset hover:bg-sidebar-row-hover">
          <Search className="size-4 shrink-0" />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => e.key === "Escape" && setQuery("")}
            placeholder="Search servers"
            aria-label="Search servers"
            className="min-w-0 flex-1 bg-transparent text-sidebar-foreground outline-none placeholder:text-sidebar-muted"
          />
          {query && (
            <button
              type="button"
              aria-label="Clear the search"
              onClick={() => setQuery("")}
              className="grid size-5 place-items-center rounded text-sidebar-muted hover:text-sidebar-foreground"
            >
              <X className="size-3.5" />
            </button>
          )}
        </label>
        <Tip label={`New server (${modKey}N)`}>
          <Link
            to="/new"
            aria-label="New server"
            className="grid size-8 shrink-0 place-items-center rounded-md text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground"
            activeProps={{ className: "bg-sidebar-row-active text-sidebar-foreground" }}
          >
            <Plus className="size-4" />
          </Link>
        </Tip>
      </div>

      <div className="scroll-fade min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {matches ? (
          <ul className="flex flex-col gap-px">
            {matches.map(row)}
            {matches.length === 0 && (
              <li className="px-2 py-6 text-center text-xs text-sidebar-muted">
                No servers match “{query.trim()}”.
              </li>
            )}
          </ul>
        ) : (
          <>
            {(loose.length > 0 || groups.length === 0) && (
              <Section
                label="Servers"
                count={loose.length}
                running={loose.filter((s) => isUp(s.state)).length}
                open={!folded.has(LOOSE)}
                onToggle={() => folded.toggle(LOOSE)}
              >
                {loose.map(row)}
                {servers.isSuccess && list.length === 0 && <EmptyList />}
              </Section>
            )}
            {groups.map(([name, members]) => (
              <Section
                key={name}
                label={name}
                count={members.length}
                running={members.filter((s) => isUp(s.state)).length}
                open={!folded.has(name)}
                onToggle={() => folded.toggle(name)}
                menu={(header) => (
                  <GroupContextMenu group={name} servers={members} collapsed={folded.groups}>
                    {header}
                  </GroupContextMenu>
                )}
              >
                {members.map(row)}
              </Section>
            ))}
          </>
        )}
      </div>

      <Footer />
      <Rail />
    </nav>
  );
}

/** The top of the sidebar: room for the window buttons and the toggle (app-shell draws
 *  that), Raptr, and back and forward. */
function TitleStrip() {
  const router = useRouter();
  const left = useControlsLeft();
  const { canBack, canForward } = useHistoryPosition();
  const nav =
    "grid size-7 place-items-center rounded-md text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground disabled:pointer-events-none disabled:opacity-35";
  return (
    <div
      data-tauri-drag-region="deep"
      style={{ height: TOPBAR, paddingLeft: left + 28 + 10 }}
      className="flex shrink-0 items-center gap-2 pr-2"
    >
      <Link
        to="/"
        className="flex h-7 min-w-0 items-center gap-1.5 overflow-hidden rounded-md text-sm font-semibold tracking-tight"
      >
        <Dino className="h-3.5 w-auto shrink-0 text-brand" />
        <span className="truncate">Raptr</span>
      </Link>
      <div className="ml-auto flex shrink-0 items-center">
        <Tip label={`Back (${modKey}[)`}>
          <button
            type="button"
            className={nav}
            onClick={() => router.history.back()}
            disabled={!canBack}
            aria-label="Back"
          >
            <ArrowLeft className="size-4" />
          </button>
        </Tip>
        <Tip label={`Forward (${modKey}])`}>
          <button
            type="button"
            className={nav}
            onClick={() => router.history.forward()}
            disabled={!canForward}
            aria-label="Forward"
          >
            <ArrowRight className="size-4" />
          </button>
        </Tip>
      </div>
    </div>
  );
}

function Section({
  label,
  count,
  running,
  open,
  onToggle,
  menu = (header) => header,
  children,
}: {
  label: string;
  count: number;
  running: number;
  open: boolean;
  onToggle: () => void;
  /** Wraps the header, for a group's right-click menu. */
  menu?: (header: ReactNode) => ReactNode;
  children: ReactNode;
}) {
  const header = (
    <button
      type="button"
      aria-expanded={open}
      onClick={onToggle}
      className="flex h-8 w-full items-center gap-2 rounded-md px-2 text-xs font-medium text-sidebar-muted transition-colors hover:text-sidebar-foreground"
    >
      <span className="truncate">{label}</span>
      <span className="h-px flex-1 bg-sidebar-border" />
      <span className="tabular-nums" title={`${running} of ${count} on`}>
        {running > 0 ? `${running}/${count}` : count}
      </span>
      <ChevronDown className={cn("size-3 shrink-0 transition-transform", !open && "-rotate-90")} />
    </button>
  );
  return (
    <section className="mt-2 first:mt-0">
      {menu(header)}
      {open && <ul className="flex flex-col gap-px">{children}</ul>}
    </section>
  );
}

function EmptyList() {
  return (
    <li className="flex flex-col items-center gap-2 px-2 py-6 text-center text-xs text-sidebar-muted">
      No servers yet.
      <Link
        to="/new"
        className="rounded-md border border-sidebar-border px-2.5 py-1 font-medium text-sidebar-foreground hover:bg-sidebar-row-hover"
      >
        + New server
      </Link>
    </li>
  );
}

/** A server: its state, name, loader and version; its players or state on the right,
 *  which turn into start/stop and "…" on hover. */
function ServerRow({
  server: s,
  index,
  groups,
}: {
  server: ServerSummary;
  index: number;
  groups: string[];
}) {
  const power = usePower(s.id);
  const up = s.state === "running";
  const canStart = s.state === "stopped" || s.state === "crashed";
  const quick =
    "grid size-6 place-items-center rounded-md text-sidebar-muted transition-colors hover:bg-sidebar-control hover:text-sidebar-foreground";
  return (
    <li className="group/row relative">
      <ServerContextMenu server={s} groups={groups}>
        <Link
          to="/servers/$id"
          params={{ id: s.id }}
          className="flex items-center gap-2.5 rounded-md px-2.5 py-2 transition-colors hover:bg-sidebar-row-hover focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset data-popup-open:bg-sidebar-row-hover"
          activeProps={{ className: "bg-sidebar-row-active! [&_.name]:text-sidebar-foreground" }}
          title={index >= 0 && index < 9 ? `${s.name} (${modKey}${index + 1})` : undefined}
        >
          <span className="grid size-4 shrink-0 place-items-center">
            <StateDot state={s.state} />
          </span>
          <span className="min-w-0 flex-1">
            <span className="name block truncate text-sm text-sidebar-foreground/90">{s.name}</span>
            <span className="block truncate text-xs text-sidebar-muted">
              {serverLine(s)}
              {s.port ? ` · :${s.port}` : ""}
            </span>
          </span>
          <span className="min-w-8 text-right text-xs tabular-nums transition-opacity group-focus-within/row:opacity-0 group-hover/row:opacity-0">
            <Status server={s} />
          </span>
        </Link>
      </ServerContextMenu>
      <div className="pointer-events-none absolute top-1/2 right-1.5 flex -translate-y-1/2 items-center gap-0.5 opacity-0 transition-opacity group-focus-within/row:pointer-events-auto group-focus-within/row:opacity-100 group-hover/row:pointer-events-auto group-hover/row:opacity-100">
        {canStart && (
          <Tip label="Start">
            <button
              type="button"
              aria-label={`Start ${s.name}`}
              className={quick}
              onClick={() => power.mutate("start")}
            >
              <Play className="size-3.5" />
            </button>
          </Tip>
        )}
        {up && (
          <Tip label="Stop">
            <button
              type="button"
              aria-label={`Stop ${s.name}`}
              className={quick}
              onClick={() => power.mutate("stop")}
            >
              <Square className="size-3.5" />
            </button>
          </Tip>
        )}
        <ServerMoreButton server={s} groups={groups} className={quick} />
      </div>
    </li>
  );
}

/** What's on the right of a server: players while it runs, else its state if it's
 *  doing something or went wrong. */
function Status({ server: s }: { server: ServerSummary }) {
  switch (s.state) {
    case "running":
      return s.players ? (
        <span className="inline-flex items-center gap-1 text-ok-text">
          <Users className="size-3" />
          {s.players.online}/{s.players.max}
        </span>
      ) : (
        <span className="text-ok-text">On</span>
      );
    case "starting":
      return <span className="text-warn-text">Starting</span>;
    case "stopping":
      return <span className="text-warn-text">Stopping</span>;
    case "installing":
      return <span className="text-warn-text">Installing</span>;
    case "crashed":
      return <span className="text-danger-text">Crashed</span>;
    case "install_failed":
      return <span className="text-danger-text">Failed</span>;
    default:
      return null;
  }
}

function Footer() {
  const settingsOpen = useSettingsOpen();
  return (
    <div className="flex flex-col gap-2 px-2 pt-1 pb-2">
      {inDesktop && usingFake && (
        <p className="rounded-md border border-dashed border-warn/50 px-2.5 py-1.5 text-xs text-sidebar-muted">
          <span className="font-medium text-sidebar-foreground">Test servers.</span> Made up,
          nothing runs. Develop → Use Real Servers.
        </p>
      )}
      <div className="flex items-center gap-1">
        <Tip label={`Settings (${modKey},)`} side="top">
          <button
            type="button"
            aria-label="Settings"
            aria-pressed={settingsOpen}
            onClick={() => openSettings()}
            className={cn(
              "grid size-8 place-items-center rounded-lg text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground",
              settingsOpen && "bg-sidebar-row-active text-sidebar-foreground",
            )}
          >
            <Settings className="size-4" />
          </button>
        </Tip>
        <FlavorPill />
        <UpdateControl />
      </div>
    </div>
  );
}

/** The sidebar's edge: drag to resize, drag far in to fold it away, double-click for
 *  the usual width. */
function Rail() {
  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    const rail = e.currentTarget;
    const nav = rail.parentElement;
    if (!nav) return;
    rail.setPointerCapture(e.pointerId);
    const left = nav.getBoundingClientRect().left;
    let last = e.clientX - left;
    // While dragging, only the width changes (no re-render); it's kept on release.
    const move = (ev: globalThis.PointerEvent) => {
      last = ev.clientX - left;
      nav.style.width = `${clampSidebarWidth(last)}px`;
    };
    const up = () => {
      rail.removeEventListener("pointermove", move);
      rail.removeEventListener("pointerup", up);
      document.body.style.cursor = "";
      if (last < SIDEBAR_MIN * 0.6) {
        setSidebarWidth(SIDEBAR_MIN);
        toggleSidebar();
      } else setSidebarWidth(last);
    };
    document.body.style.cursor = "col-resize";
    rail.addEventListener("pointermove", move);
    rail.addEventListener("pointerup", up);
  };
  return (
    <div
      aria-hidden="true"
      onPointerDown={onPointerDown}
      onDoubleClick={() => setSidebarWidth(SIDEBAR_DEFAULT)}
      className="absolute inset-y-0 -right-2 z-10 w-4 cursor-col-resize after:absolute after:inset-y-0 after:left-1/2 after:w-px after:-translate-x-1/2 after:transition-colors hover:after:bg-sidebar-muted/50"
    />
  );
}

/** Which sections are folded: groups in the settings (kept between runs and computers'
 *  copies of the data folder), the ungrouped section on this computer. */
function useFolded() {
  const groups = names(useQuery(q.settings()).data?.settings.collapsed_groups);
  const [loose, setLoose] = useState(() => {
    try {
      return localStorage.getItem("raptr.sidebar.loose") === "folded";
    } catch {
      return false;
    }
  });
  return {
    groups,
    has: (name: string) => (name === LOOSE ? loose : groups.includes(name)),
    toggle: (name: string) => {
      if (name !== LOOSE) return void toggleGroup(name, !groups.includes(name));
      setLoose(!loose);
      try {
        localStorage.setItem("raptr.sidebar.loose", loose ? "open" : "folded");
      } catch {
        // Not remembered.
      }
    },
  };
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

/** Development and beta builds say so, beside Settings. */
function FlavorPill() {
  const version = useQuery(q.hello()).data?.version;
  const flavor = import.meta.env.DEV ? "Dev" : version?.includes("-") ? "Beta" : null;
  if (!flavor) return null;
  return (
    <Tip
      side="top"
      label={`${flavor === "Dev" ? "Development" : "Beta"} build: the Develop menu has the Web Inspector`}
    >
      <span className="rounded-md border border-brand/40 bg-brand-wash px-1.5 py-0.5 font-mono text-[0.65rem] font-semibold tracking-[0.16em] text-brand uppercase">
        {flavor}
      </span>
    </Tip>
  );
}
