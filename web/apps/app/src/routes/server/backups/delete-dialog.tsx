// Deleting a backup: from everywhere it is, or only from some places (say, this
// computer, to free space while the copy at a destination stays).
import type { BackupsListResult } from "@raptr/protocol";
import { useEffect, useState } from "react";
import type { Destination } from "@/components/destination-dialog";
import { CheckRow } from "@/components/form";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { dateTime } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Backup = BackupsListResult[number];

export function DeleteDialog({
  server,
  backup,
  names,
  onClose,
}: {
  server: ServerDetails;
  backup: Backup | null;
  names: Map<string, Destination>;
  onClose: () => void;
}) {
  const { raptr } = useMachine();
  const [from, setFrom] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (backup) setFrom(new Set(backup.locations));
  }, [backup]);
  const remove = useAction({
    run: (v: { name: string; from: string[] | null }) =>
      raptr.call("backup_delete", { id: server.id, name: v.name, from: v.from, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't delete it",
    refresh: [["backups", server.id]],
  });
  const places = backup?.locations ?? [];
  const everywhere = from.size === places.length;
  const label = (l: string) => (l === "local" ? "This computer" : (names.get(l)?.name ?? l));

  return (
    <Dialog open={backup !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Delete this backup?</DialogTitle>
          <DialogDescription>
            The backup from {backup ? dateTime(backup.created) : ""}
            {backup?.label ? ` (“${backup.label}”)` : ""}.{" "}
            {places.length > 1
              ? "It's in more than one place; choose where to delete it from."
              : "It's deleted for good."}
          </DialogDescription>
        </DialogHeader>
        {places.length > 1 && (
          <div className="flex flex-col gap-2 rounded-lg border bg-card p-3">
            {places.map((l) => (
              <CheckRow
                key={l}
                checked={from.has(l)}
                onChange={(on) =>
                  setFrom((s) => {
                    const n = new Set(s);
                    if (on) n.add(l);
                    else n.delete(l);
                    return n;
                  })
                }
              >
                {label(l)}
              </CheckRow>
            ))}
          </div>
        )}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={from.size === 0 || remove.isPending}
            onClick={() => {
              if (!backup) return;
              remove.mutate({ name: backup.name, from: everywhere ? null : [...from] });
              onClose();
            }}
          >
            {everywhere ? "Delete" : `Delete from ${[...from].map(label).join(" and ")}`}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
