import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle } from "lucide-react";
import { useAskIfPlaying } from "@/components/power";
import { Button } from "@/components/ui/button";
import { useMayGuarded, useNativeLocked, usePerm } from "@/lib/caller";
import { useMachine } from "@/lib/machine";
import { serverLine } from "@/lib/servers";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

/** A newer build of the server's version is out: update it safely (backed up first,
 *  rolled back if it doesn't run). Asks first when people are playing. */
export function UpdateBanner({ server }: { server: ServerDetails }) {
  const { raptr, q } = useMachine();
  const mayGuarded = useMayGuarded();
  const settled = server.state === "running" || server.state === "stopped";
  const ask = useAskIfPlaying(server.state === "running" ? server.players?.online : 0);
  const check = useQuery({
    ...q.updateCheck(server.id),
    enabled: settled && !server.busy,
    retry: false,
  });
  const update = useAction({
    run: () => raptr.call("update_server", { id: server.id }),
    done: (r) => (r.updating ? `Updating to ${r.to}` : (r.message ?? undefined)),
    failed: "Couldn't update it",
    refresh: [["update-check", server.id]],
  });
  const locked = useNativeLocked()(server.id);
  const may = usePerm()("settings", server.id) && mayGuarded(server) && !locked;
  const next = check.data?.new_build;
  if (!next || server.busy || !may) return null;
  return (
    <div className="flex shrink-0 items-center gap-3 border-b bg-sunken/60 px-6 py-1.5 text-sm">
      <ArrowUpCircle className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <span className="min-w-0 flex-1 truncate">
        An update for {serverLine(server)} is ready.{" "}
        {check.data?.steam
          ? "Raptr backs up its saves first, and puts them back if it won't start."
          : "Raptr backs it up first and undoes it if the server won't start."}{" "}
        <span className="text-xs text-muted-foreground">
          {/^\d+$/.test(next) ? `build ${next}` : next}
        </span>
      </span>
      <Button
        size="sm"
        variant="outline"
        onClick={async () => {
          if (await ask("update")) update.mutate();
        }}
        disabled={update.isPending}
      >
        Update
      </Button>
    </div>
  );
}
