// One database's own tools, on its host's page and a server's Databases tab: browse it
// (its own page), put it back
// from any backup that holds it, run a .sql file into it (Valkey: load a .rdb; MongoDB: a
// mongodump archive or a collection's JSON), save it to one, and follow the imports and
// exports under way (with a way to stop them).
import type { DatabaseJobsResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  CheckCircle2,
  Download,
  FolderOpen,
  RotateCcw,
  TableProperties,
  Upload,
  X,
  XCircle,
} from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { ago, bytes, dateTime } from "@/lib/format";
import { Link } from "@/lib/link";
import { type Machine, useCan, useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";
import { useAction } from "@/lib/use-action";
import type { Database } from "./shared";

type Job = DatabaseJobsResult[number];

const refreshJobs = (machine: Machine, id: string) =>
  void machine.queryClient.invalidateQueries({ queryKey: machine.q.databaseJobs(id).queryKey });

/** "Survival SMP and Lobby", for the servers using a database. */
function usedBy(db: Database): string | null {
  const names = db.links.map((l) => l.server_name);
  if (!names.length) return null;
  return names.length === 1
    ? (names[0] ?? null)
    : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
}

export function DatabaseTools({ db }: { db: Database }) {
  const can = useCan();
  const [open, setOpen] = useState<"restore" | "import" | "export" | null>(null);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap gap-1.5">
        <Button
          nativeButton={false}
          variant="outline"
          size="sm"
          aria-label={`Browse ${db.name}`}
          render={
            <Link to="/databases/$host/$database" params={{ host: db.host, database: db.name }} />
          }
        >
          <TableProperties data-icon="inline-start" /> Browse
        </Button>
        <Button
          variant="outline"
          size="sm"
          aria-label={`Restore ${db.name}`}
          onClick={() => setOpen("restore")}
        >
          <RotateCcw data-icon="inline-start" /> Restore…
        </Button>
        {can("database_import") && (
          <Button
            variant="outline"
            size="sm"
            aria-label={`Import into ${db.name}`}
            onClick={() => setOpen("import")}
          >
            <Upload data-icon="inline-start" /> Import…
          </Button>
        )}
        {can("database_export") && (
          <Button
            variant="outline"
            size="sm"
            aria-label={`Export ${db.name}`}
            onClick={() => setOpen("export")}
          >
            <Download data-icon="inline-start" /> Export…
          </Button>
        )}
      </div>
      <Jobs db={db} />
      <RestoreDialog db={db} open={open === "restore"} onClose={() => setOpen(null)} />
      <PathDialog db={db} kind="import" open={open === "import"} onClose={() => setOpen(null)} />
      <PathDialog db={db} kind="export" open={open === "export"} onClose={() => setOpen(null)} />
    </div>
  );
}

