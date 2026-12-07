import { ChevronDown, Play, RotateCw, Square, Zap } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { usePower } from "@/lib/actions";
import type { ServerState } from "@/lib/types";

/** Start, or stop and restart; kill is tucked away for a server that won't stop. */
export function PowerButtons({ id, state }: { id: string; state: ServerState }) {
  const power = usePower(id);
  const pending = power.isPending;
  const off = state === "stopped" || state === "crashed" || state === "install_failed";

  if (state === "installing") {
    return (
      <Button variant="outline" disabled>
        Installing…
      </Button>
    );
  }
  if (off) {
    return (
      <Button onClick={() => power.mutate("start")} disabled={pending}>
        <Play data-icon="inline-start" /> Start
      </Button>
    );
  }
  return (
    <div className="flex items-center gap-1.5">
      <Button
        variant="outline"
        onClick={() => power.mutate("restart")}
        disabled={pending || state !== "running"}
      >
        <RotateCw data-icon="inline-start" /> Restart
      </Button>
      <div className="flex">
        <Button
          variant="destructive"
          className="rounded-r-none"
          onClick={() => power.mutate("stop")}
          disabled={pending || state === "stopping"}
        >
          <Square data-icon="inline-start" /> {state === "stopping" ? "Stopping" : "Stop"}
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger
            render={
              <Button
                variant="destructive"
                size="icon"
                className="rounded-l-none border-l border-l-danger/30"
                aria-label="More ways to stop"
              />
            }
          >
            <ChevronDown />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem variant="destructive" onClick={() => power.mutate("kill")}>
              <Zap /> Kill now (doesn't save)
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </div>
  );
}
