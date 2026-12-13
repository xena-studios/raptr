// The first screen: every server at a glance, or, with none yet, the welcome. Its header
// is shaped like a server's (title, a line about it, actions on the right); the totals
// use the console's tiles; the servers are cards in the sidebar's order and groups, each
// with its power button and the sidebar's right-click menu.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { AlertTriangle, FolderInput, Play, Plus, Server, Square, Users } from "lucide-react";
import { Failed, Loading } from "@/components/empty";
import { ScreenHeader, Section } from "@/components/page";
import { useAskIfPlaying } from "@/components/power";
import { ServerContextMenu } from "@/components/server-menu";
import { Stat } from "@/components/stat";
import { StateLabel } from "@/components/state";
import { Tip } from "@/components/tip";
import { buttonVariants } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { canStart, isUp, playerCount } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { serverLine, sidebarOrder } from "@/lib/servers";
import type { ServerSummary } from "@/lib/types";
import { Welcome } from "./welcome";

const failed = (s: ServerSummary) => s.state === "crashed" || s.state === "install_failed";

export function Home() {
  const { q } = useMachine();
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

  const running = list.filter((s) => isUp(s.state));
  const players = running.reduce((n, s) => n + (s.players?.online ?? 0), 0);
  const trouble = list.filter(failed);
  const { loose, groups } = sidebarOrder(list);
  const groupNames = groups.map(([g]) => g);
  // Servers not in a group first (titled only when there are groups too), then each group.
  const sections: [string, ServerSummary[]][] = loose.length
    ? [[groups.length ? "Other servers" : "", loose], ...groups]
    : groups;

  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title="Servers"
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
        {list.length} on this computer · {running.length} running
        {players > 0 && ` · ${players} playing`}
      </ScreenHeader>

      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-6xl flex-col gap-8 px-6 pt-6 pb-12">
          <div className="grid grid-cols-3 gap-3">
            <Stat icon={Server} label="Running" value={`${running.length} / ${list.length}`} />
            <Stat icon={Users} label="Playing" value={String(players)} />
            <Stat
              icon={AlertTriangle}
              label="Need attention"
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
  const ask = useAskIfPlaying(s.players?.online);
  const mayPower = usePerm()("power", s.id);
  const startable = canStart(s.state) && mayPower;
  const canStop = s.state === "running" && mayPower;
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
                  className="relative z-10 grid size-8 shrink-0 place-items-center rounded-md border text-muted-foreground transition-colors hover:border-brand/50 hover:text-foreground disabled:opacity-50"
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