function RestoreDialog({
  db,
  open,
  onClose,
}: {
  db: Database;
  open: boolean;
  onClose: () => void;
}) {
  const { raptr, q } = useMachine();
  const list = useQuery({ ...q.databaseBackups(db.id), enabled: open });
  const [picked, setPicked] = useState<string | null>(null);
  useEffect(() => {
    if (open) setPicked(null);
  }, [open]);
  const backups = list.data ?? [];
  const key = (b: (typeof backups)[number]) => `${b.server ?? ""}:${b.name}`;
  const chosen = backups.find((b) => key(b) === picked) ?? backups[0];
  const restore = useAction({
    run: () =>
      raptr.call("database_restore", {
        id: db.id,
        backup: chosen?.name ?? "",
        server: chosen?.server ?? null,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: `Couldn't restore ${db.name}`,
    refresh: [["databases"], ["db-hosts"]],
    onDone: onClose,
  });
  const servers = usedBy(db);
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-lg">
        <div className="flex min-h-0 flex-col gap-4 overflow-y-auto p-6">
          <DialogHeader>
            <DialogTitle>Restore {db.name}</DialogTitle>
            <DialogDescription>
              It goes back to how it was in the backup you pick; nothing else changes. Its host is
              backed up first.
              {servers && ` ${servers} must be stopped.`}
            </DialogDescription>
          </DialogHeader>
          {list.isPending ? (
            <Loading />
          ) : list.isError ? (
            <Failed error={list.error} retry={() => void list.refetch()} />
          ) : backups.length === 0 ? (
            <p className="text-sm text-muted-foreground">No backup holds it yet.</p>
          ) : (
            <ul className="flex flex-col gap-1.5" aria-label="Backups that hold it">
              {backups.map((b) => (
                <li key={key(b)}>
                  <button
                    type="button"
                    aria-pressed={chosen && key(chosen) === key(b)}
                    onClick={() => setPicked(key(b))}
                    className={cn(
                      "flex w-full items-center gap-3 rounded-lg border bg-card px-3 py-2 text-left transition-colors hover:border-brand/50",
                      chosen && key(chosen) === key(b) && "border-brand bg-brand-wash",
                    )}
                  >
                    <span className="min-w-0 flex-1">
                      <span className="flex items-center gap-2 text-sm font-medium">
                        <span title={dateTime(b.created)}>{ago(b.created)}</span>
                        {b.automatic && <Badge variant="secondary">automatic</Badge>}
                      </span>
                      <span className="block truncate text-xs text-muted-foreground">
                        {b.server ? `${b.source_name}'s backup` : `${b.source_name}'s own backup`}
                        {b.label ? ` · ${b.label}` : ""}
                      </span>
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        <DialogFooter className="m-0 px-6 py-3">
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            variant="destructive"
            disabled={!chosen || restore.isPending}
            onClick={() => restore.mutate()}
          >
            Restore
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** What an engine's import and export files are: SQL, Valkey's snapshots, or MongoDB's
 *  mongodump archives (and a collection's JSON in). */
function fileKind(db: Database) {
  if (db.engine === "valkey")
    return {
      ext: ".rdb",
      filter: { name: "Valkey snapshot", extensions: ["rdb"] },
      importHelp: "A .rdb snapshot on this computer, as Valkey and Redis save them.",
      importSays: `It replaces all of ${db.name}'s keys. Valkey checks the file first, its host is backed up first, and if it doesn't load it's put back as it was.`,
      exportSays: "Its keys, saved as a .rdb snapshot. Nothing there is replaced.",
      placeholder: "/path/to/dump.rdb",
    };
  if (db.engine === "mongodb")
    return {
      ext: ".archive.gz",
      filter: { name: "mongodump archive or JSON", extensions: ["archive", "json", "gz"] },
      importHelp:
        "A mongodump archive (.archive or .archive.gz), or a collection's documents as .json or .json.gz (one per line, or an array). JSON goes into a collection named after the file.",
      importSays: `The file's documents go in ${db.name}, as its own user. Its host is backed up first, and if the file fails it's put back as it was.`,
      exportSays:
        "Its collections and documents, saved as a mongodump archive (.archive.gz). Nothing there is replaced.",
      placeholder: "/path/to/dump.archive.gz",
    };
  return {
    ext: ".sql.gz",
    filter: { name: "SQL", extensions: ["sql", "gz"] },
    importHelp: "A .sql or .sql.gz file on this computer.",
    importSays: `The file's SQL runs in ${db.name}, as its own user. Its host is backed up first, and if the file fails it's put back as it was.`,
    exportSays: "Its tables and data, saved as a .sql.gz file. Nothing there is replaced.",
    placeholder: "/path/to/dump.sql.gz",
  };
}

/** Import from a .sql file (Valkey: .rdb; MongoDB: a mongodump archive or JSON), or export
 *  to a folder or a .sql.gz (.rdb, .archive.gz) file: a path, picked on the desktop or
 *  typed in a browser. */
function PathDialog({
  db,
  kind,
  open,
  onClose,
}: {
  db: Database;
  kind: "import" | "export";
  open: boolean;
  onClose: () => void;
}) {
  const machine = useMachine();
  const { raptr } = machine;
  const [path, setPath] = useState("");
  useEffect(() => {
    if (open) setPath("");
  }, [open]);
  const importing = kind === "import";
  const files = fileKind(db);
  const start = useAction({
    run: () =>
      importing
        ? raptr.call("database_import", { id: db.id, file: path.trim(), confirm: true })
        : raptr.call("database_export", { id: db.id, to: path.trim() }),
    failed: importing ? "Couldn't start the import" : "Couldn't start the export",
    onDone: () => {
      refreshJobs(machine, db.id);
      onClose();
    },
  });
  async function browse() {
    const [picked] = await pickPath(
      importing
        ? {
            title: `Pick a file to import into ${db.name}`,
            filters: [files.filter],
          }
        : { folder: true, title: `Pick a folder to save ${db.name} in` },
    );
    if (picked) setPath(picked);
  }
  function submit(e: FormEvent) {
    e.preventDefault();
    if (path.trim()) start.mutate();
  }
  const servers = usedBy(db);
  const inputId = `db-${kind}-path`;
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>{importing ? `Import into ${db.name}` : `Export ${db.name}`}</DialogTitle>
            <DialogDescription>
              {importing
                ? `${files.importSays}${servers ? ` ${servers} must be stopped.` : ""}`
                : files.exportSays}
            </DialogDescription>
          </DialogHeader>
          <Field
            label={importing ? "File" : "Folder or file"}
            htmlFor={inputId}
            help={
              importing
                ? files.importHelp
                : `In a folder it's saved as ${db.name}-<date>${files.ext}; or give a file name ending in ${files.ext}.`
            }
          >
            <div className="flex gap-2">
              <Input
                id={inputId}
                autoFocus={!canPick}
                placeholder={importing ? files.placeholder : "/path/to/folder"}
                value={path}
                onChange={(e) => setPath(e.target.value)}
                className="font-mono text-xs"
              />
              {canPick && (
                <Button type="button" variant="outline" onClick={() => void browse()}>
                  <FolderOpen data-icon="inline-start" /> Choose…
                </Button>
              )}
            </div>
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              variant={importing ? "destructive" : "default"}
              disabled={!path.trim() || start.isPending}
            >
              {importing ? "Import" : "Export"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Imports and exports under way (and just finished), with how far they've got. */
function Jobs({ db }: { db: Database }) {
  const machine = useMachine();
  const { raptr, q, queryClient } = machine;
  // database_job events patch it as they go.
  const jobs = useQuery(q.databaseJobs(db.id));
  const [hidden, setHidden] = useState<Set<number>>(new Set());
  const seen = useRef(new Map<number, Job["state"]>());

  // When one ends: say how, and refresh what an import changed.
  useEffect(() => {
    for (const j of jobs.data ?? []) {
      const before = seen.current.get(j.job);
      seen.current.set(j.job, j.state);
      if (before !== "running" || j.state === "running") continue;
      const what = j.kind === "import" ? "import" : "export";
      if (j.state === "done") {
        toast.success(
          j.kind === "import" ? `Imported into ${db.name}` : `Exported ${db.name}`,
          j.kind === "export" ? j.file : undefined,
        );
        if (j.kind === "import") {
          void queryClient.invalidateQueries({ queryKey: ["databases"] });
          void queryClient.invalidateQueries({ queryKey: ["db-hosts"] });
        }
      } else if (j.state === "failed") toast.error(`The ${what} failed`, j.error ?? undefined);
      else toast.success(`Stopped the ${what}`, j.error ?? undefined);
    }
  }, [jobs.data, db.name, queryClient.invalidateQueries]);

  const shown = (jobs.data ?? []).filter((j) => !hidden.has(j.job));
  if (!shown.length) return null;
  return (
    <ul className="divide-y rounded-lg border bg-sunken/40" aria-label="Imports and exports">
      {shown.map((j) => (
        <JobRow
          key={j.job}
          job={j}
          onCancel={() =>
            void raptr
              .call("database_job_cancel", { job: j.job })
              .then(() => refreshJobs(machine, db.id))
              .catch((e) => toast.error("Couldn't stop it", message(e)))
          }
          onHide={() => setHidden((h) => new Set(h).add(j.job))}
        />
      ))}
    </ul>
  );
}

function JobRow({
  job: j,
  onCancel,
  onHide,
}: {
  job: Job;
  onCancel: () => void;
  onHide: () => void;
}) {
  const running = j.state === "running";
  const pct = j.total ? Math.min(100, Math.round((j.done / j.total) * 100)) : null;
  const Icon = j.kind === "import" ? Upload : Download;
  const detail = running
    ? [j.step, j.total ? `${bytes(j.done)} of ${bytes(j.total)}` : j.done ? bytes(j.done) : null]
        .filter(Boolean)
        .join(" · ")
    : j.state === "done"
      ? "Done"
      : j.state === "cancelled"
        ? `Stopped${j.error ? `. ${j.error}` : ""}`
        : (j.error ?? "Failed");
  return (
    <li className="flex items-center gap-3 px-3 py-2 text-sm">
      {j.state === "done" ? (
        <CheckCircle2 className="size-4 shrink-0 text-ok" aria-hidden="true" />
      ) : j.state === "failed" ? (
        <XCircle className="size-4 shrink-0 text-danger" aria-hidden="true" />
      ) : (
        <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      )}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="shrink-0 text-xs font-medium">
            {j.kind === "import" ? "Import" : "Export"}
          </span>
          <span className="truncate font-mono text-xs text-muted-foreground" title={j.file}>
            {j.file}
          </span>
          {running && pct !== null && (
            <span className="font-mono text-xs text-muted-foreground tabular-nums">{pct}%</span>
          )}
        </div>
        {running && (
          <div
            className="mt-1 h-1 overflow-hidden rounded-full bg-muted"
            role="progressbar"
            aria-label={j.kind === "import" ? "Import progress" : "Export progress"}
            aria-valuenow={pct ?? undefined}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            <div
              className={cn(
                "h-full rounded-full bg-brand",
                pct === null
                  ? "w-1/3 animate-pulse"
                  : "w-full origin-left transition-transform duration-300 ease-out",
              )}
              style={pct !== null ? { transform: `scaleX(${pct / 100})` } : undefined}
            />
          </div>
        )}
        <p
          className={cn(
            "mt-0.5 truncate text-xs text-muted-foreground",
            j.state === "failed" && "text-danger-text",
          )}
          title={detail}
        >
          {detail}
        </p>
      </div>
      {running ? (
        <Button size="xs" variant="outline" onClick={onCancel}>
          Cancel
        </Button>
      ) : (
        <button
          type="button"
          aria-label="Hide"
          onClick={onHide}
          className="grid size-6 place-items-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <X className="size-3.5" />
        </button>
      )}
    </li>
  );
}
