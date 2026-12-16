// A server's Databases tab: the databases it uses, with how it reaches each (its address
// depends on how the server runs), the variables it gets, the password and Unlink; "New
// database" (one click: Raptr makes the MariaDB host the first time; MySQL, PostgreSQL,
// Valkey and MongoDB a choice away), "Link an existing one", and "Use for a plugin" for
// plugins whose database settings Raptr can write.
import type { DatabasePluginsResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, Link2, Plus, Unlink } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed } from "@/components/empty";
import { Select } from "@/components/form";
import { Section } from "@/components/page";
import { TabSkeleton } from "@/components/skeleton";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { bytes } from "@/lib/format";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import {
  Connection,
  type Database,
  ENGINES,
  type Engine,
  engineInfo,
  enginesList,
  HostNotice,
} from "../databases/shared";
import { DatabaseTools } from "../databases/tools";

type Plugin = DatabasePluginsResult[number];

const LABEL = /^[A-Za-z0-9_]+$/;

export default function DatabasesTab({ server }: { server: ServerDetails }) {
  const { q } = useMachine();
  const linked = useQuery(q.databases(server.id));
  const hosts = useQuery(q.dbHosts());
  const plugins = useQuery(q.dbPlugins(server.id));
  const installed = (plugins.data ?? []).filter((p) => p.installed);
  const list = linked.data ?? [];
  const hostIds = new Set(list.map((d) => d.host));
  const hostsInUse = (hosts.data ?? []).filter((h) => hostIds.has(h.id));

  if (linked.isPending) return <TabSkeleton tab="databases" />;
  if (linked.isError)
    return (
      <div className="p-6">
        <Failed error={linked.error} retry={() => void linked.refetch()} />
      </div>
    );

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-10 p-6">
      {hostsInUse.map((h) => (
        <HostNotice key={h.id} host={h} linkToHost />
      ))}
      {list.length > 0 && <DatabaseStartProblem server={server} />}
      <Section
        title="Databases"
        description="For plugins and mods that keep their data in a database. The server gets each one's details from its next start."
      >
        {list.length > 0 && (
          <ul className="flex flex-col gap-3">
            {list.map((d) => (
              <Linked key={d.id} db={d} server={server} />
            ))}
          </ul>
        )}
        <NewDatabase server={server} linked={list} plugins={installed} />
        <LinkExisting server={server} linked={list} />
      </Section>
      {installed.length > 0 && (
        <Section
          title="Use for a plugin"
          description="Raptr writes the database's address, user and password into the plugin's settings, and keeps them up to date."
        >
          <ul className="divide-y rounded-lg border bg-card">
            {installed.map((p) => (
              // Only the databases of an engine Raptr can set the plugin up for.
              <PluginRow
                key={p.id}
                plugin={p}
                server={server}
                linked={list.filter((d) => p.engines.includes(d.engine))}
              />
            ))}
          </ul>
        </Section>
      )}
    </div>
  );
}

function Linked({ db, server }: { db: Database; server: ServerDetails }) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const link = db.links.find((l) => l.server === server.id);
  const others = db.links.filter((l) => l.server !== server.id);
  const Icon = engineInfo(db.engine).icon;
  const unlink = useAction({
    run: () => raptr.call("database_unlink", { id: db.id, server: server.id }),
    done: (r) => r.message,
    failed: "Couldn't unlink it",
    refresh: [["databases"]],
  });
  return (
    <li className="flex flex-col gap-4 rounded-lg border bg-card p-4">
      <div className="flex flex-wrap items-start gap-3">
        <span className="grid size-9 shrink-0 place-items-center rounded-lg bg-brand-wash text-brand">
          <Icon className="size-4" aria-hidden="true" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="flex flex-wrap items-center gap-2">
            <span className="truncate font-mono text-sm font-medium">{db.name}</span>
            <Badge variant="secondary">{engineInfo(db.engine).name}</Badge>
            {link?.plugins.map((p) => (
              <Badge key={p} variant="ok">
                {pluginName(p)}
              </Badge>
            ))}
          </p>
          <p className="mt-0.5 text-sm text-muted-foreground">
            In{" "}
            <Link
              to="/databases/$host"
              params={{ host: db.host }}
              className="text-foreground underline underline-offset-4"
            >
              {db.host_name}
            </Link>
            {db.size_bytes != null && ` · ${bytes(db.size_bytes)}`}
            {others.length > 0 && ` · also used by ${others.map((l) => l.server_name).join(", ")}`}
          </p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          disabled={unlink.isPending}
          aria-label={`Unlink ${db.name}`}
          onClick={async () => {
            if (
              await confirm({
                title: `Stop using ${db.name}?`,
                description: `${server.name} no longer gets its details from its next start${link?.plugins.length ? `, so ${link.plugins.map(pluginName).join(" and ")} can't reach it` : ""}. The database and its data stay.`,
                confirm: "Unlink",
              })
            )
              unlink.mutate();
          }}
        >
          <Unlink data-icon="inline-start" /> Unlink
        </Button>
      </div>
      <Connection db={db} server={server.id} />
      <DatabaseTools db={db} />
    </li>
  );
}

