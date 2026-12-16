import { RotateCw } from "lucide-react";
import { useEffect } from "react";
import { Button } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { clearRestart, useRestartNeeded } from "@/lib/restart-note";
import type { ServerDetails } from "@/lib/types";

/** Config changed while the server ran: it uses the changes from its next start. */
export function RestartBanner({ server }: { server: ServerDetails }) {
  const waiting = useRestartNeeded(server.id);
  const power = usePower(server.id);
  const up = server.state === "running" || server.state === "starting";
  // Stopped or restarting: the next start reads the new config.
  useEffect(() => {
    if (!up) clearRestart(server.id);
  }, [up, server.id]);
  if (!waiting || !up) return null;
  return (
    <div className="flex shrink-0 items-center gap-3 border-b bg-brand-wash/60 px-6 py-1.5 text-sm max-md:px-4">
      <RotateCw className="size-4 shrink-0 text-brand" aria-hidden="true" />
      <span className="min-w-0 flex-1 text-pretty sm:truncate">
        Settings changed.{" "}
        <span className="text-muted-foreground">They're used once the server restarts.</span>
      </span>
      <Button size="sm" variant="ghost" onClick={() => clearRestart(server.id)}>
        Later
      </Button>
      <Button
        size="sm"
        onClick={() => {
          clearRestart(server.id);
          power.mutate("restart");
        }}
        disabled={power.isPending || server.state !== "running"}
      >
        Restart now
      </Button>
    </div>
  );
}
