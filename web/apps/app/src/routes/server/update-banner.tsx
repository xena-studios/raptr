import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle } from "lucide-react";
import { useState } from "react";
import { useAskIfPlaying } from "@/components/power";
import { Button } from "@/components/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { useMayGuarded, useNativeLocked, usePerm } from "@/lib/caller";
import { useMachine } from "@/lib/machine";
import { serverLine } from "@/lib/servers";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

/**
 * A newer build of the server's version is out: update it safely (backed up first, rolled
 * back if it doesn't run). It sits with the header's actions, where it takes no height:
 * the check answers a moment after the page opens, and a banner arriving then would push
 * the whole tab down under the pointer. Its button opens what the update does, and the
 * update itself; that asks first when people are playing.
 */
export function ServerUpdate({ server }: { server: ServerDetails }) {
  const { raptr, q } = useMachine();
  const mayGuarded = useMayGuarded();
  const [open, setOpen] = useState(false);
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
  const build = /^\d+$/.test(next) ? `build ${next}` : next;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button variant="outline" className="text-brand hover:text-brand">
            <ArrowUpCircle data-icon="inline-start" />
            <span className="max-sm:sr-only">Update ready</span>
          </Button>
        }
      />
      <PopoverContent align="end" className="w-80 gap-3 p-4">
        <div className="flex flex-col gap-1">
          <p className="text-sm font-medium text-pretty">
            An update for {serverLine(server)} is ready.
          </p>
          <p className="text-sm text-pretty text-muted-foreground">
            {check.data?.steam
              ? "Raptr backs up its saves first, and puts them back if it won't start."
              : "Raptr backs it up first and undoes it if the server won't start."}
          </p>
          <p className="mono-label mt-1">{build}</p>
        </div>
        <Button
          className="self-start"
          onClick={async () => {
            setOpen(false);
            if (await ask("update")) update.mutate();
          }}
          disabled={update.isPending}
        >
          Update now
        </Button>
      </PopoverContent>
    </Popover>
  );
}
