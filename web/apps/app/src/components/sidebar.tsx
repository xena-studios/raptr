// The sidebar: a title strip (the window buttons, Raptr, back and forward), a search and
// New server, the servers in sections (ungrouped, then each group; right-click or "…"
// for what you can do), and at the bottom Settings, Databases and the docs side by side,
// and Raptr's update. It can be dragged
// wider or narrower by its edge, and folded away (⌘B).

import { isCloudMachine, isUsable } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import {
  ArrowLeft,
  ArrowRight,
  BookOpen,
  ChevronDown,
  Code,
  Database,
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
import { MachineSection, NewMenu, openAddMachine } from "@/components/machines";
import { useAskIfPlaying } from "@/components/power";
import { GroupContextMenu, ServerContextMenu, ServerMoreButton } from "@/components/server-menu";
import { StateDot } from "@/components/state";
import { Tip } from "@/components/tip";
import { toast } from "@/components/ui/toast";
import { usePower } from "@/lib/actions";
import { usePerm } from "@/lib/caller";
import {
  clampSidebarWidth,
  modKey,
  SIDEBAR_DEFAULT,
  SIDEBAR_MIN,
  setSidebarWidth,
  TOPBAR,
  titleContentLeft,
  toggleSidebar,
  useControlsLeft,
  useHistoryPosition,
  useSidebarWidth,
} from "@/lib/chrome";
import { SettingsPanel } from "@/lib/chunks";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { canStart, isUp, playerCount } from "@/lib/format";
import { Link } from "@/lib/link";
import {
  LOCAL,
  type Machine,
  MachineProvider,
  machineFor,
  useConnection,
  useMachine,
} from "@/lib/machine";
import { type MachineView, useRemoteMachines } from "@/lib/machine-list";
import { SOURCE_URL } from "@/lib/mode";
import { onIntent } from "@/lib/preload";
import { q } from "@/lib/queries";
import { inDesktop, usingFake, webBuild } from "@/lib/raptr";
import { serverLine, sidebarOrder } from "@/lib/servers";
import { openSettings, useSettingsOpen } from "@/lib/settings-modal";
import { shown, usePrefer, useTwins } from "@/lib/twins";
import type { ServerSummary } from "@/lib/types";
import { HostDot, hostStateLabel } from "@/routes/databases/shared";
import { TABS } from "@/routes/server/tabs";

const LOOSE = "\u0000servers";

/** The sidebar; `drawer` on phones, where it slides over the screen. */
export function Sidebar({ drawer = false }: { drawer?: boolean }) {
  const width = useSidebarWidth();
  const [query, setQuery] = useState("");
  const remotes = useRemoteMachines();
  const needle = query.trim().toLowerCase();

  return (
    <nav
      aria-label="Servers"
      style={{ width: drawer ? "min(85vw, 320px)" : clampSidebarWidth(width) }}
      className="relative flex h-full shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground"
    >
      <TitleStrip />

      <div className="flex items-center gap-1 px-2 pb-2">
        <label className="flex h-8 min-w-0 flex-1 items-center gap-2 rounded-sm px-2 text-sm text-sidebar-muted coarse:h-10 transition-colors focus-within:bg-sidebar-row-hover focus-within:ring-1 focus-within:ring-ring/60 focus-within:ring-inset hover:bg-sidebar-row-hover">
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
        {remotes.length === 0 && !webBuild ? (
          <Tip label={`New server (${modKey}N)`}>
            <Link
              to="/new"
              aria-label="New server"
              className="grid size-8 shrink-0 place-items-center rounded-sm text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground coarse:size-10"
              activeProps={{ className: "bg-sidebar-row-active text-sidebar-foreground" }}
            >
              <Plus className="size-4" />
            </Link>
          </Tip>
        ) : (
          <NewMenu />
        )}
      </div>

      <div className="scroll-fade min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {webBuild && remotes.length === 0 ? (
          <NoMachines />
        ) : remotes.length === 0 ? (
          <ServerList needle={needle} query={query} />
        ) : (
          <>
            {!webBuild && (
              <MachineSection id={LOCAL}>
                <ServerList needle={needle} query={query} inMachine />
              </MachineSection>
            )}
            {remotes.map((m) => (
              <TwinGate key={m.id} machine={m} remotes={remotes}>
                <MachineProvider id={m.id}>
                  <MachineSection id={m.id}>
                    <ServerList needle={needle} query={query} inMachine />
                  </MachineSection>
                </MachineProvider>
              </TwinGate>
            ))}
          </>
        )}
      </div>

      <Footer />
      {!drawer && <Rail />}
    </nav>
  );
}

