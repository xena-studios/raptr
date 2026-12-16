// What the Databases page, a host's page and a server's Databases tab share: a host's
// state, the notice when it can't run, how to connect to a database (with copy buttons),
// its password (shown on asking, and a new one) and the power buttons.
import type { DatabasesListResult, DbHostsListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  Box,
  Copy,
  Database as DatabaseIcon,
  Eye,
  EyeOff,
  FileBraces,
  KeyRound,
  type LucideIcon,
  Play,
  RotateCcw,
  RotateCw,
  Square,
  TriangleAlert,
} from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";
import { ago } from "@/lib/format";
import { copyText } from "@/lib/hooks";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { openSettings } from "@/lib/settings-modal";
import { useAction } from "@/lib/use-action";

export type DbHost = DbHostsListResult[number];
export type Database = DatabasesListResult[number];
export type HostState = DbHost["state"];
export type Engine = DbHost["engine"];

interface EngineInfo {
  name: string;
  /** A short line on what it's for, in pickers. */
  for: string;
  memory: number;
  memoryChoices: number[];
  /** Its picture in lists: a database, or MongoDB's documents. */
  icon: LucideIcon;
  /** It has documents in collections, not tables (MongoDB). */
  documents?: boolean;
}

const ENGINE_INFO: Record<Engine, EngineInfo> = {
  mariadb: {
    name: "MariaDB",
    for: "what most plugins want (MySQL-compatible)",
    memory: 512,
    memoryChoices: [256, 512, 1024, 2048, 4096],
    icon: DatabaseIcon,
  },
  mysql: {
    name: "MySQL",
    for: "for plugins and apps that need MySQL itself",
    memory: 512,
    memoryChoices: [256, 512, 1024, 2048, 4096],
    icon: DatabaseIcon,
  },
  postgres: {
    name: "PostgreSQL",
    for: "for apps, bots and plugins that ask for it",
    memory: 512,
    memoryChoices: [256, 512, 1024, 2048, 4096],
    icon: DatabaseIcon,
  },
  valkey: {
    name: "Valkey",
    for: "Redis-compatible, for caches and messaging between servers",
    memory: 128,
    memoryChoices: [64, 128, 256, 512, 1024],
    icon: DatabaseIcon,
  },
  mongodb: {
    name: "MongoDB",
    for: "documents instead of tables, for apps, bots and plugins that ask for it",
    memory: 512,
    memoryChoices: [256, 512, 1024, 2048, 4096],
    icon: FileBraces,
    documents: true,
  },
};

/** The engines, in the order they're offered: MariaDB first (what plugins want). */
export const ENGINES = (["mariadb", "mysql", "postgres", "valkey", "mongodb"] as const).map(
  (id) => ({
    id,
    ...ENGINE_INFO[id],
  }),
);

export function engineInfo(id: Engine): EngineInfo {
  return ENGINE_INFO[id];
}

/** "MariaDB, MySQL or PostgreSQL": a few engines, like the ones a plugin works with. */
export function enginesList(engines: Engine[]): string {
  const names = engines.map((e) => engineInfo(e).name);
  return names.length > 1 ? `${names.slice(0, -1).join(", ")} or ${names.at(-1)}` : names.join("");
}

export const hostStateLabel: Record<HostState, string> = {
  stopped: "Stopped",
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  failed: "Failed",
  data_gone: "Data gone",
  no_engine: "No container engine",
};

const tone: Record<HostState, "ok" | "warn" | "danger" | "idle"> = {
  stopped: "idle",
  starting: "warn",
  running: "ok",
  stopping: "warn",
  failed: "danger",
  data_gone: "danger",
  no_engine: "warn",
};

const dotClass = {
  ok: "bg-ok",
  warn: "bg-warn",
  danger: "bg-danger",
  idle: "bg-muted-foreground/50",
};

export function HostDot({ state, className }: { state: HostState; className?: string }) {
  const t = tone[state];
  return (
    <span
      aria-hidden="true"
      className={cn(
        "inline-block size-2 shrink-0 rounded-full",
        dotClass[t],
        (state === "starting" || state === "stopping") && "animate-pulse",
        className,
      )}
    />
  );
}

/** The host's state spelled out like a server's: `[ RUNNING ]` in its colour. */
export function HostBadge({ state }: { state: HostState }) {
  const t = tone[state];
  return (
    <span className={cn("chip inline-flex items-center", chipText[t])}>
      {t === "warn" && <HostDot state={state} className="mr-1.5 size-1.5" />}
      {hostStateLabel[state]}
    </span>
  );
}

const chipText = {
  ok: "text-ok-text",
  warn: "text-warn-text",
  danger: "text-danger-text",
  idle: "text-muted-foreground",
};

