import { Cpu, MemoryStick, Users } from "lucide-react";
import Console from "@/components/console";
import { Stat } from "@/components/stat";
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