/**
 * A machine reachable both ways (over SSH, and through Raptr Cloud as the same engine)
 * shows once: the preferred way while it works, else the other. Both connections stay up
 * so either can take over. The Cloud twin of this computer never shows.
 */
function TwinGate({
  machine,
  remotes,
  children,
}: {
  machine: MachineView;
  remotes: MachineView[];
  children: ReactNode;
}) {
  const twins = useTwins();
  const prefer = usePrefer();
  const cloud = isCloudMachine(machine.id);
  let twin: string | null = null;
  if (cloud) {
    for (const [other, linked] of twins)
      if (linked === machine.id && (other === LOCAL || remotes.some((r) => r.id === other)))
        twin = other;
  } else {
    const linked = twins.get(machine.id);
    if (linked && remotes.some((r) => r.id === linked)) twin = linked;
  }
  const mine = useConnection(machine.id);
  const theirs = useConnection(twin ?? LOCAL);
  if (!twin) return children;
  if (twin === LOCAL) return null;
  // Keep the hidden way connected, so the gate sees when it works.
  machineFor(twin);
  return shown(cloud ? "cloud" : "ssh", isUsable(mine), isUsable(theirs), prefer) ? children : null;
}

/** The web app with no machines yet: the way to link one. */
function NoMachines() {
  return (
    <div className="flex flex-col items-center gap-3 px-3 py-8 text-center">
      <p className="text-xs text-pretty text-sidebar-muted">
        No machines yet. Link one to run servers from here.
      </p>
      <button
        type="button"
        onClick={() => openAddMachine("code")}
        className="inline-flex items-center gap-1.5 rounded-sm border border-sidebar-border px-2.5 py-1.5 font-mono text-[11px] tracking-wide text-sidebar-foreground uppercase transition-[background-color,transform] duration-150 hover:bg-sidebar-row-hover active:scale-[0.97]"
      >
        <Plus className="size-3.5" aria-hidden="true" /> Add a machine
      </button>
    </div>
  );
}

/** One machine's servers: ungrouped, then each group (or what matches the search). Inside
 *  a machine's section, ungrouped servers need no heading of their own. */
