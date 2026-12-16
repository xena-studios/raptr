// A database host's page: how it's doing, its databases (with how to connect from this
// computer, the password and the servers using each), its version, settings, access from
// other computers, backups, activity and logs.
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { Archive, Plus, RefreshCw, RotateCcw, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field, Rows, Select, SwitchRow } from "@/components/form";
import { ScreenHeader, Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ago, bytes, dateTime, megabytes } from "@/lib/format";
import { Link, useNavigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { HostActivity, HostHealth } from "./health";
import { useDeleteHost } from "./index";
import { Access } from "./reach";
import {
  Connection,
  type Database,
  type DbHost,
  engineInfo,
  engineLine,
  HostBadge,
  HostNotice,
  HostPower,
} from "./shared";
import { DatabaseTools } from "./tools";
import { Version } from "./updates";

export function HostPage() {
  const { q } = useMachine();
  const { host: id } = useParams({ strict: false }) as { host: string };
  const hosts = useQuery(q.dbHosts());
  const host = hosts.data?.find((h) => h.id === id);
  if (hosts.isPending)
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (hosts.isError)
    return (
      <div className="p-8">
        <Failed error={hosts.error} retry={() => void hosts.refetch()} />
      </div>
    );
  if (!host)
    return (
      <div className="p-8">
        <Empty title="No such database host">
          It may have been deleted. <Link to="/databases">See them all</Link>.
        </Empty>
      </div>
    );
  return <Host host={host} />;
}

function Host({ host: h }: { host: DbHost }) {
  const navigate = useNavigate();
  const del = useDeleteHost(h, () => void navigate({ to: "/databases" }));
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title={
          <span className="flex items-center gap-2">
            {h.name} <HostBadge state={h.state} />
          </span>
        }
        actions={
          <>
            <HostPower host={h} size="default" />
            <Button variant="ghost" disabled={del.isPending} onClick={() => void del.ask()}>
              <Trash2 data-icon="inline-start" /> Delete
            </Button>
          </>
        }
      >
        <Link to="/databases" className="underline-offset-4 hover:underline">
          Databases
        </Link>{" "}
        · {engineLine(h)} · port {h.port} on this computer
        {h.size_bytes != null && ` · ${bytes(h.size_bytes)}`}
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-5xl flex-col gap-10 px-6 pt-6 pb-12 max-md:px-4">
          <HostNotice host={h} />
          <HostHealth host={h} />
          <Databases host={h} />
          <Version host={h} />
          <Settings host={h} />
          <Access host={h} />
          <Backups host={h} />
          <HostActivity host={h} />
          <Logs host={h} />
        </div>
      </div>
    </div>
  );
}

function Databases({ host: h }: { host: DbHost }) {
  const { raptr, q } = useMachine();
  const all = useQuery(q.databases());
  const [label, setLabel] = useState("");
  const create = useAction({
    run: (name: string) => raptr.call("database_create", { host: h.id, label: name }),
    done: (r) => (r ? `Made ${r.name}` : "Made it"),
    failed: "Couldn't make it",
    refresh: [["databases"], ["db-hosts"]],
    onDone: () => setLabel(""),
  });
  const mine = (all.data ?? []).filter((d) => d.host === h.id);
  // A Valkey host holds one database.
  const full = h.engine === "valkey" && mine.length > 0;
  function submit(e: FormEvent) {
    e.preventDefault();
    if (label.trim()) create.mutate(label.trim());
  }
  return (
    <Section
      title={h.engine === "valkey" ? "Database" : "Databases"}
      description={
        h.engine === "valkey"
          ? "Valkey has one keyspace, so this host holds one database, with its own user. These details are for connecting from this computer; servers get their own in their Databases tab."
          : "Each has its own user that can reach only it. These details are for connecting from this computer; servers get their own in their Databases tab."
      }
    >
      {all.isPending ? (
        <Loading />
      ) : all.isError ? (
        <Failed error={all.error} retry={() => void all.refetch()} />
      ) : mine.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          None yet. Most are made from a server's Databases tab, which links them too.
        </p>
      ) : (
        <ul className="flex flex-col gap-3">
          {mine.map((d) => (
            <DatabaseCard key={d.id} db={d} />
          ))}
        </ul>
      )}
      {!full && (
        <form onSubmit={submit} className="flex max-w-md gap-2">
          <Input
            aria-label="New database's name"
            placeholder="Name: letters, digits and _"
            value={label}
            pattern="[A-Za-z0-9_]+"
            maxLength={32}
            onChange={(e) => setLabel(e.target.value)}
            className="font-mono"
          />
          <Button type="submit" variant="outline" disabled={!label.trim() || create.isPending}>
            <Plus data-icon="inline-start" /> New database
          </Button>
        </form>
      )}
    </Section>
  );
}