/** "MariaDB 11.4". */
export function engineLine(h: Pick<DbHost, "engine" | "version">): string {
  return `${engineInfo(h.engine).name} ${h.version}`;
}

/** Start, Stop and Restart for a host, as fits its state. */
export function HostPower({ host, size = "sm" }: { host: DbHost; size?: "sm" | "default" }) {
  const { raptr } = useMachine();
  const power = useAction({
    run: (action: "start" | "stop" | "restart") =>
      raptr.call("db_host_power", { id: host.id, action }),
    done: (r) => r.message,
    failed: "That didn't work",
    refresh: [["db-hosts"]],
  });
  const up = host.state === "running";
  const startable = host.state === "stopped" || host.state === "failed";
  return (
    <>
      {startable && (
        <Button
          variant="outline"
          size={size}
          disabled={power.isPending}
          onClick={() => power.mutate("start")}
          aria-label={`Start ${host.name}`}
        >
          <Play data-icon="inline-start" /> Start
        </Button>
      )}
      {up && (
        <>
          <Button
            variant="outline"
            size={size}
            disabled={power.isPending}
            onClick={() => power.mutate("restart")}
            aria-label={`Restart ${host.name}`}
          >
            <RotateCw data-icon="inline-start" /> Restart
          </Button>
          <Button
            variant="outline"
            size={size}
            disabled={power.isPending}
            onClick={() => power.mutate("stop")}
            aria-label={`Stop ${host.name}`}
          >
            <Square data-icon="inline-start" /> Stop
          </Button>
        </>
      )}
    </>
  );
}

