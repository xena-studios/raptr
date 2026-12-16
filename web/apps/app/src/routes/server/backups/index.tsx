// A server's backups: when the last and next ones are, where copies are kept (this
// computer and destinations such as an external drive or S3, each with its own rules),
// and every backup by day, to restore, browse, note, copy or delete.
import type { BackupsListResult, BackupsOverviewResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  Archive,
  CheckCircle2,
  ChevronDown,
  Cloud,
  CloudDownload,
  Copy,
  Database as DatabaseIcon,
  FolderSearch,
  HardDrive,
  Laptop,
  Loader2,
  Lock,
  MoreHorizontal,
  NotebookPen,
  Plus,
  RotateCcw,
  Settings2,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { useMemo, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { type Destination, DestinationDialog } from "@/components/destination-dialog";
import { Empty, Failed } from "@/components/empty";
import { Section } from "@/components/page";
import { TabSkeleton } from "@/components/skeleton";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";
import { dayLabel, type Retention, retentionWords, timeOf, untilWords } from "@/lib/backups";
import { useMayGuarded, usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { ago, bytes, canStart, dateTime } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { BrowseDialog } from "./browse-dialog";
import { DeleteDialog } from "./delete-dialog";
import { KeepDialog } from "./keep-dialog";
import { RestoreDialog } from "./restore-dialog";

type Backup = BackupsListResult[number];
type Overview = BackupsOverviewResult;
type CopyInfo = Overview["copies"][number];

export default function BackupsTab({ server }: { server: ServerDetails }) {
  const { raptr, q, queryClient } = useMachine();
  const id = server.id;
  const backups = useQuery(q.backups(id));
  const overview = useQuery(q.backupsOverview(id));
  const destinations = useQuery(q.destinations());
  const linked = useQuery(q.databases(id));
  const { prompt } = useConfirm();
  const [browsing, setBrowsing] = useState<Backup | null>(null);
  const [deleting, setDeleting] = useState<Backup | null>(null);
  const [keeping, setKeeping] = useState<"local" | CopyInfo | null>(null);
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<Destination | null>(null);

  const create = useAction({
    run: (label?: string) => raptr.call("backup_create", { id, label: label ?? null }),
    done: (r) => `Backed up: ${bytes(r.added)} new`,
    failed: "Couldn't back it up",
    refresh: [["backups", id]],
  });
  const settings = useAction({
    run: (change: {
      keep?: Retention;
      copy_to?: string[];
      copy_keep?: Record<string, Retention>;
      include_databases?: boolean;
    }) => raptr.call("backup_settings_set", { id, ...change }),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.backupsOverview(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["destinations"] });
    },
  });
  const copyNow = useAction({
    run: (v: { name: string; to: string; where: string }) =>
      raptr.call("backup_copy", { id, name: v.name, to: v.to }),
    done: (_r, v) => `Copying to ${v.where}`,
    failed: "Couldn't copy it",
  });
  const schedule = useAction({
    run: (hours: number | null) =>
      raptr.call("server_settings_set", { id, backup_every_hours: hours ?? 0 }),
    failed: "Couldn't change the schedule",
    refresh: [
      ["backups", id],
      ["server-settings", id],
      ["schedules", id],
    ],
  });

  const o = overview.data;
  const list = backups.data ?? [];
  const newest = list.find((b) => !b.legacy) ?? list[0];
  const copyTo = o?.copies.map((c) => c.destination) ?? [];
  const unused = (destinations.data ?? []).filter((d) => !copyTo.includes(d.id));
  const names = useMemo(
    () => new Map((destinations.data ?? []).map((d) => [d.id, d])),
    [destinations.data],
  );

  async function backUpWithNote() {
    const label = await prompt({
      title: "Back up with a note",
      label: "Note",
      description: "Shown next to it, so it's easy to find again.",
      confirm: "Back up",
      maxLength: 80,
    });
    if (label !== null) create.mutate(label);
  }

  if (backups.isError)
    return (
      <div className="p-6">
        <Failed error={backups.error} retry={() => void backups.refetch()} />
      </div>
    );
  if (backups.isPending || overview.isPending) return <TabSkeleton tab="backups" />;

  const next = untilWords(o?.next);
  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-8 p-6">
      {/* The summary: last backup, next one, and the way to make one now. */}
      <section className="overflow-hidden rounded-xl border bg-card">
        <div className="flex flex-wrap items-center gap-5 p-5">
          <span className="grid size-12 shrink-0 place-items-center rounded-lg bg-brand-wash text-brand">
            <Archive className="size-6" />
          </span>
          <div className="min-w-0 flex-1">
            <p className="font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
              Last backup
            </p>
            <h2
              className="mt-0.5 text-lg font-semibold tracking-tight"
              title={newest ? dateTime(newest.created) : undefined}
            >
              {newest ? ago(newest.created) : "None yet"}
            </h2>
            <p className="mt-0.5 text-sm text-muted-foreground">
              {o?.every_hours
                ? `Automatic every ${o.every_hours === 1 ? "hour" : o.every_hours === 24 ? "day" : `${o.every_hours} hours`}${next ? `, next ${next}` : ""}.`
                : "Automatic backups are off."}{" "}
              Only what changed is stored each time.
            </p>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            <Button variant="outline" size="sm" onClick={() => setKeeping("local")}>
              <Settings2 data-icon="inline-start" /> Schedule
            </Button>
            <div className="flex">
              <Button
                size="sm"
                className="rounded-r-none"
                onClick={() => create.mutate(undefined)}
                disabled={create.isPending || server.busy != null}
              >
                <Plus data-icon="inline-start" /> {create.isPending ? "Backing up…" : "Back up now"}
              </Button>
              <DropdownMenu>
                <DropdownMenuTrigger
                  render={
                    <Button
                      size="sm"
                      className="rounded-l-none border-l border-l-primary-foreground/20 px-1.5"
                      aria-label="More ways to back up"
                      disabled={create.isPending || server.busy != null}
                    />
                  }
                >
                  <ChevronDown />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  <DropdownMenuItem onClick={() => void backUpWithNote()}>
                    <NotebookPen /> Back up with a note…
                  </DropdownMenuItem>
                </DropdownMenuContent>
              </DropdownMenu>
            </div>
          </div>
        </div>
        {o && (linked.data?.length ?? 0) > 0 && (
          <div className="flex items-center gap-4 border-t px-5 py-3">
            <DatabaseIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div className="min-w-0 flex-1">
              <p id="backups-include-databases" className="text-sm font-medium">
                Include its databases
              </p>
              <p className="text-xs text-pretty text-muted-foreground">
                {o.include_databases
                  ? `Each backup holds ${linked.data?.map((d) => d.name).join(", ")} too, so a restore can put them back.`
                  : "Backups hold the server's files only."}
              </p>
            </div>
            <Switch
              checked={o.include_databases}
              disabled={settings.isPending}
              onCheckedChange={(on) => settings.mutate({ include_databases: on })}
              aria-labelledby="backups-include-databases"
            />
          </div>
        )}
      </section>

      {/* Where they're kept. */}
      <Section
        title="Where backups are kept"
        description="A copy away from this computer survives it failing, being lost or wiped."
      >
        <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
          <PlaceCard
            icon={Laptop}
            name="This computer"
            status={
              <span className="flex items-center gap-1.5">
                <CheckCircle2 className="size-3.5 text-ok" />{" "}
                {list.filter((b) => b.locations.includes("local")).length} backups
              </span>
            }
            detail={o ? `${bytes(o.local_bytes)} used · ${bytes(o.local_free)} free` : undefined}
            rules={o ? retentionWords(o.keep) : undefined}
            menu={
              <DropdownMenuItem onClick={() => setKeeping("local")}>
                <Settings2 /> Schedule and what to keep…
              </DropdownMenuItem>
            }
          />
          {o?.copies.map((c) => {
            const d = names.get(c.destination);
            return (
              <PlaceCard
                key={c.destination}
                icon={c.kind === "folder" ? HardDrive : Cloud}
                name={c.name}
                locked={d?.encrypted}
                status={<CopyLine copy={c} />}
                progress={c.state === "copying" && c.total ? c.done / c.total : undefined}
                detail={c.used_bytes != null ? `${bytes(c.used_bytes)} used there` : undefined}
                rules={retentionWords(c.keep)}
                action={
                  c.state === "failed" && newest ? (
                    <Button
                      size="xs"
                      variant="outline"
                      onClick={() =>
                        void raptr
                          .call("backup_copy", { id, name: newest.name, to: c.destination })
                          .then(() => toast.success(`Trying ${c.name} again`))
                          .catch((e) => toast.error("Couldn't copy it", String(e?.message ?? e)))
                      }
                    >
                      Try again
                    </Button>
                  ) : undefined
                }
                menu={
                  <>
                    <DropdownMenuItem onClick={() => setKeeping(c)}>
                      <Settings2 /> What to keep there…
                    </DropdownMenuItem>
                    {newest && !newest.legacy && (
                      <DropdownMenuItem
                        disabled={c.state === "copying"}
                        onClick={() =>
                          copyNow.mutate({ name: newest.name, to: c.destination, where: c.name })
                        }
                      >
                        <Copy /> Copy the newest backup now
                      </DropdownMenuItem>
                    )}
                    {d && (
                      <DropdownMenuItem onClick={() => setEditing(d)}>
                        <Settings2 /> Change the destination…
                      </DropdownMenuItem>
                    )}
                    <DropdownMenuSeparator />
                    <DropdownMenuItem
                      onClick={() =>
                        settings.mutate(
                          { copy_to: copyTo.filter((x) => x !== c.destination) },
                          {
                            onSuccess: () =>
                              toast.success(
                                `No longer copying to ${c.name}`,
                                "Backups already there stay.",
                              ),
                          },
                        )
                      }
                    >
                      Stop copying here
                    </DropdownMenuItem>
                  </>
                }
              />
            );
          })}
          {unused.map((d) => (
            <div
              key={d.id}
              className="flex flex-col gap-2 rounded-lg border border-dashed p-4 text-sm"
            >
              <span className="flex items-center gap-2 font-medium">
                {d.kind === "folder" ? (
                  <HardDrive className="size-4 text-muted-foreground" />
                ) : (
                  <Cloud className="size-4 text-muted-foreground" />
                )}
                {d.name}
                {d.encrypted && (
                  <Lock className="size-3 text-muted-foreground" aria-label="Encrypted" />
                )}
              </span>
              <span className="text-xs text-muted-foreground">Not used by this server.</span>
              <Button
                size="sm"
                variant="outline"
                className="mt-auto self-start"
                onClick={() =>
                  settings.mutate(
                    { copy_to: [...copyTo, d.id] },
                    {
                      onSuccess: () =>
                        toast.success(`Copying backups to ${d.name}`, "The newest goes there now."),
                    },
                  )
                }
              >
                Copy backups here
              </Button>
            </div>
          ))}
          <button
            type="button"
            onClick={() => setAdding(true)}
            className="flex min-h-28 flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed p-4 text-sm text-muted-foreground transition-colors hover:border-brand/50 hover:text-foreground"
          >
            <Plus className="size-5" />
            Add a destination
            <span className="text-xs">
              Another drive, or online storage (Backblaze, Cloudflare, Amazon…)
            </span>
          </button>
        </div>
      </Section>

      {/* Every backup, by day. */}
      <Section
        title="Backups"
        description={
          server.backup_skip.length > 0 && (
            <>
              They leave out {server.game ?? "the game"}'s own files, which a reinstall puts back:{" "}
              <span className="font-mono text-xs">{server.backup_skip.join(", ")}</span>. A restore
              leaves those as they are.
            </>
          )
        }
      >
        {list.length === 0 ? (
          <Empty icon={Archive} title="No backups yet">
            {server.backup_skip.length > 0
              ? "A backup is a copy of the server's saves and settings you can go back to."
              : "A backup is a copy of the whole server (worlds, settings, add-ons) you can go back to."}{" "}
            Make one now, or turn on automatic backups with Schedule.
          </Empty>
        ) : (
          <Timeline
            server={server}
            backups={list}
            names={names}
            copyTo={copyTo}
            onBrowse={setBrowsing}
            onDelete={setDeleting}
          />
        )}
      </Section>

      <BrowseDialog server={server} backup={browsing} onClose={() => setBrowsing(null)} />
      <DeleteDialog
        server={server}
        backup={deleting}
        names={names}
        onClose={() => setDeleting(null)}
      />
      <KeepDialog
        open={keeping !== null}
        title={
          keeping === "local" ? "Automatic backups" : `What ${keeping ? keeping.name : ""} keeps`
        }
        description={
          keeping === "local"
            ? "How often the server is backed up, and which backups this computer keeps."
            : "Destinations usually keep backups longer than this computer: they're there for when everything else is gone."
        }
        value={
          keeping === "local"
            ? (o?.keep ?? { last: 6, daily: 7, weekly: 4, monthly: 0 })
            : (keeping?.keep ?? { last: 3, daily: 14, weekly: 8, monthly: 6 })
        }
        everyHours={o?.every_hours ?? null}
        schedule={keeping === "local"}
        onClose={() => setKeeping(null)}
        onSave={(c) => {
          if (keeping === "local") {
            settings.mutate({ keep: c.keep });
            if (c.everyHours !== (o?.every_hours ?? null)) schedule.mutate(c.everyHours ?? null);
          } else if (keeping) settings.mutate({ copy_keep: { [keeping.destination]: c.keep } });
        }}
      />
      <DestinationDialog
        open={adding || editing !== null}
        editing={editing}
        onClose={() => {
          setAdding(false);
          setEditing(null);
        }}
        onSaved={(d) => {
          if (adding && !copyTo.includes(d.id)) settings.mutate({ copy_to: [...copyTo, d.id] });
        }}
      />
    </div>
  );
}