/** "luckperms" → "LuckPerms", for the plugins Raptr knows. */
function pluginName(id: string): string {
  return (
    (
      {
        luckperms: "LuckPerms",
        coreprotect: "CoreProtect",
        litebans: "LiteBans",
        advancedban: "AdvancedBan",
        cmi: "CMI",
      } as Record<string, string>
    )[id] ?? id.charAt(0).toUpperCase() + id.slice(1)
  );
}

/** A sensible name for a new database: the first installed plugin without one, else "data". */
function defaultLabel(linked: Database[], plugins: Plugin[], server: string): string {
  const taken = new Set(
    linked.flatMap((d) => d.links.filter((l) => l.server === server).map((l) => l.label)),
  );
  const wanting = plugins.find((p) => !p.database && !taken.has(p.id));
  if (wanting) return wanting.id;
  if (!taken.has("data")) return "data";
  for (let n = 2; ; n++) if (!taken.has(`data${n}`)) return `data${n}`;
}

function NewDatabase({
  server,
  linked,
  plugins,
}: {
  server: ServerDetails;
  linked: Database[];
  plugins: Plugin[];
}) {
  const { raptr } = useMachine();
  // null until edited: follows the default as the plugins load.
  const [typed, setTyped] = useState<string | null>(null);
  const [engine, setEngine] = useState<Engine>("mariadb");
  const label = typed ?? defaultLabel(linked, plugins, server.id);
  const create = useAction({
    run: (name: string) =>
      raptr.call("database_create", { label: name, server: server.id, engine }),
    done: (r) => (r ? `Made ${r.name}. ${server.name} gets it from its next start.` : "Made it"),
    failed: "Couldn't make it",
    refresh: [["databases"], ["db-hosts"]],
    onDone: () => setTyped(null),
  });
  const valid = LABEL.test(label);
  function submit(e: FormEvent) {
    e.preventDefault();
    if (valid) create.mutate(label.toLowerCase());
  }
  return (
    <form
      onSubmit={submit}
      className="flex flex-col gap-2 rounded-lg border border-dashed p-4 sm:flex-row sm:items-center"
    >
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">New database</p>
        <p className="text-xs text-muted-foreground">
          {valid ? (
            <>
              It's called <span className="font-mono">{`${server.id}_${label.toLowerCase()}`}</span>
              , with its own user and password.{" "}
              {engine === "valkey"
                ? "Raptr gives it a small Valkey host of its own."
                : `Raptr sets up ${engineInfo(engine).name} the first time.`}
            </>
          ) : (
            "Use letters, digits and _."
          )}
        </p>
      </div>
      <Select
        aria-label="Engine"
        value={engine}
        onChange={(e) => setEngine(e.target.value as Engine)}
        className="sm:w-36"
      >
        {ENGINES.map((e) => (
          <option key={e.id} value={e.id}>
            {e.name}
          </option>
        ))}
      </Select>
      <Input
        aria-label="New database's name"
        value={label}
        maxLength={32}
        aria-invalid={!valid}
        onChange={(e) => setTyped(e.target.value)}
        className="font-mono sm:w-44"
      />
      <Button type="submit" disabled={!valid || create.isPending}>
        <Plus data-icon="inline-start" /> {create.isPending ? "Making it…" : "New database"}
      </Button>
    </form>
  );
}

function LinkExisting({ server, linked }: { server: ServerDetails; linked: Database[] }) {
  const { raptr, q } = useMachine();
  const all = useQuery(q.databases());
  const [open, setOpen] = useState(false);
  const [picked, setPicked] = useState("");
  const [label, setLabel] = useState("");
  const mine = new Set(linked.map((d) => d.id));
  const free = (all.data ?? []).filter((d) => !mine.has(d.id));
  const chosen = free.find((d) => d.id === picked) ?? free[0];
  const link = useAction({
    run: () =>
      raptr.call("database_link", {
        id: chosen?.id ?? "",
        server: server.id,
        label: label.trim() || null,
      }),
    done: (r) => r.message,
    failed: "Couldn't link it",
    refresh: [["databases"]],
    onDone: () => {
      setOpen(false);
      setLabel("");
      setPicked("");
    },
  });
  if (free.length === 0) return null;
  if (!open)
    return (
      <div>
        <Button variant="outline" size="sm" onClick={() => setOpen(true)}>
          <Link2 data-icon="inline-start" /> Link an existing one
        </Button>
      </div>
    );
  function submit(e: FormEvent) {
    e.preventDefault();
    if (chosen) link.mutate();
  }
  return (
    <form onSubmit={submit} className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <p className="text-sm font-medium">Link an existing one</p>
      <p className="text-xs text-muted-foreground">
        Servers can share one, like a network sharing LuckPerms' data.
      </p>
      <div className="flex flex-col gap-2 sm:flex-row">
        <Select
          aria-label="Database"
          value={chosen?.id ?? ""}
          onChange={(e) => setPicked(e.target.value)}
          className="sm:max-w-72"
        >
          {free.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name} · {engineInfo(d.engine).name}
              {d.links.length ? ` (${d.links.map((l) => l.server_name).join(", ")})` : ""}
            </option>
          ))}
        </Select>
        <Input
          aria-label="Its name on this server"
          placeholder={chosen?.links[0]?.label ?? chosen?.name ?? "Name"}
          value={label}
          maxLength={32}
          onChange={(e) => setLabel(e.target.value)}
          className="font-mono sm:w-44"
        />
        <div className="flex gap-2">
          <Button type="submit" disabled={!chosen || link.isPending}>
            Link
          </Button>
          <Button type="button" variant="ghost" onClick={() => setOpen(false)}>
            Cancel
          </Button>
        </div>
      </div>
    </form>
  );
}