/** Why a host can't run, and the way out: a container engine, or its newest backup. */
export function HostNotice({ host, linkToHost = false }: { host: DbHost; linkToHost?: boolean }) {
  const { raptr, q } = useMachine();
  const { confirm } = useConfirm();
  const backups = useQuery({ ...q.dbBackups(host.id), enabled: host.state === "data_gone" });
  const restore = useAction({
    run: (backup: string) => raptr.call("db_host_restore", { id: host.id, backup, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't restore it",
    refresh: [["db-hosts"], ["databases"]],
  });
  const keep = useAction({
    run: () => raptr.call("db_host_keep_data", { id: host.id }),
    done: (r) => r.message,
    failed: "Couldn't use the data that's there",
    refresh: [["db-hosts"], ["databases"]],
  });
  if (host.state !== "data_gone" && host.state !== "no_engine" && host.state !== "failed")
    return null;
  const newest = backups.data?.[0];
  const where = linkToHost ? (
    <Link
      to="/databases/$host"
      params={{ host: host.id }}
      className="font-medium underline underline-offset-4"
    >
      {host.name}
    </Link>
  ) : (
    host.name
  );
  return (
    <div
      role="alert"
      className={cn(
        "flex flex-wrap items-start gap-3 rounded-lg border p-4 text-sm",
        host.state === "no_engine"
          ? "border-warn/40 bg-warn-wash"
          : "border-danger/40 bg-danger-wash",
      )}
    >
      {host.state === "no_engine" ? (
        <Box className="mt-0.5 size-4 shrink-0 text-warn-text" aria-hidden="true" />
      ) : (
        <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger-text" aria-hidden="true" />
      )}
      <div className="min-w-0 flex-1">
        {host.state === "no_engine" && (
          <>
            <p className="font-medium">Databases need a container engine</p>
            <p className="mt-0.5 text-pretty text-muted-foreground">
              {where} runs in a container. Start Docker or Podman, or pick one in Settings →
              Containers.
            </p>
          </>
        )}
        {host.state === "data_gone" && (
          <>
            <p className="font-medium text-danger-text">Its data is gone</p>
            <p className="mt-0.5 text-pretty text-muted-foreground">
              The container engine was reset or switched, so {where} starts empty. If you switched
              back to the engine it was made in, use the data that's there.{" "}
              {newest
                ? `Its newest backup is from ${ago(newest.created)}.`
                : backups.isPending
                  ? ""
                  : "There's no backup to restore."}
            </p>
          </>
        )}
        {host.state === "failed" && (
          <>
            <p className="font-medium text-danger-text">{where} didn't start</p>
            <p className="mt-0.5 text-pretty text-muted-foreground selectable">
              {host.last_error ?? "It stopped by itself. Its logs may say why."}
            </p>
          </>
        )}
      </div>
      {host.state === "no_engine" && (
        <Button variant="outline" size="sm" onClick={() => openSettings("containers")}>
          Settings → Containers
        </Button>
      )}
      {host.state === "data_gone" && newest && (
        <Button
          size="sm"
          disabled={restore.isPending}
          onClick={async () => {
            if (
              await confirm({
                title: "Restore the newest backup?",
                description: `${host.name}'s databases come back as they were ${ago(newest.created)}.`,
                confirm: "Restore",
              })
            )
              restore.mutate(newest.name);
          }}
        >
          <RotateCcw data-icon="inline-start" /> Restore newest backup
        </Button>
      )}
      {host.state === "data_gone" && (
        <Button size="sm" variant="outline" disabled={keep.isPending} onClick={() => keep.mutate()}>
          Use the data that's there
        </Button>
      )}
    </div>
  );
}

/** A value to copy: its label above, the value in mono with a copy button. */
export function CopyFact({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <dt className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="mt-0.5 flex min-w-0 items-center gap-1">
        <span className="truncate font-mono text-sm selectable">{value}</span>
        <Button
          variant="ghost"
          size="icon-xs"
          aria-label={`Copy the ${label.toLowerCase()}`}
          onClick={() => void copyText(value, `Copied the ${label.toLowerCase()}`)}
        >
          <Copy />
        </Button>
      </dd>
    </div>
  );
}

/** How to reach a database (from this computer, or as a server does), its password, and
 *  the variables the server gets. */
export function Connection({ db, server }: { db: Database; server?: string }) {
  const { q } = useMachine();
  const conn = useQuery(q.dbConnection(db.id, server ?? null));
  if (conn.isPending) return <Loading />;
  if (conn.isError) return <Failed error={conn.error} retry={() => void conn.refetch()} />;
  const c = conn.data;
  return (
    <div className="flex flex-col gap-4">
      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-4">
        <CopyFact label="Host" value={c.host} />
        <CopyFact label="Port" value={String(c.port)} />
        {/* Valkey has one keyspace: no database to name. */}
        {db.engine !== "valkey" && <CopyFact label="Database" value={c.database} />}
        <CopyFact label="User" value={c.user} />
      </dl>
      <Password db={db} />
      {server && c.variables.length > 0 && (
        <div>
          <p className="text-xs text-muted-foreground">
            The server gets these at each start, for its startup command and config files:
          </p>
          <ul className="mt-1.5 flex flex-wrap gap-1.5" aria-label="Its variables">
            {c.variables.map((v) => (
              <li key={v}>
                <button
                  type="button"
                  title="Copy"
                  aria-label={`Copy ${v}`}
                  onClick={() => void copyText(v, `Copied ${v}`)}
                  className="rounded-md border bg-muted/40 px-1.5 py-0.5 font-mono text-xs hover:bg-muted"
                >
                  {v}
                </button>
              </li>
            ))}
          </ul>
        </div>
      )}
    </div>
  );
}

/** The password: hidden until asked for, then shown with Copy and Hide; and New password. */
export function Password({ db }: { db: Database }) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const [shown, setShown] = useState<string | null>(null);
  const reveal = useAction({
    run: () => raptr.call("database_password", { id: db.id, confirm: true }),
    failed: "Couldn't show the password",
    onDone: (r) => setShown(r.password),
  });
  const rotate = useAction({
    run: () => raptr.call("database_password_rotate", { id: db.id }),
    done: (r) => r.message,
    failed: "Couldn't change the password",
    refresh: [["databases"]],
    onDone: () => setShown(null),
  });
  return (
    <div className="flex flex-wrap items-center gap-2">
      <span className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        Password
      </span>
      {shown ? (
        <>
          <code className="rounded-md border bg-muted/40 px-1.5 py-0.5 font-mono text-sm selectable">
            {shown}
          </code>
          <Button
            variant="ghost"
            size="icon-xs"
            aria-label="Copy the password"
            onClick={() => void copyText(shown, "Copied the password")}
          >
            <Copy />
          </Button>
          <Button variant="ghost" size="sm" onClick={() => setShown(null)}>
            <EyeOff data-icon="inline-start" /> Hide
          </Button>
        </>
      ) : (
        <Button
          variant="outline"
          size="sm"
          disabled={reveal.isPending}
          onClick={() => reveal.mutate()}
        >
          <Eye data-icon="inline-start" /> Show password
        </Button>
      )}
      <Button
        variant="ghost"
        size="sm"
        disabled={rotate.isPending}
        onClick={async () => {
          if (
            await confirm({
              title: `Give ${db.name} a new password?`,
              description:
                "Servers using it get the new one at their next start, and plugin settings Raptr wrote are updated. Anything else using the old one stops connecting.",
              confirm: "New password",
            })
          )
            rotate.mutate();
        }}
      >
        <KeyRound data-icon="inline-start" /> New password
      </Button>
    </div>
  );
}
