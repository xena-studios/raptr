// A server linked to a blueprint: what a sync would change (files, plugins, settings,
// databases, secrets still to fill in), the sync itself, and the small note in the server's header
// when there's something new.
import type { BlueprintPreviewResult, BlueprintStatusResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  CircleCheck,
  Database,
  Layers,
  Link2,
  Link2Off,
  type LucideIcon,
  Minus,
  PencilLine,
  Plus,
  Puzzle,
  ShieldAlert,
  SlidersHorizontal,
  Terminal,
} from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import { CheckRow } from "@/components/form";
import { useAskIfPlaying } from "@/components/power";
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
import { cn } from "@/lib/cn";
import { type Machine, useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

export type Preview = BlueprintPreviewResult;
type Change = Preview["changes"][number];
type Secret = Preview["secrets"][number];
type DbChange = Preview["databases"][number];

/** A server's link and, when linked, what a sync would change (fetched at most every
 *  five minutes, since it fetches the repo). A finished sync refreshes the preview. */
export function useBlueprint(id: string) {
  const { q, queryClient } = useMachine();
  const status = useQuery(q.blueprint(id));
  const linked = status.data?.linked ?? false;
  const preview = useQuery(q.blueprintPreview(id, linked));
  // A sync that waited for the next start: the link's last sync moves on, so the
  // preview is out of date.
  const synced = status.data?.synced?.commit;
  const seen = useRef(synced);
  useEffect(() => {
    if (seen.current !== synced && seen.current !== undefined) {
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id, "preview"] });
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id, "releases"] });
    }
    seen.current = synced;
  }, [id, synced, queryClient.invalidateQueries]);
  return { status, linked, preview };
}

/** Whether a sync would change anything. */
export function hasChanges(p: Preview | undefined): boolean {
  return (
    !!p &&
    (p.changes.length > 0 ||
      p.settings.length > 0 ||
      p.once.length > 0 ||
      p.databases.some((d) => d.kind !== "keep"))
  );
}

/** Secrets the blueprint needs that nobody has filled in yet. */
export function missingSecrets(p: Preview | undefined): Secret[] {
  return p?.secrets.filter((s) => !s.set && !s.optional && !s.generate) ?? [];
}

/** "a1b2c3d" for a commit; other words ("folder") as they are. */
export function shortCommit(commit: string): string {
  return commit.replace(/^([0-9a-f]{7})[0-9a-f]+/i, "$1");
}

export function isStopped(server: ServerDetails): boolean {
  return (
    server.state === "stopped" || server.state === "crashed" || server.state === "install_failed"
  );
}

/** Its branch has news the engine noticed by itself (it looks every 10 minutes), and
 *  the server follows the branch and wants to hear about it. */
export function hasNews(b: BlueprintStatusResult | undefined): boolean {
  return !!b?.linked && b.behind && !b.pinned && b.auto !== "off";
}

/** Opens the sync preview fresh: the blueprint is looked at again. */
export function lookAgain(machine: Machine, id: string) {
  void machine.queryClient.invalidateQueries({ queryKey: ["blueprint", id, "preview"] });
}

/** In the server's header: a quiet button when the blueprint has changes to sync. */
export function BlueprintChanges({ server }: { server: ServerDetails }) {
  const machine = useMachine();
  const { status, linked, preview } = useBlueprint(server.id);
  const [open, setOpen] = useState(false);
  const news = hasNews(status.data);
  if (!linked || !(news || hasChanges(preview.data))) return null;
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        onClick={() => {
          // The preview may be older than the news.
          if (news && !hasChanges(preview.data)) lookAgain(machine, server.id);
          setOpen(true);
        }}
        title="The blueprint has changes this server doesn't have yet"
        className="text-muted-foreground hover:text-foreground"
      >
        <Layers data-icon="inline-start" />
        Blueprint changes
      </Button>
      <SyncDialog server={server} open={open} onClose={() => setOpen(false)} />
    </>
  );
}

/** In the server's header: a small "Dev" badge while dev mode is on. */
export function BlueprintDev({ id }: { id: string }) {
  const { status } = useBlueprint(id);
  if (!status.data?.linked || !status.data.dev) return null;
  return (
    <Badge
      variant="secondary"
      title="Dev mode: it uses your own plugin builds and syncs when they change"
    >
      Dev
    </Badge>
  );
}