function PlaceCard({
  icon: Icon,
  name,
  locked,
  status,
  progress,
  detail,
  rules,
  action,
  menu,
}: {
  icon: typeof Laptop;
  name: string;
  locked?: boolean;
  status: React.ReactNode;
  progress?: number;
  detail?: string;
  rules?: string;
  action?: React.ReactNode;
  menu: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2 rounded-lg border bg-card p-4">
      <div className="flex items-center gap-2">
        <Icon className="size-4 text-muted-foreground" />
        <span className="min-w-0 flex-1 truncate text-sm font-medium">{name}</span>
        {locked && (
          <span title="Encrypted with a password">
            <Lock className="size-3.5 text-muted-foreground" aria-label="Encrypted" />
          </span>
        )}
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Button variant="ghost" size="icon-sm" aria-label={`${name} options`} />}
          >
            <MoreHorizontal />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="min-w-56">
            {menu}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      <div className="text-sm">{status}</div>
      {progress !== undefined && (
        <div
          className="h-1.5 overflow-hidden rounded-full bg-muted"
          role="progressbar"
          aria-valuenow={Math.round(progress * 100)}
          aria-valuemin={0}
          aria-valuemax={100}
        >
          <div
            className="h-full rounded-full bg-brand transition-[width] duration-300"
            style={{ width: `${Math.max(3, progress * 100)}%` }}
          />
        </div>
      )}
      {detail && <p className="text-xs text-muted-foreground">{detail}</p>}
      {rules && <p className="text-xs text-pretty text-muted-foreground">{rules}</p>}
      {action && <div className="mt-auto pt-1">{action}</div>}
    </div>
  );
}

