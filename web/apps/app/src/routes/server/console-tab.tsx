import { Cpu, MemoryStick, Users } from "lucide-react";
import Console from "@/components/console";
import { Sparkline } from "@/components/sparkline";
import { megabytes } from "@/lib/format";
import { useStats } from "@/lib/live";
import type { ServerDetails } from "@/lib/types";
import { isMinecraft } from "./tabs";

export default function ConsoleTab({ server }: { server: ServerDetails }) {
  const up = server.state === "running" || server.state === "starting";
  return (
    <div className="flex h-full flex-col gap-4 p-6">
      <Stats server={server} />
      <Console id={server.id} canSend={up} className="min-h-80 flex-1" />
    </div>
  );
}

function Stats({ server }: { server: ServerDetails }) {
  const samples = useStats(server.id);
  const running = server.state === "running";
  const hasPlayers = server.players != null || isMinecraft(server);
  return (
    <div className={`grid shrink-0 gap-3 ${hasPlayers ? "grid-cols-3" : "grid-cols-2"}`}>
      <Stat
        icon={Cpu}
        label="CPU"
        value={running && server.cpu_percent != null ? `${Math.round(server.cpu_percent)}%` : "—"}
        line={samples.map((s) => s.cpu)}
      />
      <Stat
        icon={MemoryStick}
        label="Memory"
        value={running && server.memory_mb != null ? megabytes(server.memory_mb) : "—"}
        line={samples.map((s) => s.memory)}
      />
      {hasPlayers && (
        <Stat
          icon={Users}
          label="Players"
          value={
            running && server.players ? `${server.players.online} / ${server.players.max}` : "—"
          }
          hint={running ? server.players?.names?.join(", ") : undefined}
        />
      )}
    </div>
  );
}

function Stat({
  icon: Icon,
  label,
  value,
  line,
  hint,
}: {
  icon: typeof Cpu;
  label: string;
  value: string;
  line?: (number | null)[];
  hint?: string;
}) {
  return (
    <div className="relative overflow-hidden rounded-lg border bg-card px-4 py-3" title={hint}>
      <p className="flex items-center gap-1.5 font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
        <Icon className="size-3" aria-hidden="true" /> {label}
      </p>
      <p className="mt-1 text-lg font-semibold tabular-nums">{value}</p>
      {line && line.length > 1 && (
        <Sparkline values={line} className="absolute right-0 bottom-0 h-10 w-1/2 text-brand/70" />
      )}
    </div>
  );
}
