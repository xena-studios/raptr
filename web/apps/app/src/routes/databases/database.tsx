// One database's page: browsing it (tables, SQL and running queries for MariaDB, MySQL and
// PostgreSQL; keys for Valkey; collections, documents and read-only finds for MongoDB),
// as its own user or its read-only user, and that read-only user.
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";
import { useState } from "react";
import { Empty, Failed, Loading } from "@/components/empty";
import { ScreenHeader, Section } from "@/components/page";
import { Switch } from "@/components/ui/switch";
import { bytes } from "@/lib/format";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { RunningQueries, SqlEditor, TablesBrowser, TabRow } from "./browse";
import { DocumentsBrowser } from "./documents";
import { KeysBrowser } from "./keys";
import { ReaderSection, readerQuery } from "./reader";
import { type Database, engineInfo, HostBadge, HostNotice } from "./shared";

export function DatabasePage() {
  const { q } = useMachine();
  const { host, database } = useParams({ strict: false }) as { host: string; database: string };
  const all = useQuery(q.databases());
  const hosts = useQuery(q.dbHosts());
  const db = all.data?.find((d) => d.id === `${host}/${database}`);
  const h = hosts.data?.find((x) => x.id === host);
  if (all.isPending || hosts.isPending)
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (all.isError)
    return (
      <div className="p-8">
        <Failed error={all.error} retry={() => void all.refetch()} />
      </div>
    );
  if (!db)
    return (
      <div className="p-8">
        <Empty title="No such database">
          It may have been deleted. <Link to="/databases">See them all</Link>.
        </Empty>
      </div>
    );
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title={
          <span className="flex items-center gap-2">
            <span className="font-mono">{db.name}</span> {h && <HostBadge state={h.state} />}
          </span>
        }
      >
        <Link to="/databases" className="underline-offset-4 hover:underline">
          Databases
        </Link>{" "}
        ·{" "}
        <Link
          to="/databases/$host"
          params={{ host: db.host }}
          className="underline-offset-4 hover:underline"
        >
          {db.host_name}
        </Link>{" "}
        · {engineInfo(db.engine).name}
        {db.size_bytes != null && ` · ${bytes(db.size_bytes)}`}
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-6xl flex-col gap-10 px-6 pt-6 pb-12 max-md:px-4">
          {h && <HostNotice host={h} linkToHost />}
          <Browse db={db} />
          <Section
            title="Read-only user"
            description="A second user for this database that can read it and change nothing."
          >
            <ReaderSection db={db} />
          </Section>
        </div>
      </div>
    </div>
  );
}

type SqlTab = "tables" | "sql" | "queries";

function Browse({ db }: { db: Database }) {
  const machine = useMachine();
  const reader = useQuery(readerQuery(machine, db.id));
  const [asReader, setAsReader] = useState(false);
  const [tab, setTab] = useState<SqlTab>("tables");
  const reading = asReader && reader.data != null;
  return (
    <Section
      title="Browse"
      description={
        db.engine === "valkey"
          ? "Its keys and their values. It starts its host if it isn't running."
          : db.engine === "mongodb"
            ? "Its collections and documents, and finds that only read. Documents are edited one at a time, by their _id. It starts its host if it isn't running."
            : "Its tables and rows, and SQL. Rows are edited by their primary key. It starts its host if it isn't running."
      }
      actions={
        reader.data && (
          // biome-ignore lint/a11y/noLabelWithoutControl: the switch inside is the control
          <label className="flex cursor-pointer items-center gap-2 text-sm">
            <Switch checked={asReader} onCheckedChange={(on) => setAsReader(on)} />
            As the read-only user
          </label>
        )
      }
    >
      {db.engine === "valkey" ? (
        <KeysBrowser db={db} asReader={reading} />
      ) : db.engine === "mongodb" ? (
        <DocumentsBrowser db={db} asReader={reading} />
      ) : (
        <div className="flex flex-col gap-4">
          <TabRow
            label="Browse"
            tab={tab}
            onChange={setTab}
            tabs={[
              ["tables", "Tables"],
              ["sql", "SQL"],
              ["queries", "Running queries"],
            ]}
          />
          <div role="tabpanel">
            {tab === "tables" && <TablesBrowser db={db} asReader={reading} />}
            {tab === "sql" && <SqlEditor db={db} asReader={reading} />}
            {tab === "queries" && <RunningQueries db={db} />}
          </div>
        </div>
      )}
    </Section>
  );
}
