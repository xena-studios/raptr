import { ChevronDown, Play, RotateCw, Square, Zap } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { usePower } from "@/lib/actions";
import { useMayGuarded, usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import type { ServerState } from "@/lib/types";

type Guarded = "stop" | "restart" | "update";

/** Asks first when people are playing: stopping, restarting or updating disconnects
 *  them. Resolves true to go ahead (straight away when nobody's on). */
export function useAskIfPlaying(online: number | undefined) {
  const { confirm } = useConfirm();
  return (what: Guarded) => {
    const n = online ?? 0;
    if (n <= 0) return Promise.resolve(true);
    const who = n === 1 ? "1 person is playing." : `${n} people are playing.`;
    return confirm({
      title: `${who} ${what === "stop" ? "Stop anyway?" : what === "restart" ? "Restart anyway?" : "Update now?"}`,
      description:
        what === "update"
          ? "The server restarts to update; they'll be disconnected."
          : "They'll be disconnected. The world is saved first.",
      confirm: what === "stop" ? "Stop" : what === "restart" ? "Restart" : "Update",
    });
  };
}

/** Start, or stop and restart (asking first when people are playing); force stop is
 *  tucked away for a server that won't stop. None of it for someone who may not. */
export function PowerButtons({
  id,
  state,
  online,
  guarded: isProtected = false,
}: {
  id: string;
  state: ServerState;
  online?: number;
  /** The server is protected. */
  guarded?: boolean;
}) {
  const power = usePower(id);
  const can = usePerm();
  const mayGuarded = useMayGuarded()({ protected: isProtected });
  const canKill = can("kill", id) && mayGuarded;
  const ask = useAskIfPlaying(online);
  const pending = power.isPending;
  const off = state === "stopped" || state === "crashed" || state === "install_failed";
  const guarded = async (action: "stop" | "restart") => {
    if (await ask(action)) power.mutate(action);
  };

  if (!can("power", id)) return null;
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
        onClick={() => void guarded("restart")}
        disabled={pending || state !== "running"}
      >
        <RotateCw data-icon="inline-start" /> Restart
      </Button>
      <div className="flex">
        <Button
          variant="destructive"
          className={cn(canKill && "rounded-r-none")}
          onClick={() => void guarded("stop")}
          disabled={pending || state === "stopping"}
        >
          <Square data-icon="inline-start" /> {state === "stopping" ? "Stopping" : "Stop"}
        </Button>
        {canKill && (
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
            <DropdownMenuContent align="end" className="min-w-52">
              <DropdownMenuItem
                variant="destructive"
                className="items-start"
                onClick={() => power.mutate("kill")}
              >
                <Zap className="mt-0.5" />
                <span className="flex flex-col">
                  Force stop
                  <span className="text-xs text-muted-foreground">Doesn't save the world</span>
                </span>
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </div>
    </div>
  );
}