const UPDATED = { label: "Updated", icon: PencilLine, tile: "bg-muted text-foreground" };

const CHANGE: Record<string, { label: string; icon: LucideIcon; tile: string }> = {
  add: {
    label: "Added",
    icon: Plus,
    tile: "bg-ok-wash text-ok-text",
  },
  update: UPDATED,
  remove: {
    label: "Removed",
    icon: Minus,
    tile: "bg-danger-wash text-danger-text",
  },
};

/** How each kind of database change looks. A database is never deleted by a sync. */
const DB_KEPT = { label: "Kept", icon: Database, tile: "bg-muted text-muted-foreground" };
const DB_CHANGE: Record<string, { label: string; icon: LucideIcon; tile: string }> = {
  make: { label: "New", icon: Plus, tile: "bg-ok-wash text-ok-text" },
  link: { label: "Linked", icon: Link2, tile: "bg-ok-wash text-ok-text" },
  keep: DB_KEPT,
  plugin: { label: "Set up", icon: Puzzle, tile: "bg-muted text-muted-foreground" },
  unlink: { label: "Unlinked", icon: Link2Off, tile: "bg-warn-wash text-warn-text" },
};

/** How a file comes in, in words, when it isn't simply copied. */
const HOW: Record<string, string> = {
  merge: "only its blueprint settings",
  seed: "only if it's missing",
  template: "filled in with secrets",
};

/** What a sync would change, and the sync: now when stopped; with a restart, or at the
 *  next start, while it runs. */
