// Inside a backup: its folders and files, which ones the server has changed since, and
// putting chosen ones back (what's there now goes to the server's trash, so it can be
// undone).
import type { BackupsListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, CloudDownload, File, Folder, RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { dayLabel, timeOf } from "@/lib/backups";
import { cn } from "@/lib/cn";
import { bytes, canStart } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Backup = BackupsListResult[number];

export function BrowseDialog({
  server,
  backup,
  onClose,
}: {
  server: ServerDetails;
  backup: Backup | null;
  onClose: () => void;
}) {
  const { raptr, q, refreshServer } = useMachine();
  const id = server.id;
  const [dir, setDir] = useState("");
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const { confirm } = useConfirm();
  useEffect(() => {
    if (!backup) return;
    setDir("");
    setChosen(new Set());
  }, [backup]);

  const files = useQuery({
    ...q.backupFiles(id, backup?.name ?? "", dir),
    enabled: backup !== null,
  });
  const stopped = canStart(server.state);
  const remoteOnly = backup ? !backup.locations.includes("local") : false;
  const restore = useAction({
    run: (paths: string[]) =>
      raptr.call("backup_restore_files", { id, name: backup?.name ?? "", paths, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't restore them",
    onDone: () => {
      refreshServer(id);
      setChosen(new Set());
    },
  });

  const parts = dir ? dir.split("/") : [];
  const toggle = (path: string, on: boolean) =>
    setChosen((s) => {
      const n = new Set(s);
      if (on) n.add(path);
      else n.delete(path);
      return n;
    });
  const list = files.data ?? [];
  const allHere = list.length > 0 && list.every((f) => chosen.has(f.path));

  return (
    <Dialog open={backup !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex h-[min(44rem,88vh)] flex-col gap-0 p-0 sm:max-w-3xl">
        <div className="flex flex-col gap-3 border-b px-6 pt-6 pb-4">
          <DialogHeader>
            <DialogTitle>
              {backup ? `${dayLabel(backup.created)}, ${timeOf(backup.created)}` : "Backup"}
              {backup?.label && <span className="text-muted-foreground"> · {backup.label}</span>}
            </DialogTitle>
            <DialogDescription>
              Pick files or folders to put back. Whatever is at those places now goes to the
              server's trash first.
              {remoteOnly && " This backup is only at a destination, so it's downloaded first."}
            </DialogDescription>
          </DialogHeader>
          <nav
            aria-label="Folder"
            className="flex flex-wrap items-center gap-0.5 font-mono text-xs"
          >
            <button
              type="button"
              className="rounded px-1.5 py-1 hover:bg-muted"
              onClick={() => setDir("")}
            >
              {server.name}
            </button>
            {parts.map((part, i) => {
              const to = parts.slice(0, i + 1).join("/");
              return (
                <span key={to} className="flex items-center gap-0.5">
                  <ChevronRight className="size-3 text-muted-foreground" />
                  <button
                    type="button"
                    className="rounded px-1.5 py-1 hover:bg-muted"
                    onClick={() => setDir(to)}
                  >
                    {part}
                  </button>
                </span>
              );
            })}
          </nav>
        </div>

        <div className="min-h-0 flex-1 overflow-y-auto">
          {files.isPending && (
            <div className="p-6">
              <Loading label={remoteOnly ? "Fetching the backup's list of files" : "Loading"} />
            </div>
          )}
          {files.isError && (
            <div className="p-6">
              <Failed error={files.error} retry={() => void files.refetch()} />
            </div>
          )}
          {files.isSuccess && list.length === 0 && (
            <p className="p-10 text-center text-sm text-muted-foreground">This folder is empty.</p>
          )}
          {list.length > 0 && (
            <table className="w-full text-sm">
              <thead className="sticky top-0 bg-background/95 text-left text-xs text-muted-foreground backdrop-blur">
                <tr className="border-b">
                  <th className="w-10 py-2 pl-6">
                    <Checkbox
                      checked={allHere}
                      onCheckedChange={(v) =>
                        setChosen((s) => {
                          const n = new Set(s);
                          for (const f of list) {
                            if (v) n.add(f.path);
                            else n.delete(f.path);
                          }
                          return n;
                        })
                      }
                      aria-label="Choose everything here"
                    />
                  </th>
                  <th className="py-2 font-normal">Name</th>
                  <th className="py-2 font-normal" />
                  <th className="py-2 pr-6 text-right font-normal">Size</th>
                </tr>
              </thead>
              <tbody>
                {list.map((f) => (
                  <tr
                    key={f.path}
                    className={cn(
                      "border-b border-border/60 hover:bg-muted/40",
                      chosen.has(f.path) && "bg-brand-wash/50",
                    )}
                  >
                    <td className="py-1.5 pl-6">
                      <Checkbox
                        checked={chosen.has(f.path)}
                        onCheckedChange={(v) => toggle(f.path, Boolean(v))}
                        aria-label={`Choose ${f.name}`}
                      />
                    </td>
                    <td className="max-w-0 py-1.5">
                      {f.is_dir ? (
                        <button
                          type="button"
                          className="flex w-full items-center gap-2 truncate text-left hover:underline"
                          onClick={() => setDir(f.path)}
                        >
                          <Folder className="size-4 shrink-0 text-brand" />
                          <span className="truncate">{f.name}</span>
                        </button>
                      ) : (
                        <span className="flex items-center gap-2 truncate">
                          <File className="size-4 shrink-0 text-muted-foreground" />
                          <span className="truncate">{f.name}</span>
                        </span>
                      )}
                    </td>
                    <td className="py-1.5 pr-3 text-right">
                      {f.changed && (
                        <Badge variant="outline" title="The server's copy is different now">
                          changed since
                        </Badge>
                      )}
                    </td>
                    <td className="py-1.5 pr-6 text-right font-mono text-xs text-muted-foreground tabular-nums">
                      {bytes(f.size)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>

        <DialogFooter className="m-0 items-center px-6 py-3">
          <span className="mr-auto text-xs text-muted-foreground">
            {chosen.size
              ? `${chosen.size} chosen`
              : stopped
                ? "Nothing chosen yet."
                : "Stop the server to put files back."}
          </span>
          <Button variant="outline" onClick={onClose}>
            Close
          </Button>
          <Button
            disabled={!chosen.size || !stopped || restore.isPending}
            title={stopped ? undefined : "Stop the server first"}
            onClick={async () => {
              const paths = [...chosen];
              const ok = await confirm({
                title: `Put back ${paths.length === 1 ? paths[0] : `${paths.length} items`}?`,
                description:
                  "They're restored from this backup. What's at those places now goes to the server's trash, where you can get it back for 7 days.",
                confirm: "Put back",
              });
              if (ok) restore.mutate(paths);
            }}
          >
            {remoteOnly ? (
              <CloudDownload data-icon="inline-start" />
            ) : (
              <RotateCcw data-icon="inline-start" />
            )}
            {restore.isPending ? "Putting back…" : "Put back"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