function CopyLine({ copy }: { copy: CopyInfo }) {
  if (copy.state === "copying")
    return (
      <span className="flex items-center gap-1.5">
        <Loader2 className="size-3.5 animate-spin text-muted-foreground" />
        Copying… {copy.total ? `${bytes(copy.done)} of ${bytes(copy.total)}` : ""}
      </span>
    );
  if (copy.state === "failed")
    return (
      <span className="flex items-start gap-1.5 text-danger-text">
        <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
        <span className="text-pretty">{copy.error ?? "The last copy failed."}</span>
      </span>
    );
  return (
    <span className="flex items-center gap-1.5">
      <CheckCircle2 className="size-3.5 text-ok" />
      {copy.last_copied ? `Up to date · ${ago(copy.last_copied)}` : "Nothing copied yet"}
    </span>
  );
}

function Timeline({
  server,
  backups,
  names,
  copyTo,
  onBrowse,
  onDelete,
}: {
  server: ServerDetails;
  backups: Backup[];
  names: Map<string, Destination>;
  copyTo: string[];
  onBrowse: (b: Backup) => void;
  onDelete: (b: Backup) => void;
}) {
  const { raptr } = useMachine();
  const id = server.id;
  const { prompt } = useConfirm();
  const [filter, setFilter] = useState<"all" | "manual" | "noted">("all");
  const [restoring, setRestoring] = useState<Backup | null>(null);
  const may = usePerm();
  const mayGuarded = useMayGuarded();
  const mayRestore = may("backups.restore", id) && mayGuarded(server);
  const label = useAction({
    run: (v: { name: string; label: string }) => raptr.call("backup_label", { id, ...v }),
    done: (r) => r.message,
    refresh: [["backups", id]],
  });
  const copy = useAction({
    run: (v: { name: string; to: string }) => raptr.call("backup_copy", { id, ...v }),
    done: (r) => r.message,
    failed: "Couldn't copy it",
  });
  const stopped = canStart(server.state);

  const shown = backups.filter(
    (b) => filter === "all" || (filter === "manual" ? !b.automatic : Boolean(b.label)),
  );
  const days: [string, Backup[]][] = [];
  for (const b of shown) {
    const day = b.legacy ? "From an older version of Raptr" : dayLabel(b.created);
    const last = days.at(-1);
    if (last && last[0] === day) last[1].push(b);
    else days.push([day, [b]]);
  }

  return (
    <div className="flex flex-col gap-4">
      <div role="tablist" aria-label="Show" className="flex gap-1">
        {(
          [
            ["all", "All"],
            ["manual", "Made by you"],
            ["noted", "With a note"],
          ] as const
        ).map(([f, text]) => (
          <button
            key={f}
            type="button"
            role="tab"
            aria-selected={filter === f}
            onClick={() => setFilter(f)}
            className={cn(
              "rounded-md border px-2.5 py-1 text-xs transition-colors",
              filter === f
                ? "border-brand/50 bg-brand-wash text-foreground"
                : "border-transparent text-muted-foreground hover:bg-muted hover:text-foreground",
            )}
          >
            {text}
          </button>
        ))}
      </div>
      {days.length === 0 && (
        <p className="py-6 text-center text-sm text-muted-foreground">None here.</p>
      )}
      {days.map(([day, items]) => (
        <section key={day}>
          <h3 className="mb-1.5 text-xs font-medium text-muted-foreground">{day}</h3>
          <ul className="divide-y rounded-lg border bg-card">
            {items.map((b) => {
              const local = b.locations.includes("local");
              const missing = copyTo.filter((d) => !b.locations.includes(d));
              return (
                <li key={b.name} className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
                  <span
                    className="w-16 shrink-0 font-mono text-xs text-muted-foreground tabular-nums"
                    title={dateTime(b.created)}
                  >
                    {b.legacy ? "zip" : timeOf(b.created)}
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex flex-wrap items-center gap-2 text-sm">
                      <span
                        className={cn(
                          "truncate",
                          b.label ? "font-medium" : "text-muted-foreground",
                        )}
                      >
                        {b.label ?? (b.automatic ? "Automatic" : "Made by you")}
                      </span>
                      {b.label && b.automatic && <Badge variant="secondary">automatic</Badge>}
                    </span>
                    <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                      <span>
                        {bytes(b.size)}
                        {!b.legacy && b.added > 0 && <> · {bytes(b.added)} new</>}
                      </span>
                      <span className="flex items-center gap-1.5">
                        {b.locations.map((l) => (
                          <Where key={l} location={l} destination={names.get(l)} />
                        ))}
                      </span>
                      {b.databases?.map((d) => (
                        <HeldDatabase key={d.id} db={d} />
                      ))}
                    </span>
                  </span>
                  <div className="flex items-center gap-1">
                    <Button variant="ghost" size="sm" onClick={() => onBrowse(b)}>
                      <FolderSearch data-icon="inline-start" /> Files
                    </Button>
                    {mayRestore && (
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={!stopped}
                        title={stopped ? undefined : "Stop the server to restore"}
                        onClick={() => setRestoring(b)}
                      >
                        {local ? (
                          <RotateCcw data-icon="inline-start" />
                        ) : (
                          <CloudDownload data-icon="inline-start" />
                        )}
                        Restore
                      </Button>
                    )}
                    <DropdownMenu>
                      <DropdownMenuTrigger
                        render={
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`More for the backup from ${dateTime(b.created)}`}
                          />
                        }
                      >
                        <MoreHorizontal />
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end" className="min-w-52">
                        {!b.legacy && (
                          <DropdownMenuItem
                            onClick={async () => {
                              const text = await prompt({
                                title: b.label ? "Change the note" : "Add a note",
                                label: "Note",
                                initial: b.label ?? "",
                                confirm: "Save",
                                maxLength: 80,
                              });
                              if (text !== null) label.mutate({ name: b.name, label: text });
                            }}
                          >
                            <NotebookPen /> {b.label ? "Change the note…" : "Add a note…"}
                          </DropdownMenuItem>
                        )}
                        {!b.legacy && missing.length > 0 && (
                          <DropdownMenuSub>
                            <DropdownMenuSubTrigger>
                              <Copy /> Copy to
                            </DropdownMenuSubTrigger>
                            <DropdownMenuSubContent>
                              {missing.map((d) => (
                                <DropdownMenuItem
                                  key={d}
                                  onClick={() => copy.mutate({ name: b.name, to: d })}
                                >
                                  {names.get(d)?.name ?? d}
                                </DropdownMenuItem>
                              ))}
                            </DropdownMenuSubContent>
                          </DropdownMenuSub>
                        )}
                        <DropdownMenuSeparator />
                        <DropdownMenuItem variant="destructive" onClick={() => onDelete(b)}>
                          <Trash2 /> Delete…
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  </div>
                </li>
              );
            })}
          </ul>
        </section>
      ))}
      <RestoreDialog server={server} backup={restoring} onClose={() => setRestoring(null)} />
    </div>
  );
}