export function SyncDialog({
  server,
  open,
  onClose,
}: {
  server: ServerDetails;
  open: boolean;
  onClose: () => void;
}) {
  const { raptr, q, queryClient } = useMachine();
  const id = server.id;
  const preview = useQuery({ ...q.blueprintPreview(id, true), enabled: open });
  const [take, setTake] = useState<string[]>([]);
  const ask = useAskIfPlaying(server.state === "running" ? server.players?.online : 0);
  const stopped = isStopped(server);

  // A fresh look each time it opens.
  useEffect(() => {
    if (open) setTake([]);
  }, [open]);

  const sync = useAction({
    // Exactly the commit shown here, even if the branch has got more since.
    run: (restart: boolean) =>
      raptr.call("blueprint_sync", {
        id,
        commit: preview.data?.commit ?? null,
        take,
        restart,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: "Couldn't sync it",
    onDone: () => {
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
      void queryClient.invalidateQueries({ queryKey: ["files", id] });
      void queryClient.invalidateQueries({ queryKey: ["addons", id] });
      void queryClient.invalidateQueries({ queryKey: ["server-settings", id] });
      onClose();
    },
  });

  const p = preview.data;
  const missing = missingSecrets(p);
  const changed = hasChanges(p);
  // Not trusted, it never syncs into a server on this computer.
  const blocked = missing.length > 0 || sync.isPending || (!!p && p.runs_here && !p.trusted);

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-h-[85vh] grid-rows-[auto_minmax(0,1fr)_auto] sm:max-w-xl">
        <DialogHeader>
          <DialogTitle>Changes from the blueprint</DialogTitle>
          <DialogDescription>
            {p ? (
              <>
                <span className="font-mono text-xs text-foreground/80">
                  {shortCommit(p.commit)}
                </span>{" "}
                {p.subject}
              </>
            ) : (
              "Looking at the blueprint…"
            )}
          </DialogDescription>
        </DialogHeader>

        <div className="-mx-4 overflow-y-auto px-4">
          {preview.isPending ? (
            <Loading label="Checking the blueprint" />
          ) : preview.isError ? (
            <Failed error={preview.error} retry={() => void preview.refetch()} />
          ) : (
            p && (
              <PreviewBody
                id={id}
                p={p}
                take={take}
                setTake={setTake}
                missing={missing}
                changed={changed}
              />
            )
          )}
        </div>

        <DialogFooter>
          {!p || !changed ? (
            <Button variant="outline" onClick={onClose}>
              Close
            </Button>
          ) : stopped ? (
            <>
              <Button variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button disabled={blocked} onClick={() => sync.mutate(false)}>
                Sync
              </Button>
            </>
          ) : (
            <>
              <Button variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button variant="outline" disabled={blocked} onClick={() => sync.mutate(false)}>
                Sync at next start
              </Button>
              <Button
                disabled={blocked}
                onClick={async () => {
                  if (await ask("restart")) sync.mutate(true);
                }}
              >
                Sync and restart
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

function PreviewBody({
  id,
  p,
  take,
  setTake,
  missing,
  changed,
}: {
  id: string;
  p: Preview;
  take: string[];
  setTake: (t: string[]) => void;
  missing: Secret[];
  changed: boolean;
}) {
  const plugins = p.changes.filter((c) => c.from === "plugin" && c.change !== "changed_on_server");
  const files = p.changes.filter((c) => c.from !== "plugin" && c.change !== "changed_on_server");
  const kept = p.changes.filter((c) => c.change === "changed_on_server");

  if (!changed)
    return (
      <div className="flex flex-col items-center gap-2 py-8 text-center">
        <CircleCheck className="size-6 text-ok-text" aria-hidden="true" />
        <p className="font-medium">Up to date</p>
        <p className="text-sm text-muted-foreground">
          This server already has everything in the blueprint.
        </p>
      </div>
    );

  const code = p.changes.some((c) => c.from === "plugin" && c.change !== "remove");
  return (
    <div className="flex flex-col gap-5 pb-1">
      {p.runs_here && !p.trusted ? (
        <div className="flex flex-col gap-1 rounded-lg border border-warn/40 bg-warn-wash p-3">
          <p className="flex items-center gap-2 text-sm font-medium text-warn-text">
            <ShieldAlert className="size-4 shrink-0" aria-hidden="true" />
            Trust this blueprint to sync it
          </p>
          <p className="text-xs text-pretty text-muted-foreground">
            It can run code (jars and plugins) on this computer, as you, because this server runs
            here and not in a container. If it's yours, or from someone you trust, turn on “I trust
            this blueprint” in Settings → Blueprint.
          </p>
        </div>
      ) : (
        code && (
          <p className="flex items-start gap-2 text-xs text-pretty text-muted-foreground">
            <ShieldAlert className="mt-px size-3.5 shrink-0" aria-hidden="true" />
            {p.runs_here
              ? "Its jars and plugins are code, and run on this computer as you."
              : "Its jars and plugins are code, and run in this server's container."}
          </p>
        )
      )}

      {missing.length > 0 && (
        <div className="flex flex-col gap-3 rounded-lg border border-warn/40 bg-warn-wash p-3">
          <p className="flex items-center gap-2 text-sm font-medium text-warn-text">
            <AlertTriangle className="size-4 shrink-0" aria-hidden="true" />
            Fill in {missing.length === 1 ? "this secret" : "these secrets"} to sync
          </p>
          {missing.map((s) => (
            <SecretInput key={s.name} id={id} secret={s} />
          ))}
        </div>
      )}

      {p.settings.length > 0 && (
        <Group title="Settings">
          {p.settings.map((s) => (
            <Line key={s} icon={SlidersHorizontal} tile="bg-muted text-muted-foreground">
              {s}
            </Line>
          ))}
        </Group>
      )}

      {p.once.length > 0 && (
        <Group
          title="Console commands, once"
          help="Typed into its console the next time it runs, then never again."
        >
          {[...new Set(p.once)].map((c) => (
            <Line key={c} icon={Terminal} tile="bg-muted text-muted-foreground">
              <span className="font-mono text-xs break-all">{c}</span>
            </Line>
          ))}
        </Group>
      )}

      {p.databases.length > 0 && (
        <Group
          title="Databases"
          help="Shared by the blueprint's servers. Passwords stay on this computer, and a database is never deleted by a sync."
        >
          {p.databases.map((d) => (
            <DbLine key={`${d.kind}-${d.label}-${d.text}`} d={d} />
          ))}
        </Group>
      )}

      {plugins.length > 0 && (
        <Group title="Plugins">
          {plugins.map((c) => (
            <ChangeLine key={c.path} c={c}>
              <span className="font-medium">{c.plugin ?? fileName(c.path)}</span>
              {c.version && <span className="ml-1.5 text-muted-foreground">{c.version}</span>}
            </ChangeLine>
          ))}
        </Group>
      )}

      {files.length > 0 && (
        <Group title="Files">
          {(["add", "update", "remove"] as const).flatMap((kind) =>
            files
              .filter((c) => c.change === kind)
              .map((c) => (
                <ChangeLine key={c.path} c={c}>
                  <span className="font-mono text-xs break-all">{c.path}</span>
                  {HOW[c.from] && c.change !== "remove" && (
                    <span className="ml-1.5 text-xs text-muted-foreground">{HOW[c.from]}</span>
                  )}
                </ChangeLine>
              )),
          )}
        </Group>
      )}

      {kept.length > 0 && (
        <Group
          title="Changed on this server"
          help="Edited here since the last sync, so they're kept unless you replace them."
        >
          {kept.map((c) => (
            <li key={c.path} className="flex flex-col gap-1.5 px-3 py-2.5">
              <span className="flex items-center gap-2.5 text-sm">
                <span className="grid size-6 shrink-0 place-items-center rounded-md bg-warn-wash text-warn-text">
                  <PencilLine className="size-3.5" aria-hidden="true" />
                </span>
                <span className="font-mono text-xs break-all">{c.path}</span>
              </span>
              <CheckRow
                className="ml-8.5 text-xs text-muted-foreground"
                checked={take.includes(c.path)}
                onChange={(on) =>
                  setTake(on ? [...take, c.path] : take.filter((t) => t !== c.path))
                }
              >
                Replace with the blueprint's
              </CheckRow>
            </li>
          ))}
        </Group>
      )}

      {p.notes.length > 0 && (
        <ul className="flex flex-col gap-1 text-xs text-muted-foreground">
          {p.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
    </div>
  );
}

function fileName(path: string): string {
  return path.split("/").pop() ?? path;
}

function Group({ title, help, children }: { title: string; help?: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-1.5">
      <h3 className="font-mono text-[0.6875rem] tracking-wider text-muted-foreground uppercase">
        {title}
      </h3>
      {help && <p className="text-xs text-muted-foreground">{help}</p>}
      <ul className="divide-y rounded-lg border bg-card">{children}</ul>
    </section>
  );
}

function Line({
  icon: Icon,
  tile,
  label,
  children,
}: {
  icon: LucideIcon;
  tile: string;
  label?: string;
  children: ReactNode;
}) {
  return (
    <li className="flex items-center gap-2.5 px-3 py-2 text-sm">
      <span className={cn("grid size-6 shrink-0 place-items-center rounded-md", tile)}>
        <Icon className="size-3.5" aria-hidden="true" />
      </span>
      <span className="min-w-0 flex-1">{children}</span>
      {label && <span className="shrink-0 text-xs text-muted-foreground">{label}</span>}
    </li>
  );
}

function DbLine({ d }: { d: DbChange }) {
  const kind = DB_CHANGE[d.kind] ?? DB_KEPT;
  return (
    <Line icon={kind.icon} tile={kind.tile} label={kind.label}>
      {d.text}
    </Line>
  );
}

function ChangeLine({ c, children }: { c: Change; children: ReactNode }) {
  const kind = CHANGE[c.change] ?? UPDATED;
  return (
    <Line
      icon={c.from === "plugin" && c.change === "add" ? Puzzle : kind.icon}
      tile={kind.tile}
      label={kind.label}
    >
      {children}
    </Line>
  );
}

/** A secret's value: typed in, saved, never shown again. */
export function SecretInput({ id, secret }: { id: string; secret: Secret }) {
  const { raptr, queryClient } = useMachine();
  const [value, setValue] = useState("");
  const field = useId();
  const save = useAction({
    run: () => raptr.call("blueprint_secret_set", { id, name: secret.name, value }),
    done: `Saved ${secret.name}`,
    failed: "Couldn't save it",
    onDone: () => {
      setValue("");
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
    },
  });
  return (
    <form
      className="flex flex-col gap-1.5"
      onSubmit={(e) => {
        e.preventDefault();
        if (value) save.mutate();
      }}
    >
      <label htmlFor={field} className="text-sm">
        <span className="font-mono text-xs">{secret.name}</span>
        {secret.ask && <span className="ml-2 text-muted-foreground">{secret.ask}</span>}
      </label>
      <div className="flex gap-2">
        <Input
          id={field}
          type="password"
          autoComplete="off"
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={secret.set ? "Type a new value" : "Type its value"}
          className="flex-1 bg-card"
        />
        <Button type="submit" variant="outline" disabled={!value || save.isPending}>
          Save
        </Button>
      </div>
    </form>
  );
}
