// Restoring a backup: the server's files, and the linked databases in it (each ticked to
// start with, unless another server uses it too; ones that couldn't be dumped into it, or
// that aren't linked to this server any more, aren't offered).
import type { BackupsListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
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
import { dayLabel, timeOf } from "@/lib/backups";
import { dateTime } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Backup = BackupsListResult[number];

export function RestoreDialog({
  server,
  backup,
  onClose,
}: {
  server: ServerDetails;
  backup: Backup | null;
  onClose: () => void;
}) {
  const { raptr, q, refreshServer } = useMachine();
  const all = useQuery(q.databases());
  const now = (id: string) => all.data?.find((d) => d.id === id);
  // Still this server's: the backup's copy can't go into a database it no longer uses.
  const linkedHere = (id: string) => now(id)?.links.some((l) => l.server === server.id) ?? false;
  /** The other servers using it, by name. */
  const sharedWith = (id: string) =>
    (now(id)?.links ?? []).filter((l) => l.server !== server.id).map((l) => l.server_name);
  const listed = (backup?.databases ?? []).filter((d) => !d.skipped);
  const held = listed.filter((d) => linkedHere(d.id));
  const unlinked = all.isSuccess ? listed.filter((d) => !linkedHere(d.id)) : [];
  const skipped = (backup?.databases ?? []).filter((d) => d.skipped);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const ready = all.isSuccess;
  // biome-ignore lint/correctness/useExhaustiveDependencies: set once per backup, when the databases are known
  useEffect(() => {
    if (backup && ready)
      setChosen(
        new Set(
          (backup.databases ?? [])
            .filter((d) => !d.skipped && linkedHere(d.id) && sharedWith(d.id).length === 0)
            .map((d) => d.id),
        ),
      );
  }, [backup, ready]);
  const restore = useAction({
    run: (v: { name: string; databases: string[] | null }) =>
      raptr.call("backup_restore", {
        id: server.id,
        name: v.name,
        databases: v.databases,
        confirm: true,
      }),
    done: (r) => {
      const n = r.databases?.length ?? 0;
      return n === 0 ? "Restored" : `Restored, with ${n === 1 ? "its database" : `${n} databases`}`;
    },
    failed: "Couldn't restore it",
    refresh: [["databases"]],
    onDone: () => refreshServer(server.id),
  });
  const local = backup?.locations.includes("local") ?? true;
  const when = backup
    ? backup.legacy
      ? dateTime(backup.created)
      : `${dayLabel(backup.created)} ${timeOf(backup.created)}`
    : "";

  return (
    <Dialog open={backup !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Restore this backup?</DialogTitle>
          <DialogDescription>
            {server.name}'s files are replaced with the backup from {when}. The current files are
            backed up first so you can undo.
            {local ? "" : " It's downloaded from the destination first."}
          </DialogDescription>
        </DialogHeader>
        {held.length > 0 && (
          <fieldset className="flex flex-col gap-2 rounded-lg border bg-card p-3">
            <legend className="sr-only">Databases to restore too</legend>
            <p className="text-xs text-muted-foreground">
              Also put back as they were (their host is backed up first):
            </p>
            {held.map((d) => (
              <CheckRow
                key={d.id}
                checked={chosen.has(d.id)}
                onChange={(on) =>
                  setChosen((s) => {
                    const n = new Set(s);
                    if (on) n.add(d.id);
                    else n.delete(d.id);
                    return n;
                  })
                }
              >
                <span className="font-mono">{d.name}</span>
                {sharedWith(d.id).length > 0 && (
                  <span className="block text-xs text-pretty text-muted-foreground">
                    Shared with {sharedWith(d.id).join(", ")}: it goes back for them too.
                  </span>
                )}
              </CheckRow>
            ))}
          </fieldset>
        )}
        {unlinked.map((d) => (
          <p key={d.id} className="text-xs text-pretty text-muted-foreground">
            <span className="font-mono">{d.name}</span> isn't linked to {server.name} any more. It
            stays as it is.
          </p>
        ))}
        {skipped.map((d) => (
          <p key={d.id} className="text-xs text-pretty text-muted-foreground">
            <span className="font-mono">{d.name}</span> isn't in this backup: {d.skipped}. It stays
            as it is.
          </p>
        ))}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={restore.isPending}
            onClick={() => {
              if (!backup) return;
              restore.mutate({
                name: backup.name,
                databases: held.length ? held.map((d) => d.id).filter((x) => chosen.has(x)) : null,
              });
              onClose();
            }}
          >
            Restore
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
