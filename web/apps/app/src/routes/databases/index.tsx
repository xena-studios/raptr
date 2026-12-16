// The Databases page: the database hosts Raptr runs (MariaDB, MySQL, PostgreSQL, Valkey or
// MongoDB, each in a container), each with its state, port on this computer, memory,
// databases and size, to start, stop or delete, and "New database host" for those who want
// more than one. Most people never need this page: a server's Databases tab makes the first
// host by itself.
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, Database as DatabaseIcon, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field, Select } from "@/components/form";
import { ScreenHeader } from "@/components/page";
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
import { bytes, megabytes } from "@/lib/format";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import {
  type DbHost,
  ENGINES,
  type Engine,
  engineInfo,
  engineLine,
  HostBadge,
  HostNotice,
  HostPower,
} from "./shared";

export function DatabasesPage() {
  const { q } = useMachine();
  const hosts = useQuery(q.dbHosts());
  const [adding, setAdding] = useState(false);
  const list = hosts.data ?? [];
  const count = list.reduce((n, h) => n + h.databases, 0);
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title="Databases"
        actions={
          <Button variant="outline" onClick={() => setAdding(true)}>
            <Plus data-icon="inline-start" /> New database host
          </Button>
        }
      >
        {hosts.isSuccess
          ? `${list.length} ${list.length === 1 ? "host" : "hosts"} · ${count} ${count === 1 ? "database" : "databases"}`
          : // One line until the count is known, so the header doesn't change height.
            "\u00a0"}
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-5xl flex-col gap-4 px-6 pt-6 pb-12 max-md:px-4">
          {hosts.isPending ? (
            <Loading />
          ) : hosts.isError ? (
            <Failed error={hosts.error} retry={() => void hosts.refetch()} />
          ) : list.length === 0 ? (
            <Empty icon={DatabaseIcon} title="No databases yet">
              Make one from a server's Databases tab: Raptr sets up MariaDB the first time. It runs
              only on this computer, and starts and stops with the servers using it.
            </Empty>
          ) : (
            <ul className="flex flex-col gap-3">
              {list.map((h) => (
                <HostCard key={h.id} host={h} />
              ))}
            </ul>
          )}
        </div>
      </div>
      <NewHostDialog open={adding} onClose={() => setAdding(false)} />
    </div>
  );
}

function HostCard({ host: h }: { host: DbHost }) {
  const del = useDeleteHost(h);
  const Icon = engineInfo(h.engine).icon;
  return (
    <li className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <div className="flex flex-wrap items-center gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-lg bg-brand-wash text-brand">
          <Icon className="size-5" aria-hidden="true" />
        </span>
        <Link
          to="/databases/$host"
          params={{ host: h.id }}
          className="group min-w-0 flex-[1_1_14rem] rounded-md focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
        >
          <span className="flex items-center gap-2">
            <span className="truncate font-medium group-hover:underline group-hover:underline-offset-4">
              {h.name}
            </span>
            <HostBadge state={h.state} />
            <ChevronRight className="size-4 text-muted-foreground" aria-hidden="true" />
          </span>
          <span className="mt-0.5 block truncate text-sm text-muted-foreground">
            {engineLine(h)} · port {h.port} on this computer · {megabytes(h.memory_mb)} memory
          </span>
          <span className="block truncate text-sm text-muted-foreground">
            {h.databases} {h.databases === 1 ? "database" : "databases"}
            {h.size_bytes != null && ` · ${bytes(h.size_bytes)}`}
            {h.keep_running ? " · keeps running" : " · runs with its servers"}
            {h.reach === "lan" && " · open to the local network"}
            {h.reach === "internet" && " · open to the internet"}
          </span>
        </Link>
        <div className="flex shrink-0 items-center gap-1.5 max-sm:w-full max-sm:pl-[3.25rem]">
          <HostPower host={h} />
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={`Delete ${h.name}`}
            disabled={del.isPending}
            onClick={() => void del.ask()}
          >
            <Trash2 />
          </Button>
        </div>
      </div>
      <HostNotice host={h} linkToHost />
    </li>
  );
}

/** Delete a host, after asking (and saying a final backup is kept). */
export function useDeleteHost(h: DbHost, onDone?: () => void) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const del = useAction({
    run: () => raptr.call("db_host_delete", { id: h.id, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't delete it",
    refresh: [["db-hosts"], ["databases"]],
    onDone,
  });
  return {
    isPending: del.isPending,
    ask: async () => {
      if (
        await confirm({
          title: `Delete ${h.name}?`,
          description: `${
            h.databases
              ? `Its ${h.databases === 1 ? "database" : `${h.databases} databases`} go with it, and servers using them lose them. `
              : ""
          }A final backup is kept for 30 days.`,
          confirm: "Delete",
          destructive: true,
          ...(h.databases ? { typeToConfirm: h.name } : {}),
        })
      )
        del.mutate();
    },
  };
}

function NewHostDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { raptr } = useMachine();
  const [name, setName] = useState("");
  const [engine, setEngine] = useState<Engine>("mariadb");
  const [memory, setMemory] = useState(512);
  const info = engineInfo(engine);
  const create = useAction({
    run: () =>
      raptr.call("db_host_create", { name: name.trim() || null, engine, memory_mb: memory }),
    done: (r) => (r ? `Made ${r.name}` : "Made it"),
    failed: "Couldn't make it",
    refresh: [["db-hosts"]],
    onDone: () => {
      setName("");
      onClose();
    },
  });
  function submit(e: FormEvent) {
    e.preventDefault();
    create.mutate();
  }
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>New database host</DialogTitle>
            <DialogDescription>
              A database server of its own, in a container, reachable only from this computer and
              the servers you link. You rarely need more than one of each.
            </DialogDescription>
          </DialogHeader>
          <Field
            label="Engine"
            htmlFor="db-host-engine"
            help={
              engine === "valkey"
                ? `${info.name}: ${info.for}. A Valkey host holds one database.`
                : `${info.name}: ${info.for}.`
            }
          >
            <Select
              id="db-host-engine"
              value={engine}
              onChange={(e) => {
                const next = e.target.value as Engine;
                setEngine(next);
                setMemory(engineInfo(next).memory);
              }}
            >
              {ENGINES.map((e) => (
                <option key={e.id} value={e.id}>
                  {e.name}
                </option>
              ))}
            </Select>
          </Field>
          <Field label="Name" htmlFor="db-host-name" help="Optional.">
            <Input
              id="db-host-name"
              placeholder={info.name}
              value={name}
              maxLength={40}
              onChange={(e) => setName(e.target.value)}
            />
          </Field>
          <Field label="Memory" htmlFor="db-host-memory">
            <Select
              id="db-host-memory"
              value={memory}
              onChange={(e) => setMemory(Number(e.target.value))}
            >
              {info.memoryChoices.map((m) => (
                <option key={m} value={m}>
                  {megabytes(m)}
                  {m === info.memory ? " (enough for most)" : ""}
                </option>
              ))}
            </Select>
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={create.isPending}>
              {create.isPending ? "Making it…" : "Make it"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