function ServerList({
  needle,
  query,
  inMachine = false,
}: {
  needle: string;
  query: string;
  inMachine?: boolean;
}) {
  const { q } = useMachine();
  const servers = useQuery(q.servers());
  const list = servers.data ?? [];
  const folded = useFolded();
  const { loose, groups, flat } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);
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

  if (matches)
    return (
      <ul className="flex flex-col gap-px">
        {matches.map(row)}
        {matches.length === 0 && (
          <li className="px-2 py-6 text-center text-xs text-sidebar-muted">
            No servers match “{query.trim()}”.
          </li>
        )}
      </ul>
    );
  return (
    <>
      {inMachine && groups.length === 0 ? (
        <ul className="flex flex-col gap-px">
          {loose.map(row)}
          {servers.isSuccess && list.length === 0 && <EmptyList />}
        </ul>
      ) : (
        (loose.length > 0 || groups.length === 0) && (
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
        )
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
  );
}

/** The top of the sidebar: room for the window buttons and the toggle (app-shell draws
 *  that), Raptr, and back and forward. */
function TitleStrip() {
  const router = useRouter();
  const left = useControlsLeft();
  const { canBack, canForward } = useHistoryPosition();
  const nav =
    "grid size-7 place-items-center rounded-sm text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground disabled:pointer-events-none disabled:opacity-35 coarse:size-9";
  return (
    <div
      data-tauri-drag-region="deep"
      style={{ height: TOPBAR, paddingLeft: titleContentLeft(left) }}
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
      className="flex h-8 w-full items-center gap-2 rounded-sm px-2 text-sidebar-muted transition-colors hover:text-sidebar-foreground coarse:h-10"
    >
      <span className="kicker truncate">{label}</span>
      <span className="h-px flex-1 bg-sidebar-border" />
      {running > 0 && (
        <span className="text-xs tabular-nums" title={`${running} of ${count} running`}>
          {running} running
        </span>
      )}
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
  const { id } = useMachine();
  return (
    <li className="flex flex-col items-center gap-2 px-2 py-6 text-center text-xs text-sidebar-muted">
      No servers yet.
      <Link
        to="/new"
        search={id === LOCAL ? {} : { machine: id }}
        className="rounded-md border border-sidebar-border px-2.5 py-1 font-medium text-sidebar-foreground hover:bg-sidebar-row-hover"
      >
        + New server
      </Link>
    </li>
  );
}

/** A server: its state, name, loader and version; its state (and players) on the right,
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
  const ask = useAskIfPlaying(s.players?.online);
  const machine = useMachine();
  // On the way to it: its page's data and its console's code.
  const intent = onIntent(() => {
    void machine.queryClient.prefetchQuery(machine.q.server(s.id));
    return TABS[0]?.component.preload();
  });
  const mayPower = usePerm()("power", s.id);
  const up = s.state === "running" && mayPower;
  const startable = canStart(s.state) && mayPower;
  const quick =
    "grid size-6 place-items-center rounded-sm text-sidebar-muted transition-colors hover:bg-sidebar-control hover:text-sidebar-foreground";
  return (
    <li className="group/row relative">
      <ServerContextMenu server={s} groups={groups}>
        <Link
          to="/servers/$id"
          params={{ id: s.id }}
          className="flex items-center gap-2.5 rounded-sm px-2.5 py-2 transition-colors duration-150 hover:bg-sidebar-row-hover focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset data-popup-open:bg-sidebar-row-hover coarse:py-2.5"
          activeProps={{
            className: "bg-brand-wash! [&_.name]:font-medium [&_.name]:text-sidebar-foreground",
          }}
          title={index >= 0 && index < 9 ? `${s.name} (${modKey}${index + 1})` : s.name}
          {...intent}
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
          <span className="flex min-w-8 shrink-0 flex-col items-end text-xs leading-4 tabular-nums transition-opacity duration-150 group-focus-within/row:opacity-0 group-hover/row:opacity-0">
            <Status server={s} />
          </span>
        </Link>
      </ServerContextMenu>
      <div className="pointer-events-none absolute top-1/2 right-1.5 flex -translate-y-1/2 items-center gap-0.5 opacity-0 transition-opacity group-focus-within/row:pointer-events-auto group-focus-within/row:opacity-100 group-hover/row:pointer-events-auto group-hover/row:opacity-100">
        {startable && (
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
              onClick={() => void ask("stop").then((ok) => ok && power.mutate("stop"))}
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

/** What's on the right of a server: its state (with players while it runs), unless
 *  it's simply stopped. */
function Status({ server: s }: { server: ServerSummary }) {
  switch (s.state) {
    case "running":
      return (
        <>
          <span className="whitespace-nowrap text-ok-text">Running</span>
          {s.players && (
            <span
              className="inline-flex items-center gap-1 whitespace-nowrap text-sidebar-muted"
              title={
                s.players.max > 0
                  ? `${s.players.online} of ${s.players.max} playing`
                  : `${s.players.online} playing`
              }
            >
              <Users className="size-3" aria-label="Players" />
              {playerCount(s.players)}
            </span>
          )}
        </>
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

/** The bottom row's small icon buttons (their names are in the tooltips). */
const FOOT_BUTTON =
  "grid size-8 shrink-0 place-items-center rounded-md text-sidebar-muted transition-[color,background-color,transform] duration-150 hover:bg-sidebar-row-hover hover:text-sidebar-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none active:scale-[0.94] coarse:size-10";

/** Databases, with a dot for its hosts (the one that needs a look, else the first). */
function DatabasesButton() {
  const hosts = useQuery(q.dbHosts()).data ?? [];
  const shown = hosts.find((h) => h.state !== "running" && h.state !== "stopped") ?? hosts[0];
  const states = hosts.map((h) => `${h.name}: ${hostStateLabel[h.state]}`).join(", ");
  return (
    <Tip side="top" label={hosts.length ? `Databases · ${states}` : "Databases"}>
      <Link
        to="/databases"
        aria-label={hosts.length ? `Databases, ${states}` : "Databases"}
        className={FOOT_BUTTON}
        activeProps={{ className: "bg-sidebar-row-active! text-sidebar-foreground!" }}
      >
        <span className="relative">
          <Database className="size-4" aria-hidden="true" />
          {shown && (
            <HostDot
              state={shown.state}
              className="absolute -top-0.5 -right-1 size-1.5 ring-2 ring-sidebar"
            />
          )}
        </span>
      </Link>
    </Tip>
  );
}

/** The bottom row: small Settings, Databases and Docs buttons, then the build and Raptr's
 *  update at the other end. */
function Footer() {
  const settingsOpen = useSettingsOpen();
  return (
    <div className="flex flex-col gap-2 border-t border-sidebar-border px-2 pt-2 pb-[max(0.5rem,env(safe-area-inset-bottom))]">
      {inDesktop && usingFake && (
        <p className="rounded-md border border-dashed border-warn/50 px-2.5 py-1.5 text-xs text-sidebar-muted">
          <span className="font-medium text-sidebar-foreground">Test servers.</span> Made up,
          nothing runs. Develop → Use Real Servers.
        </p>
      )}
      <div className="flex items-center gap-0.5">
        <Tip label={`Settings (${modKey},)`} side="top">
          <button
            type="button"
            aria-label="Settings"
            aria-pressed={settingsOpen}
            onClick={() => openSettings()}
            {...onIntent(() => SettingsPanel.preload())}
            className={cn(
              FOOT_BUTTON,
              settingsOpen && "bg-sidebar-row-active text-sidebar-foreground",
            )}
          >
            <Settings className="size-4" aria-hidden="true" />
          </button>
        </Tip>
        {!webBuild && <DatabasesButton />}
        <Tip label="Docs at raptr.dev (opens your browser)" side="top">
          <a
            href="https://raptr.dev/docs/"
            target="_blank"
            rel="noreferrer"
            aria-label="Docs"
            className={FOOT_BUTTON}
          >
            <BookOpen className="size-4" aria-hidden="true" />
          </a>
        </Tip>
        {webBuild && (
          // Raptr is AGPL-3.0: the web app links to the code it runs (section 13).
          <Tip label="Source code on GitHub (opens a new tab)" side="top">
            <a
              href={SOURCE_URL}
              target="_blank"
              rel="noreferrer"
              aria-label="Source code"
              className={FOOT_BUTTON}
            >
              <Code className="size-4" aria-hidden="true" />
            </a>
          </Tip>
        )}
        <div className="ml-auto flex min-w-0 items-center gap-2 pl-1">
          <FlavorPill />
          <UpdateControl />
        </div>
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
      rail.removeEventListener("pointercancel", up);
      document.body.style.cursor = "";
      if (last < SIDEBAR_MIN * 0.6) {
        setSidebarWidth(SIDEBAR_MIN);
        toggleSidebar();
      } else setSidebarWidth(last);
    };
    document.body.style.cursor = "col-resize";
    rail.addEventListener("pointermove", move);
    rail.addEventListener("pointerup", up);
    rail.addEventListener("pointercancel", up);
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
  const machine = useMachine();
  const groups = names(useQuery(machine.q.settings()).data?.settings.collapsed_groups);
  const looseKey =
    machine.id === LOCAL ? "raptr.sidebar.loose" : `raptr.sidebar.loose.${machine.id}`;
  const [loose, setLoose] = useState(() => {
    try {
      return localStorage.getItem(looseKey) === "folded";
    } catch {
      return false;
    }
  });
  return {
    groups,
    has: (name: string) => (name === LOOSE ? loose : groups.includes(name)),
    toggle: (name: string) => {
      if (name !== LOOSE) return void toggleGroup(machine, name, !groups.includes(name));
      setLoose(!loose);
      try {
        localStorage.setItem(looseKey, loose ? "open" : "folded");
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
async function toggleGroup(
  { q, queryClient, raptr }: Machine,
  group: string,
  shut: boolean,
): Promise<void> {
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

/** Development and beta builds say so, over the bottom row. */
function FlavorPill() {
  const version = useQuery(q.hello()).data?.version;
  const flavor = import.meta.env.DEV ? "Dev" : version?.includes("-") ? "Beta" : null;
  if (!flavor) return null;
  return (
    <Tip
      side="top"
      label={`${flavor === "Dev" ? "Development" : "Beta"} build: the Develop menu has the Web Inspector`}
    >
      <span className="rounded-sm border border-sidebar-border px-1.5 py-0.5 font-mono text-[0.625rem] leading-none tracking-[0.12em] text-sidebar-muted uppercase">
        <span className="text-brand" aria-hidden="true">
          ●{" "}
        </span>
        {flavor}
      </span>
    </Tip>
  );
}
