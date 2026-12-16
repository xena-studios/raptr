// The first screen: every server at a glance, or, with none yet, the welcome. Its header
// is shaped like a server's (title, a line about it, actions on the right); the totals
// use the console's tiles; the servers are cards in the sidebar's order and groups, each
// with its power button and the sidebar's right-click menu.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { AlertTriangle, FolderInput, Play, Plus, Square, Users } from "lucide-react";
import { Failed } from "@/components/empty";
import { ScreenHeader } from "@/components/page";
import { useAskIfPlaying } from "@/components/power";
import { ServerContextMenu } from "@/components/server-menu";
import { HomeSkeleton } from "@/components/skeleton";
import { StateLabel } from "@/components/state";
import { Tip } from "@/components/tip";
import { buttonVariants } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { canStart, isUp, playerCount } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { thisComputer } from "@/lib/machine-list";
import { serverLine, sidebarOrder } from "@/lib/servers";
import type { ServerSummary } from "@/lib/types";
import { Welcome } from "./welcome";

const failed = (s: ServerSummary) => s.state === "crashed" || s.state === "install_failed";

export function Home() {
  const { q } = useMachine();
  const servers = useQuery(q.servers());
  if (servers.isPending) return <HomeSkeleton />;
  if (servers.isError)
    return (
      <div className="p-8">
        <Failed error={servers.error} retry={() => void servers.refetch()} />
      </div>
    );
  const list = servers.data;
  if (list.length === 0) return <Welcome />;

  const running = list.filter((s) => isUp(s.state));
  const players = running.reduce((n, s) => n + (s.players?.online ?? 0), 0);
  const trouble = list.filter(failed);
  const { loose, groups } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);
  // Servers not in a group first, then each group, labelled as in the sidebar (the ones not
  // in a group only when there are groups to tell them from).
  const sections: [string, ServerSummary[]][] = loose.length
    ? [[groups.length ? "Servers" : "", loose], ...groups]
    : groups;

  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        // The page is this computer's servers; "Servers" labels them below, as in the sidebar.
        title={thisComputer()}
        actions={
          <>
            <Link
              to="/new"
              search={{ mode: "import" }}
              className={buttonVariants({ variant: "outline" })}
            >
              <FolderInput data-icon="inline-start" /> Import
            </Link>
            <Link to="/new" className={buttonVariants()}>
              <Plus data-icon="inline-start" /> New server
            </Link>
          </>
        }
      >
        {list.length} {list.length === 1 ? "server" : "servers"} · {running.length} running
        {players > 0 && ` · ${players} playing`}
      </ScreenHeader>

      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-6xl flex-col gap-8 px-6 pt-6 pb-12 max-md:px-4">
          {trouble.length > 0 && <Attention servers={trouble} />}
          {sections.map(([name, members]) => (
            <section
              key={name || "servers"}
              aria-label={name || "Servers"}
              className="flex flex-col gap-3"
            >
              {name && <h2 className="kicker">{name}</h2>}
              <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                {members.map((s) => (
                  <ServerCard key={s.id} server={s} groups={groupNames} />
                ))}
              </ul>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}

/** What needs a look (a server that crashed or failed to install), at the top: what
 *  happened and the way to it. Nothing at all while everything is fine. */
function Attention({ servers }: { servers: ServerSummary[] }) {
  return (
    <section
      aria-label="Needs a look"
      className="overflow-hidden rounded-md border border-danger/35 bg-danger-wash"
    >
      <ul className="divide-y divide-danger/20">
        {servers.map((s) => (
          <li key={s.id} className="flex flex-wrap items-center gap-x-3 gap-y-2 px-4 py-3">
            <AlertTriangle className="size-4 shrink-0 text-danger" aria-hidden="true" />
            <p className="min-w-0 flex-1 text-sm">
              <span className="font-medium">{s.name}</span>{" "}
              <span className="text-muted-foreground">
                {s.state === "crashed" ? "crashed." : "didn't finish installing."}
              </span>
            </p>
            <Link
              to="/servers/$id/$tab"
              params={{ id: s.id, tab: "console" }}
              className={buttonVariants({ variant: "outline", size: "sm" })}
            >
              See why
            </Link>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A server: its state, name, loader and version, address and players, and a power
 *  button. The whole card opens it; right-click for everything else. */
function ServerCard({ server: s, groups }: { server: ServerSummary; groups: string[] }) {
  const power = usePower(s.id);
  const ask = useAskIfPlaying(s.players?.online);
  const mayPower = usePerm()("power", s.id);
  const startable = canStart(s.state) && mayPower;
  const canStop = s.state === "running" && mayPower;
  return (
    <li>
      <ServerContextMenu server={s} groups={groups}>
        <div
          className={cn(
            "group/card relative flex h-full flex-col gap-4 rounded-md border bg-card p-4 transition-colors duration-150 hover:border-[color-mix(in_oklab,var(--raptr-text-muted)_55%,transparent)]",
            failed(s) && "border-danger/40",
          )}
        >
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <Link
                to="/servers/$id"
                params={{ id: s.id }}
                title={s.name}
                className="line-clamp-2 font-medium [overflow-wrap:anywhere] outline-none after:absolute after:inset-0 after:rounded-lg focus-visible:after:ring-2 focus-visible:after:ring-ring"
              >
                {s.name}
              </Link>
              <p className="truncate text-sm text-muted-foreground">{serverLine(s)}</p>
            </div>
            {(startable || canStop) && (
              <Tip label={startable ? "Start" : "Stop"}>
                <button
                  type="button"
                  aria-label={`${startable ? "Start" : "Stop"} ${s.name}`}
                  onClick={async () => {
                    if (startable) power.mutate("start");
                    else if (await ask("stop")) power.mutate("stop");
                  }}
                  disabled={power.isPending}
                  className="relative z-10 grid size-8 shrink-0 place-items-center rounded-sm border text-muted-foreground transition-[color,border-color,scale] duration-150 ease-out hover:border-brand/50 hover:text-foreground active:scale-[0.94] disabled:opacity-50 coarse:size-10"
                >
                  {startable ? <Play className="size-3.5" /> : <Square className="size-3.5" />}
                </button>
              </Tip>
            )}
          </div>
          <div className="mt-auto flex items-center justify-between gap-3">
            <StateLabel state={s.state} />
            <span className="flex items-center gap-3 font-mono text-xs text-muted-foreground tabular-nums">
              {s.players && canStop && (
                <span className="inline-flex items-center gap-1">
                  <Users className="size-3" aria-hidden="true" />
                  {playerCount(s.players)}
                </span>
              )}
              {s.port ? <span>:{s.port}</span> : null}
            </span>
          </div>
        </div>
      </ServerContextMenu>
    </li>
  );
}
