// A database's read-only user, for a dashboard, a report or browsing without risk: added
// on asking, with how to connect as it, its password (shown on asking), a new password
// and removing it.
import { useQuery } from "@tanstack/react-query";
import { Copy, Eye, EyeOff, KeyRound, Trash2, UserPlus } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Button } from "@/components/ui/button";
import { copyText } from "@/lib/hooks";
import { type Machine, useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { CopyFact, type Database } from "./shared";

export const readerQuery = (machine: Machine, id: string) => ({
  queryKey: ["databases", id, "reader"],
  queryFn: () => machine.raptr.call("database_reader", { id }),
});

const READS: Record<Database["engine"], string> = {
  mariadb: "It can read every table of this database (SELECT, SHOW VIEW) and nothing else.",
  mysql: "It can read every table of this database (SELECT, SHOW VIEW) and nothing else.",
  postgres:
    "It can connect to this database and read its tables, including ones made later, and nothing else.",
  valkey: "It can run Valkey's read commands on every key, and nothing that changes them.",
  mongodb: "It can read every collection of this database and nothing else.",
};

export function ReaderSection({ db }: { db: Database }) {
  const machine = useMachine();
  const { raptr } = machine;
  const { confirm } = useConfirm();
  const reader = useQuery(readerQuery(machine, db.id));
  const [shown, setShown] = useState<string | null>(null);
  const refresh = [["databases", db.id, "reader"]];
  const add = useAction({
    run: () => raptr.call("database_reader_add", { id: db.id }),
    done: (r) => `Added ${r.user}`,
    failed: "Couldn't add it",
    refresh,
  });
  const reveal = useAction({
    run: () => raptr.call("database_reader_password", { id: db.id, confirm: true }),
    failed: "Couldn't show the password",
    onDone: (r) => setShown(r.password),
  });
  const rotate = useAction({
    run: () => raptr.call("database_reader_rotate", { id: db.id }),
    done: (r) => r.message,
    failed: "Couldn't change the password",
    refresh,
    onDone: () => setShown(null),
  });
  const remove = useAction({
    run: () => raptr.call("database_reader_remove", { id: db.id, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't remove it",
    refresh,
    onDone: () => setShown(null),
  });
  if (reader.isPending) return <Loading />;
  if (reader.isError) return <Failed error={reader.error} retry={() => void reader.refetch()} />;
  const r = reader.data;
  if (!r)
    return (
      <div className="flex flex-wrap items-center gap-3">
        <p className="min-w-0 flex-1 text-sm text-pretty text-muted-foreground">
          For a dashboard, a report or a bot that only reads. {READS[db.engine]}
        </p>
        <Button variant="outline" disabled={add.isPending} onClick={() => add.mutate()}>
          <UserPlus data-icon="inline-start" /> Add read-only user
        </Button>
      </div>
    );
  return (
    <div className="flex flex-col gap-4 rounded-lg border bg-card p-4">
      <p className="text-sm text-pretty text-muted-foreground">{READS[db.engine]}</p>
      <dl className="grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-4">
        <CopyFact label="Host" value={r.host} />
        <CopyFact label="Port" value={String(r.port)} />
        {db.engine !== "valkey" && <CopyFact label="Database" value={r.database} />}
        <CopyFact label="User" value={r.user} />
      </dl>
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
              aria-label="Copy the read-only user's password"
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
                title: `Give ${r.user} a new password?`,
                description: "Anything signing in with the old one stops connecting.",
                confirm: "New password",
              })
            )
              rotate.mutate();
          }}
        >
          <KeyRound data-icon="inline-start" /> New password
        </Button>
        <Button
          variant="ghost"
          size="sm"
          className="ml-auto"
          disabled={remove.isPending}
          onClick={async () => {
            if (
              await confirm({
                title: `Remove ${r.user}?`,
                description: "Anything signing in as it stops working.",
                confirm: "Remove",
                destructive: true,
              })
            )
              remove.mutate();
          }}
        >
          <Trash2 data-icon="inline-start" /> Remove
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        <span className="font-mono selectable">{r.url}</span>
      </p>
    </div>
  );
}