/** A linked database in a backup, or one left out of it (and why, on hover). */
function HeldDatabase({ db }: { db: NonNullable<Backup["databases"]>[number] }) {
  if (db.skipped)
    return (
      <span
        className="inline-flex items-center gap-1 text-[0.7rem] text-warn-text"
        title={`Not in this backup: ${db.skipped}`}
      >
        <TriangleAlert className="size-3" aria-hidden="true" />
        Without {db.name}
        <span className="sr-only">: {db.skipped}</span>
      </span>
    );
  return (
    <span
      className="inline-flex items-center gap-1 text-[0.7rem]"
      title={`With the ${db.name} database`}
    >
      <DatabaseIcon className="size-3" aria-hidden="true" />
      With {db.name}
    </span>
  );
}

/** Where a backup is: a small chip for this computer or a destination. */
function Where({ location, destination }: { location: string; destination?: Destination }) {
  const local = location === "local";
  const Icon = local ? Laptop : destination?.kind === "folder" ? HardDrive : Cloud;
  return (
    <span
      className="inline-flex items-center gap-1 rounded border px-1.5 py-px text-[0.7rem] text-foreground/80"
      title={local ? "On this computer" : `At ${destination?.name ?? location}`}
    >
      <Icon className="size-3" />
      {local ? "This computer" : (destination?.name ?? location)}
    </span>
  );
}
