import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle } from "lucide-react";
import { Button } from "@/components/ui/button";
import { q } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

/** A newer build of the server's version is out: update it safely (backed up first,
 *  rolled back if it doesn't run). */
export function UpdateBanner({ server }: { server: ServerDetails }) {
  const settled = server.state === "running" || server.state === "stopped";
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
  const next = check.data?.new_build;
  if (!next || server.busy) return null;
  return (
    <div className="flex shrink-0 items-center gap-3 border-b bg-sunken/60 px-6 py-1.5 text-sm">
      <ArrowUpCircle className="size-4 shrink-0 text-brand" aria-hidden="true" />
      <span className="min-w-0 flex-1 truncate text-muted-foreground">
        <span className="text-foreground">New build out:</span>{" "}
        <span className="font-mono text-xs text-foreground">{next}</span>
        {check.data?.build && <> (runs {check.data.build})</>}. It backs up first and rolls back if
        it doesn't start.
      </span>
      <Button
        size="sm"
        variant="outline"
        onClick={() => update.mutate()}
        disabled={update.isPending}
      >
        Update
      </Button>
    </div>
  );
}
