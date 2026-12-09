// The first screen: every server at a glance, or, with none yet, the welcome. Its header
// is shaped like a server's (title, a line about it, actions on the right); the totals
// use the console's tiles; the servers are cards in the sidebar's order and groups, each
// with its power button and the sidebar's right-click menu.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { AlertTriangle, FolderInput, Play, Plus, Server, Square, Users } from "lucide-react";
import { Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { ServerContextMenu } from "@/components/server-menu";
import { serverLine, sidebarOrder } from "@/components/sidebar";
import { Stat } from "@/components/stat";
import { StateLabel } from "@/components/state";
import { Tip } from "@/components/tip";
import { buttonVariants } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { cn } from "@/lib/cn";
import { q } from "@/lib/queries";
import { inDesktop } from "@/lib/raptr";
import type { ServerSummary } from "@/lib/types";
import { Welcome } from "./welcome";

const failed = (s: ServerSummary) => s.state === "crashed" || s.state === "install_failed";

export function Home() {
  const servers = useQuery(q.servers());
  if (servers.isPending)
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (servers.isError)
    return (
      <div className="p-8">
        <Failed error={servers.error} retry={() => void servers.refetch()} />
      </div>
    );
  const list = servers.data;
  if (list.length === 0) return <Welcome />;

  const running = list.filter((s) => s.state === "running");
  const players = running.reduce((n, s) => n + (s.players?.online ?? 0), 0);
  const trouble = list.filter(failed);
  const { loose, groups } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);
  // Ungrouped servers first (titled only when there are groups too), then each group.
  const sections: [string, ServerSummary[]][] = loose.length
    ? [[groups.length ? "Not in a group" : "", loose], ...groups]
    : groups;

  return (
    <div className="flex h-full flex-col">
      <header
        data-tauri-drag-region="deep"
        className={cn("shrink-0 border-b px-6 pb-4", inDesktop ? "pt-3" : "pt-5")}
      >
        <div className="title-row flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0">
            <h1 className="text-xl font-semibold tracking-tight">Servers</h1>
            <p className="mt-0.5 text-sm text-muted-foreground">
              {list.length} on this computer · {running.length} running
              {players > 0 && ` · ${players} playing`}
            </p>
          </div>
          <div className="flex items-center gap-1.5">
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
          </div>
        </div>
      </header>

      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-6xl flex-col gap-8 px-6 pt-6 pb-12">
          <div className="grid grid-cols-3 gap-3">
            <Stat icon={Server} label="Running" value={`${running.length} / ${list.length}`} />
            <Stat icon={Users} label="Playing" value={String(players)} />
            <Stat
              icon={AlertTriangle}
              label="Need a look"
              value={String(trouble.length)}
              hint={trouble.map((s) => s.name).join(", ") || undefined}
            />
          </div>

          {sections.map(([name, members]) => (
            <Section key={name || "servers"} title={name || undefined}>
              <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                {members.map((s) => (
                  <ServerCard key={s.id} server={s} groups={groupNames} />
                ))}
              </ul>
            </Section>
          ))}
        </div>
      </div>
    </div>
  );
}

/** A server: its state, name, loader and version, address and players, and a power
 *  button. The whole card opens it; right-click for everything else. */
function ServerCard({ server: s, groups }: { server: ServerSummary; groups: string[] }) {
  const power = usePower(s.id);
  const canStart = s.state === "stopped" || failed(s);
  const canStop = s.state === "running";
  return (
    <li>
      <ServerContextMenu server={s} groups={groups}>
        <div
          className={cn(
            "group/card relative flex h-full flex-col gap-4 rounded-lg border bg-card p-4 transition-colors hover:border-brand/50",
            failed(s) && "border-danger/40",
          )}
        >
          <div className="flex items-start justify-between gap-3">
            <div className="min-w-0">
              <Link
                to="/servers/$id"
                params={{ id: s.id }}
                className="block truncate font-medium outline-none after:absolute after:inset-0 after:rounded-lg focus-visible:after:ring-2 focus-visible:after:ring-ring"
              >
                {s.name}
              </Link>
              <p className="truncate text-sm text-muted-foreground">{serverLine(s)}</p>
            </div>
            {(canStart || canStop) && (
              <Tip label={canStart ? "Start" : "Stop"}>
                <button
                  type="button"
                  aria-label={`${canStart ? "Start" : "Stop"} ${s.name}`}
                  onClick={() => power.mutate(canStart ? "start" : "stop")}
                  disabled={power.isPending}
                  className="relative z-10 grid size-8 shrink-0 place-items-center rounded-md border text-muted-foreground transition-colors hover:border-brand/50 hover:text-foreground disabled:opacity-50"
                >
                  {canStart ? <Play className="size-3.5" /> : <Square className="size-3.5" />}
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
                  {s.players.online}/{s.players.max}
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