function DatabaseCard({ db }: { db: Database }) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const del = useAction({
    run: () => raptr.call("database_delete", { id: db.id, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't delete it",
    refresh: [["databases"], ["db-hosts"]],
  });
  return (
    <li className="flex flex-col gap-4 rounded-lg border bg-card p-4">
      <div className="flex flex-wrap items-start gap-3">
        <div className="min-w-0 flex-1">
          <p className="truncate font-mono text-sm font-medium">{db.name}</p>
          <p className="mt-0.5 text-sm text-muted-foreground">
            {db.size_bytes != null ? bytes(db.size_bytes) : "Size unknown"} ·{" "}
            {db.links.length === 0 ? (
              "No server uses it"
            ) : (
              <>
                Used by{" "}
                {db.links.map((l, i) => (
                  <span key={l.server}>
                    {i > 0 && ", "}
                    <Link
                      to="/servers/$id/$tab"
                      params={{ id: l.server, tab: "databases" }}
                      className="text-foreground underline underline-offset-4"
                    >
                      {l.server_name}
                    </Link>
                  </span>
                ))}
              </>
            )}
          </p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          disabled={del.isPending}
          aria-label={`Delete ${db.name}`}
          onClick={async () => {
            if (
              await confirm({
                title: `Delete ${db.name}?`,
                description: `Everything in it goes${db.links.length ? `, and ${db.links.map((l) => l.server_name).join(", ")} lose${db.links.length === 1 ? "s" : ""} it` : ""}. ${db.engine === "valkey" ? "Its Valkey host goes with it; a final backup is kept for 30 days." : "Its host is backed up first."}`,
                confirm: "Delete",
                destructive: true,
                typeToConfirm: db.name,
              })
            )
              del.mutate();
          }}
        >
          <Trash2 />
        </Button>
      </div>
      <Connection db={db} />
      <DatabaseTools db={db} />
    </li>
  );
}

function Settings({ host: h }: { host: DbHost }) {
  const { raptr } = useMachine();
  const save = useAction({
    run: (change: { memory_mb?: number; keep_running?: boolean }) =>
      raptr.call("db_host_settings", { id: h.id, ...change }),
    done: (r) => r.message,
    failed: "Couldn't save it",
    refresh: [["db-hosts"]],
  });
  const info = engineInfo(h.engine);
  const choices = info.memoryChoices.includes(h.memory_mb)
    ? info.memoryChoices
    : [...info.memoryChoices, h.memory_mb].sort((a, b) => a - b);
  return (
    <Section title="Settings">
      <Rows>
        <div className="py-3">
          <Field
            label="Memory"
            htmlFor="db-memory"
            help={`Used from its next start. ${megabytes(info.memory)} is plenty for a few servers' plugins.`}
          >
            <Select
              id="db-memory"
              className="max-w-48"
              value={h.memory_mb}
              disabled={save.isPending}
              onChange={(e) => save.mutate({ memory_mb: Number(e.target.value) })}
            >
              {choices.map((m) => (
                <option key={m} value={m}>
                  {megabytes(m)}
                </option>
              ))}
            </Select>
          </Field>
        </div>
        <SwitchRow
          label="Keep running"
          help="Off: it starts with the servers using it and stops a few minutes after the last one does."
          checked={h.keep_running}
          disabled={save.isPending}
          onChange={(on) => save.mutate({ keep_running: on })}
        />
      </Rows>
    </Section>
  );
}

function Backups({ host: h }: { host: DbHost }) {
  const { raptr, q } = useMachine();
  const { confirm } = useConfirm();
  const list = useQuery(q.dbBackups(h.id));
  const create = useAction({
    run: () => raptr.call("db_host_backup", { id: h.id }),
    done: (r) => `Backed up: ${bytes(r.added)} new`,
    failed: "Couldn't back it up",
    refresh: [["db-hosts"]],
  });
  const restore = useAction({
    run: (backup: string) => raptr.call("db_host_restore", { id: h.id, backup, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't restore it",
    refresh: [["db-hosts"], ["databases"]],
  });
  return (
    <Section
      title="Backups"
      description="Every database in it, once a day and before every change that could lose data."
      actions={
        <Button
          size="sm"
          disabled={create.isPending || h.state !== "running"}
          onClick={() => create.mutate()}
        >
          <Archive data-icon="inline-start" /> {create.isPending ? "Backing up…" : "Back up now"}
        </Button>
      }
    >
      {list.isPending ? (
        <Loading />
      ) : list.isError ? (
        <Failed error={list.error} retry={() => void list.refetch()} />
      ) : list.data.length === 0 ? (
        <p className="text-sm text-muted-foreground">None yet. The first is made today.</p>
      ) : (
        <ul className="divide-y rounded-lg border bg-card">
          {list.data.map((b) => (
            <li key={b.name} className="flex items-center gap-3 px-3 py-2.5">
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-2 text-sm font-medium">
                  <span title={dateTime(b.created)}>{ago(b.created)}</span>
                  {b.automatic && <Badge variant="secondary">Automatic</Badge>}
                </span>
                <span className="block truncate text-xs text-muted-foreground">
                  {b.label ? `${b.label} · ` : ""}
                  {bytes(b.size)}
                </span>
              </span>
              <Button
                variant="outline"
                size="sm"
                disabled={restore.isPending}
                aria-label={`Restore the backup from ${ago(b.created)}`}
                onClick={async () => {
                  if (
                    await confirm({
                      title: "Restore this backup?",
                      description: `${h.name}'s databases go back to how they were ${ago(b.created)}. What's there now is backed up first.`,
                      confirm: "Restore",
                      destructive: true,
                    })
                  )
                    restore.mutate(b.name);
                }}
              >
                <RotateCcw data-icon="inline-start" /> Restore
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

function Logs({ host: h }: { host: DbHost }) {
  const { q } = useMachine();
  const [open, setOpen] = useState(false);
  const logs = useQuery({ ...q.dbLogs(h.id), enabled: open });
  return (
    <Section
      title="Logs"
      description={`What ${engineInfo(h.engine).name} said lately, newest last.`}
      actions={
        <Button
          variant="outline"
          size="sm"
          disabled={logs.isFetching}
          onClick={() => (open ? void logs.refetch() : setOpen(true))}
        >
          <RefreshCw data-icon="inline-start" /> {open ? "Refresh" : "Show logs"}
        </Button>
      }
    >
      {open &&
        (logs.isPending ? (
          <Loading />
        ) : logs.isError ? (
          <Failed error={logs.error} retry={() => void logs.refetch()} />
        ) : (
          <pre
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrolling box needs to take focus to scroll by keyboard
            tabIndex={0}
            role="log"
            aria-label={`${h.name}'s logs`}
            className="max-h-80 overflow-auto rounded-lg border bg-card p-3 font-mono text-xs leading-relaxed whitespace-pre-wrap selectable"
          >
            {logs.data.length ? logs.data.join("\n") : "Nothing yet."}
          </pre>
        ))}
    </Section>
  );
}