function PluginRow({
  plugin: p,
  server,
  linked,
}: {
  plugin: Plugin;
  server: ServerDetails;
  linked: Database[];
}) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const labelOf = (d: Database) => d.links.find((l) => l.server === server.id)?.label;
  const fallback = linked.find((d) => labelOf(d) === p.id) ?? linked[0];
  const [picked, setPicked] = useState<string | null>(null);
  const target = linked.find((d) => d.id === picked) ?? fallback;
  const current = linked.find((d) => d.id === p.database);
  const use = useAction({
    run: (id: string) =>
      raptr.call("database_use_plugin", {
        id,
        server: server.id,
        plugin: p.id,
        // Its data stays in its own files: the dialog said so.
        start_empty: p.has_local_data && !p.can_move_data,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: `Couldn't switch ${p.name}`,
    refresh: [["databases"]],
  });
  const note = !p.has_local_data
    ? null
    : p.can_move_data
      ? "Raptr moves its data across (the server restarts)."
      : "It has data in its own files, which stay there: it starts empty in the database.";
  const leftBehind = p.has_local_data && !p.can_move_data;
  return (
    <li className="flex flex-wrap items-center gap-3 px-4 py-3">
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{p.name}</p>
        <p className="text-xs text-muted-foreground">
          {p.database ? (
            <>
              Uses <span className="font-mono">{current?.name ?? p.database}</span>
            </>
          ) : (
            "Uses its own files"
          )}
          {note && <span className="block text-warn-text">{note}</span>}
          {leftBehind && p.notes && (
            <a
              href={p.notes}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-1 underline underline-offset-2 hover:text-foreground"
            >
              How to move it with {p.name}'s own tools
              <ExternalLink className="size-3" />
            </a>
          )}
        </p>
      </div>
      {linked.length === 0 ? (
        <span className="text-xs text-muted-foreground">
          Works with {enginesList(p.engines)} databases. Make one above first.
        </span>
      ) : (
        <div className="flex items-center gap-2">
          {linked.length > 1 && (
            <Select
              aria-label={`Database for ${p.name}`}
              value={target?.id ?? ""}
              onChange={(e) => setPicked(e.target.value)}
              className="w-auto"
            >
              {linked.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name}
                </option>
              ))}
            </Select>
          )}
          <Button
            variant="outline"
            size="sm"
            disabled={!target || use.isPending || target.id === p.database}
            onClick={async () => {
              if (!target) return;
              if (
                await confirm({
                  title: `Use ${target.name} for ${p.name}?`,
                  description:
                    `Raptr writes its address, user and password into ${p.name}'s settings${
                      p.has_local_data
                        ? p.can_move_data
                          ? ", moves its data across and restarts the server"
                          : `. Its data in its own files stays there, so ${p.name} starts empty in the database`
                        : ""
                    }. ${p.has_local_data && p.can_move_data ? "" : "It's used from the server's next start."}`.trim(),
                  confirm: `Use for ${p.name}`,
                })
              )
                use.mutate(target.id);
            }}
          >
            {target && target.id === p.database
              ? "In use"
              : `Use ${linked.length > 1 ? "it" : target?.name}`}
          </Button>
        </div>
      )}
    </li>
  );
}

/** The server didn't start because a database didn't: try again, or start without them. */
function DatabaseStartProblem({ server }: { server: ServerDetails }) {
  const { raptr } = useMachine();
  const start = useAction({
    run: (without: boolean) =>
      raptr.call(without ? "start_without_databases" : "start", { id: server.id }),
    failed: "Couldn't start it",
    refresh: [["server", server.id]],
  });
  const stopped = server.state === "stopped" || server.state === "crashed";
  if (!stopped || !server.last_error || !/database/i.test(server.last_error)) return null;
  return (
    <div role="alert" className="rounded-lg border border-warn/40 bg-card p-4 text-sm">
      <p className="font-medium">It didn't start because of a database</p>
      <p className="mt-1 text-pretty text-muted-foreground">{server.last_error}</p>
      <div className="mt-3 flex gap-2">
        <Button size="sm" disabled={start.isPending} onClick={() => start.mutate(false)}>
          Try again
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={start.isPending}
          onClick={() => start.mutate(true)}
        >
          Start without them
        </Button>
      </div>
    </div>
  );
}
