// The console tab: the console itself, and beside it (when there's room) CPU and memory
// with their recent history and who's playing. Without the room, the figures ride in the
// console's toolbar instead.
import { Link } from "@tanstack/react-router";
import { ArrowRight, Cpu, MemoryStick, Users } from "lucide-react";
import Console from "@/components/console";
import { Stat } from "@/components/stat";
import { megabytes } from "@/lib/format";
import { useStats } from "@/lib/live";
import type { ServerDetails } from "@/lib/types";
import { isMinecraft } from "./tabs";

export default function ConsoleTab({ server }: { server: ServerDetails }) {
  const samples = useStats(server.id);
  const running = server.state === "running";
  const latest = samples.at(-1);
  const cpu = running && latest?.cpu != null ? `${Math.round(latest.cpu)}%` : "—";
  const memory = running && latest?.memory != null ? megabytes(latest.memory) : "—";
  const hasPlayers = server.players != null || isMinecraft(server);
  const players =
    running && server.players ? `${server.players.online}/${server.players.max}` : "—";

  return (
    <div className="@container flex h-full gap-4 p-4">
      <Console
        id={server.id}
        canSend={running || server.state === "starting"}
        live={running}
        offline={server.state === "stopped" || server.state === "crashed"}
        idle={
          server.state === "stopped"
            ? `${server.name} is stopped. Start it to see what it's doing here.`
            : undefined
        }
        noCommands={
          server.takes_commands
            ? undefined
            : `${server.recipe_name ?? "This game"} takes no console commands. Change it under Settings.`
        }
        className="min-w-0 flex-1"
        toolbar={
          running && (
            <span className="flex min-w-0 items-center gap-3 truncate font-mono text-[0.7rem] text-terminal-dim tabular-nums @4xl:hidden">
              <span>CPU {cpu}</span>
              <span>MEM {memory}</span>
              {hasPlayers && <span>{players} players</span>}
            </span>
          )
        }
      />
      <aside className="hidden w-60 shrink-0 flex-col gap-3 @4xl:flex">
        <Stat icon={Cpu} label="CPU" value={cpu} line={samples.map((s) => s.cpu)} />
        <Stat
          icon={MemoryStick}
          label="Memory"
          value={memory}
          line={samples.map((s) => s.memory)}
        />
        {hasPlayers && <Players server={server} />}
      </aside>
    </div>
  );
}

/** Who's on, from what the server shares. */
function Players({ server }: { server: ServerDetails }) {
  const running = server.state === "running";
  const names = running ? (server.players?.names ?? []) : [];
  return (
    <div className="flex min-h-0 flex-1 flex-col rounded-lg border bg-card">
      <div className="flex items-center justify-between px-4 pt-3 pb-2">
        <p className="flex items-center gap-1.5 font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
          <Users className="size-3" aria-hidden="true" /> Players
        </p>
        {running && server.players && (
          <span className="font-mono text-xs text-muted-foreground tabular-nums">
            {server.players.online}/{server.players.max}
          </span>
        )}
      </div>
      <ul className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {names.map((name) => (
          <li key={name} className="flex items-center gap-2.5 rounded-md px-2 py-1.5 text-sm">
            <span
              aria-hidden="true"
              className="grid size-6 shrink-0 place-items-center rounded-md bg-brand-wash font-mono text-[0.65rem] font-semibold text-brand uppercase"
            >
              {name.slice(0, 1)}
            </span>
            <span className="truncate">{name}</span>
          </li>
        ))}
        {names.length === 0 && (
          <li className="px-2 py-4 text-center text-xs text-muted-foreground">
            {running ? "Nobody's on right now." : "Start the server to see who's on."}
          </li>
        )}
      </ul>
      {isMinecraft(server) && (
        <Link
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: "players" }}
          className="flex items-center justify-between border-t px-4 py-2.5 text-xs text-muted-foreground transition-colors hover:text-foreground"
        >
          Whitelist, ops and bans <ArrowRight className="size-3.5" />
        </Link>
      )}
    </div>
  );
}
