// A MariaDB, MySQL or PostgreSQL database's browser: its tables (rows, sorted, filtered and
// paged, edited by primary key; their structure), an SQL editor that's read-only until
// changes are allowed, and the queries its users are running, with Kill. Everything
// runs as the database's own user, or its read-only user when browsing as it.
import type {
  DatabaseQueryResult,
  DatabaseRowsParams,
  DatabaseRowsResult,
  DatabaseTableResult,
  DatabaseTablesResult,
} from "@raptr/protocol";
import { useMutation, useQuery } from "@tanstack/react-query";
import {
  ArrowDown,
  ArrowUp,
  ChevronLeft,
  ChevronRight,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Square,
  Trash2,
} from "lucide-react";
import { type FormEvent, type KeyboardEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field, Select, TextArea } from "@/components/form";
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
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { bytes } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import type { Database } from "./shared";

type Table = DatabaseTablesResult[number];
type Structure = DatabaseTableResult;
type Rows = DatabaseRowsResult;
type Filter = NonNullable<DatabaseRowsParams["filter"]>;
type Cell = string | null;
type Note = Rows["cells"][number];

/** Tabs as the app draws them: underlined, in a row. */
export function TabRow<T extends string>({
  label,
  tabs,
  tab,
  onChange,
}: {
  label: string;
  tabs: readonly (readonly [T, string])[];
  tab: T;
  onChange: (t: T) => void;
}) {
  return (
    <div role="tablist" aria-label={label} className="flex gap-1 border-b">
      {tabs.map(([t, text]) => (
        <button
          key={t}
          type="button"
          role="tab"
          aria-selected={tab === t}
          onClick={() => onChange(t)}
          className={cn(
            "-mb-px border-b-2 px-3 py-2 font-mono text-[0.6875rem] tracking-[0.05em] uppercase transition-colors duration-150 coarse:py-3",
            tab === t
              ? "border-brand text-foreground"
              : "border-transparent text-muted-foreground hover:text-foreground",
          )}
        >
          {text}
        </button>
      ))}
    </div>
  );
}

/** One value in a grid: NULL set apart from text, bytes and cut values marked. */
function CellText({ value, note }: { value: Cell; note?: Note }) {
  if (value === null) return <span className="text-muted-foreground/70 italic">NULL</span>;
  return (
    <span className="flex items-center gap-1">
      <span className="truncate font-mono">{value === "" ? " " : value}</span>
      {note?.binary && (
        <Badge variant="outline" title="Bytes, not text">
          bytes
        </Badge>
      )}
      {note?.cut && (
        <Badge variant="outline" title="Too long to show whole">
          cut
        </Badge>
      )}
    </span>
  );
}

/** Rows in a grid, with each column's header and, when given, an action per row. */
export function Grid({
  columns,
  rows,
  cells,
  header,
  actions,
  label,
}: {
  columns: string[];
  rows: Cell[][];
  cells: Note[];
  header?: (column: string, index: number) => React.ReactNode;
  actions?: (row: Cell[], index: number) => React.ReactNode;
  label: string;
}) {
  const note = (r: number, c: number) => cells.find((n) => n.row === r && n.column === c);
  return (
    <div className="overflow-auto rounded-lg border bg-card">
      <table className="w-full text-sm" aria-label={label}>
        <thead className="sticky top-0 bg-muted/60 text-left text-xs">
          <tr>
            {columns.map((c, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: columns can share a name
              <th key={`${c}-${i}`} scope="col" className="border-b px-3 py-2 font-medium">
                {header ? header(c, i) : <span className="font-mono">{c}</span>}
              </th>
            ))}
            {actions && (
              <th scope="col" className="w-0 border-b px-2 py-2">
                <span className="sr-only">Actions</span>
              </th>
            )}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, r) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: rows have no id of their own
            <tr key={r} className="border-b last:border-0 hover:bg-muted/30">
              {row.map((v, c) => (
                <td
                  // biome-ignore lint/suspicious/noArrayIndexKey: columns can share a name
                  key={c}
                  className="max-w-72 px-3 py-1.5 align-top whitespace-pre selectable"
                  title={v ?? "NULL"}
                >
                  <CellText value={v} note={note(r, c)} />
                </td>
              ))}
              {actions && <td className="px-2 py-1 whitespace-nowrap">{actions(row, r)}</td>}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

// Tables ---------------------------------------------------------------------------

export function TablesBrowser({ db, asReader }: { db: Database; asReader: boolean }) {
  const { raptr } = useMachine();
  const tables = useQuery({
    queryKey: ["db-browse", db.id, "tables", asReader],
    queryFn: () => raptr.call("database_tables", { id: db.id, as_reader: asReader }),
  });
  const [picked, setPicked] = useState<Table | null>(null);
  if (tables.isPending) return <Loading label="Loading its tables" />;
  if (tables.isError) return <Failed error={tables.error} retry={() => void tables.refetch()} />;
  const list = tables.data;
  const chosen =
    list.find((t) => t.name === picked?.name && t.schema === picked?.schema) ?? list[0] ?? null;
  if (!chosen)
    return (
      <p className="text-sm text-muted-foreground">
        No tables yet. They appear when a plugin first connects, or make some with SQL.
      </p>
    );
  return (
    <div className="grid gap-4 lg:grid-cols-[14rem_1fr]">
      <ul aria-label="Tables" className="flex flex-col gap-0.5">
        {list.map((t) => {
          const on = t === chosen;
          return (
            <li key={`${t.schema ?? ""}.${t.name}`}>
              <button
                type="button"
                aria-pressed={on}
                onClick={() => setPicked(t)}
                className={cn(
                  "flex w-full items-baseline gap-2 rounded-md px-2 py-1.5 text-left text-sm",
                  on ? "bg-brand-wash text-foreground" : "text-muted-foreground hover:bg-muted",
                )}
              >
                <span className="min-w-0 flex-1 truncate font-mono">
                  {t.schema ? `${t.schema}.` : ""}
                  {t.name}
                </span>
                <span className="shrink-0 text-xs text-muted-foreground">
                  {t.kind === "view"
                    ? "view"
                    : t.rows_estimate != null
                      ? `~${t.rows_estimate}`
                      : ""}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <TableView
        key={`${chosen.schema ?? ""}.${chosen.name}`}
        db={db}
        table={chosen}
        asReader={asReader}
      />
    </div>
  );
}

function TableView({ db, table, asReader }: { db: Database; table: Table; asReader: boolean }) {
  const [tab, setTab] = useState<"rows" | "structure">("rows");
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex flex-wrap items-baseline gap-2">
        <h3 className="font-mono text-sm font-semibold">{table.name}</h3>
        <span className="text-xs text-muted-foreground">
          {table.kind === "view" ? "View" : "Table"}
          {table.size_bytes != null && ` · ${bytes(table.size_bytes)}`}
        </span>
      </div>
      <TabRow
        label="Table"
        tab={tab}
        onChange={setTab}
        tabs={[
          ["rows", "Rows"],
          ["structure", "Structure"],
        ]}
      />
      <div role="tabpanel">
        {tab === "rows" ? (
          <RowsView db={db} table={table} asReader={asReader} />
        ) : (
          <StructureView db={db} table={table} asReader={asReader} />
        )}
      </div>
    </div>
  );
}

function StructureView({ db, table, asReader }: { db: Database; table: Table; asReader: boolean }) {
  const s = useStructure(db, table, asReader);
  if (s.isPending) return <Loading />;
  if (s.isError) return <Failed error={s.error} retry={() => void s.refetch()} />;
  const d = s.data;
  return (
    <div className="flex flex-col gap-4">
      <Grid
        label="Columns"
        columns={["Column", "Type", "Null", "Default", "Key"]}
        cells={[]}
        rows={d.columns.map((c) => [
          c.name,
          c.data_type,
          c.nullable ? "yes" : "no",
          c.default ?? (c.auto ? "(automatic)" : ""),
          d.primary_key.includes(c.name) ? "primary" : "",
        ])}
      />
      {d.primary_key.length === 0 && (
        <p className="text-sm text-muted-foreground">
          It has no primary key, so its rows can't be edited here. Use SQL instead.
        </p>
      )}
      {d.indexes.length > 0 && (
        <Grid
          label="Indexes"
          columns={["Index", "Columns", "Unique"]}
          cells={[]}
          rows={d.indexes.map((i) => [
            i.name,
            i.columns.join(", "),
            i.primary ? "primary" : i.unique ? "yes" : "no",
          ])}
        />
      )}
    </div>
  );
}

function useStructure(db: Database, table: Table, asReader: boolean) {
  const { raptr } = useMachine();
  return useQuery({
    queryKey: ["db-browse", db.id, "structure", table.schema, table.name, asReader],
    queryFn: () =>
      raptr.call("database_table", {
        id: db.id,
        table: table.name,
        schema: table.schema,
        as_reader: asReader,
      }),
  });
}

const OPS: [Filter["op"], string][] = [
  ["contains", "contains"],
  ["equals", "is"],
  ["not_equals", "isn't"],
  ["starts_with", "starts with"],
  ["greater", "is more than"],
  ["less", "is less than"],
  ["is_null", "is NULL"],
  ["not_null", "isn't NULL"],
];

const PAGE = 100;

function RowsView({ db, table, asReader }: { db: Database; table: Table; asReader: boolean }) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const structure = useStructure(db, table, asReader);
  const [offset, setOffset] = useState(0);
  const [sort, setSort] = useState<{ column: string; descending: boolean } | null>(null);
  const [filter, setFilter] = useState<Filter | null>(null);
  const [draft, setDraft] = useState<Filter>({ column: "", op: "contains", value: "" });
  const [editing, setEditing] = useState<{ row: Cell[] | null } | null>(null);
  const rows = useQuery({
    queryKey: [
      "db-browse",
      db.id,
      "rows",
      table.schema,
      table.name,
      offset,
      sort,
      filter,
      asReader,
    ],
    queryFn: () =>
      raptr.call("database_rows", {
        id: db.id,
        table: table.name,
        schema: table.schema,
        offset,
        limit: PAGE,
        sort: sort?.column ?? null,
        descending: sort?.descending ?? false,
        filter,
        as_reader: asReader,
      }),
    placeholderData: (previous) => previous,
  });
  const del = useAction({
    run: (key: Record<string, string>) =>
      raptr.call("database_row_delete", {
        id: db.id,
        table: table.name,
        schema: table.schema,
        key,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: "Couldn't delete the row",
    refresh: [["db-browse", db.id]],
  });
  if (rows.isPending) return <Loading label="Loading its rows" />;
  if (rows.isError) return <Failed error={rows.error} retry={() => void rows.refetch()} />;
  const data = rows.data;
  const pk = data.primary_key;
  const editable = !asReader && pk.length > 0 && table.kind === "table";
  const keyOf = (row: Cell[]) =>
    Object.fromEntries(pk.map((c) => [c, row[data.columns.indexOf(c)] ?? ""]));
  const cutIn = (r: number) => data.cells.some((n) => n.row === r && n.cut);

  function applyFilter(e: FormEvent) {
    e.preventDefault();
    const column = draft.column || data.columns[0] || "";
    const needsValue = draft.op !== "is_null" && draft.op !== "not_null";
    setFilter(needsValue && !draft.value ? null : { ...draft, column });
    setOffset(0);
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <form onSubmit={applyFilter} className="flex flex-wrap items-center gap-1.5">
          <Select
            aria-label="Filter column"
            className="w-auto"
            value={draft.column || data.columns[0]}
            onChange={(e) => setDraft({ ...draft, column: e.target.value })}
          >
            {data.columns.map((c) => (
              <option key={c}>{c}</option>
            ))}
          </Select>
          <Select
            aria-label="How to compare"
            className="w-auto"
            value={draft.op}
            onChange={(e) => setDraft({ ...draft, op: e.target.value as Filter["op"] })}
          >
            {OPS.map(([op, text]) => (
              <option key={op} value={op}>
                {text}
              </option>
            ))}
          </Select>
          {draft.op !== "is_null" && draft.op !== "not_null" && (
            <Input
              aria-label="Filter value"
              placeholder="Value"
              className="w-40"
              value={draft.value ?? ""}
              onChange={(e) => setDraft({ ...draft, value: e.target.value })}
            />
          )}
          <Button type="submit" variant="outline" size="sm">
            Filter
          </Button>
          {filter && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                setFilter(null);
                setOffset(0);
              }}
            >
              Clear
            </Button>
          )}
        </form>
        <div className="ml-auto flex items-center gap-1.5">
          {editable && (
            <Button variant="outline" size="sm" onClick={() => setEditing({ row: null })}>
              <Plus data-icon="inline-start" /> Add row
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Load the rows again"
            onClick={() => void rows.refetch()}
          >
            <RefreshCw />
          </Button>
        </div>
      </div>
      {data.rows.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {filter ? "No rows match." : "No rows yet."}
        </p>
      ) : (
        <Grid
          label={`Rows of ${table.name}`}
          columns={data.columns}
          rows={data.rows}
          cells={data.cells}
          header={(c) => (
            <button
              type="button"
              className="flex items-center gap-1 font-mono hover:text-foreground"
              aria-label={`Sort by ${c}`}
              onClick={() => {
                setSort(
                  sort?.column === c && !sort.descending
                    ? { column: c, descending: true }
                    : { column: c, descending: false },
                );
                setOffset(0);
              }}
            >
              {c}
              {sort?.column === c &&
                (sort.descending ? (
                  <ArrowDown className="size-3" />
                ) : (
                  <ArrowUp className="size-3" />
                ))}
            </button>
          )}
          actions={
            editable
              ? (row, r) => (
                  <span className="flex gap-0.5">
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Edit row ${r + 1 + offset}`}
                      disabled={cutIn(r)}
                      title={cutIn(r) ? "A value is too long to edit here: use SQL" : undefined}
                      onClick={() => setEditing({ row })}
                    >
                      <Pencil />
                    </Button>
                    <Button
                      variant="ghost"
                      size="icon-xs"
                      aria-label={`Delete row ${r + 1 + offset}`}
                      disabled={del.isPending}
                      onClick={async () => {
                        if (
                          await confirm({
                            title: "Delete this row?",
                            description: `${pk.map((c) => `${c} ${row[data.columns.indexOf(c)]}`).join(", ")}: it's gone for good unless you restore a backup.`,
                            confirm: "Delete",
                            destructive: true,
                          })
                        )
                          del.mutate(keyOf(row));
                      }}
                    >
                      <Trash2 />
                    </Button>
                  </span>
                )
              : undefined
          }
        />
      )}
      <div className="flex items-center justify-between text-xs text-muted-foreground">
        <span>
          {data.rows.length > 0 && `Rows ${offset + 1}–${offset + data.rows.length}`}
          {!asReader && pk.length === 0 && table.kind === "table" && (
            <> · No primary key, so rows can't be edited here</>
          )}
        </span>
        <span className="flex gap-1">
          <Button
            variant="ghost"
            size="sm"
            disabled={offset === 0}
            onClick={() => setOffset(Math.max(0, offset - PAGE))}
          >
            <ChevronLeft data-icon="inline-start" /> Previous
          </Button>
          <Button
            variant="ghost"
            size="sm"
            disabled={!data.more}
            onClick={() => setOffset(offset + PAGE)}
          >
            Next <ChevronRight data-icon="inline-end" />
          </Button>
        </span>
      </div>
      {editing && structure.data && (
        <RowDialog
          db={db}
          table={table}
          structure={structure.data}
          columns={data.columns}
          row={editing.row}
          onClose={() => setEditing(null)}
        />
      )}
    </div>
  );
}

/** Editing a row (or adding one): each column's value, or NULL. Only what changed is
 *  saved; the row is found by its primary key. */
function RowDialog({
  db,
  table,
  structure,
  columns,
  row,
  onClose,
}: {
  db: Database;
  table: Table;
  structure: Structure;
  columns: string[];
  row: Cell[] | null;
  onClose: () => void;
}) {
  const { raptr } = useMachine();
  const start = (c: string): Cell => (row ? (row[columns.indexOf(c)] ?? null) : null);
  const [values, setValues] = useState<Record<string, Cell>>(() =>
    Object.fromEntries(structure.columns.map((c) => [c.name, start(c.name)])),
  );
  const [touched, setTouched] = useState<Set<string>>(new Set());
  const save = useAction({
    run: () => {
      const changed = Object.fromEntries(
        [...touched]
          .filter((c) => !row || values[c] !== start(c))
          .map((c) => [c, values[c] ?? null]),
      );
      const key = row
        ? Object.fromEntries(structure.primary_key.map((c) => [c, start(c) ?? ""]))
        : null;
      return raptr.call("database_row_save", {
        id: db.id,
        table: table.name,
        schema: table.schema,
        key,
        values: changed,
        confirm: true,
      });
    },
    done: (r) => r.message,
    failed: "Couldn't save the row",
    refresh: [["db-browse", db.id]],
    onDone: onClose,
  });
  const set = (c: string, v: Cell) => {
    setValues({ ...values, [c]: v });
    setTouched(new Set(touched).add(c));
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-lg">
        <form
          className="flex min-h-0 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate();
          }}
        >
          <div className="flex min-h-0 flex-col gap-4 overflow-y-auto p-6">
            <DialogHeader>
              <DialogTitle>{row ? "Edit row" : "Add a row"}</DialogTitle>
              <DialogDescription>
                {row
                  ? `In ${table.name}, by its ${structure.primary_key.join(", ")}. Only what you change is saved.`
                  : `In ${table.name}. Columns left empty get their default.`}
              </DialogDescription>
            </DialogHeader>
            {structure.columns.map((c) => {
              const v = values[c.name] ?? null;
              const isNull = v === null;
              return (
                <Field
                  key={c.name}
                  label={
                    <span className="flex items-center gap-2 font-mono">
                      {c.name}
                      <span className="font-sans text-xs font-normal text-muted-foreground">
                        {c.data_type}
                        {structure.primary_key.includes(c.name) && " · primary key"}
                      </span>
                    </span>
                  }
                  htmlFor={`col-${c.name}`}
                  help={c.binary ? "Bytes: write them as hex, like 0x00ff." : undefined}
                >
                  <div className="flex items-start gap-2">
                    <TextArea
                      id={`col-${c.name}`}
                      rows={1}
                      className="min-h-8 flex-1 font-mono"
                      disabled={isNull}
                      placeholder={isNull ? "NULL" : ""}
                      value={v ?? ""}
                      onChange={(e) => set(c.name, e.target.value)}
                    />
                    {c.nullable && (
                      // biome-ignore lint/a11y/noLabelWithoutControl: the checkbox inside is the control
                      <label className="flex shrink-0 items-center gap-1.5 pt-1.5 text-xs text-muted-foreground">
                        <Checkbox
                          checked={isNull}
                          aria-label={`${c.name} is NULL`}
                          onCheckedChange={(on) => set(c.name, on ? null : "")}
                        />
                        NULL
                      </label>
                    )}
                  </div>
                </Field>
              );
            })}
          </div>
          <DialogFooter className="m-0 px-6 py-3">
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={save.isPending || (row !== null && touched.size === 0)}>
              {row ? "Save" : "Add row"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// The SQL editor -------------------------------------------------------------------------

export function SqlEditor({ db, asReader }: { db: Database; asReader: boolean }) {
  const { raptr, queryClient } = useMachine();
  const { confirm } = useConfirm();
  const [sql, setSql] = useState("");
  const [write, setWrite] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [outcome, setOutcome] = useState<DatabaseQueryResult | null>(null);
  // The SQL the results are of: later pages run it again.
  const [ran, setRan] = useState("");
  // Its errors show here, not as a toast: they're the answer.
  const run = useMutation({
    mutationFn: (text: string) =>
      raptr.call("database_query", {
        id: db.id,
        sql: text,
        write,
        as_reader: asReader,
        confirm: write,
      }),
    onSuccess: (r, text) => {
      setOutcome(r);
      setRan(text);
      setError(null);
      if (write) void queryClient.invalidateQueries({ queryKey: ["db-browse", db.id] });
    },
  });
  // The next rows of one result: the same read-only SQL again, from where it got to.
  const more = useMutation({
    mutationFn: (i: number) => {
      const r = outcome?.results[i];
      if (!r) throw new Error("That result isn't there any more.");
      return raptr.call("database_query", {
        id: db.id,
        sql: ran,
        as_reader: asReader,
        page: { statement: r.statement, result: r.result, offset: r.offset + r.rows.length },
      });
    },
    onSuccess: (page, i) => {
      const next = page.results[0];
      if (next) setOutcome((o) => (o ? withMore(o, i, next) : o));
    },
    onError: (e) => setError(message(e)),
  });
  async function go() {
    const text = sql.trim();
    if (!text || run.isPending) return;
    if (
      write &&
      !(await confirm({
        title: "Run it with changes allowed?",
        description: `It can change or delete data in ${db.name}. Its host's backups are how to get it back.`,
        confirm: "Run",
      }))
    )
      return;
    run.mutate(text, {
      onError: (e) => {
        setError(message(e));
        setOutcome(null);
      },
    });
  }
  function keys(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      void go();
    }
  }
  return (
    <div className="flex flex-col gap-3">
      <TextArea
        aria-label="SQL"
        className="min-h-32 font-mono"
        spellCheck={false}
        placeholder={
          db.engine === "postgres"
            ? "SELECT * FROM players LIMIT 10;"
            : "SELECT * FROM luckperms_players LIMIT 10;"
        }
        value={sql}
        onChange={(e) => setSql(e.target.value)}
        onKeyDown={keys}
      />
      <div className="flex flex-wrap items-center gap-3">
        <Button onClick={() => void go()} disabled={!sql.trim() || run.isPending}>
          <Play data-icon="inline-start" /> Run
        </Button>
        {/* biome-ignore lint/a11y/noLabelWithoutControl: the switch inside is the control */}
        <label
          className={cn(
            "flex items-center gap-2 text-sm",
            asReader ? "opacity-60" : "cursor-pointer",
          )}
        >
          <Switch checked={write} disabled={asReader} onCheckedChange={(on) => setWrite(on)} />
          Allow changes
        </label>
        <span className="text-xs text-muted-foreground">
          {asReader
            ? "As the read-only user: it can only read."
            : write
              ? `Runs as ${db.user} and can change data.`
              : `Read-only: runs with read-only rights on ${db.name}, in a read-only transaction.`}{" "}
          ⌘↩ runs it. Stops after 30 seconds.
        </span>
      </div>
      {error && (
        <div
          role="alert"
          className="rounded-lg border border-danger/40 bg-danger-wash p-3 text-sm selectable"
        >
          {error}
        </div>
      )}
      {outcome && (
        <Results
          outcome={outcome}
          loading={more.isPending ? (more.variables ?? null) : null}
          loadMore={(i) => more.mutate(i)}
        />
      )}
    </div>
  );
}

type QueryResult = DatabaseQueryResult["results"][number];

/** The result at `i` with the rows of its next page after its own. */
function withMore(outcome: DatabaseQueryResult, i: number, page: QueryResult): DatabaseQueryResult {
  const results = outcome.results.map((r, n) => {
    if (n !== i) return r;
    const shift = r.rows.length;
    return {
      ...r,
      rows: [...r.rows, ...page.rows],
      cells: [...r.cells, ...page.cells.map((c) => ({ ...c, row: c.row + shift }))],
      more: page.more,
      total: page.total ?? r.total,
    };
  });
  return { ...outcome, results };
}

/** "500 rows", "500 of 12,345 rows", "500 rows, and more". */
function rowCount(r: QueryResult): string {
  const shown = r.rows.length;
  const n = (k: number) => k.toLocaleString();
  if (!r.more) return shown === 1 ? "1 row" : `${n(shown)} rows`;
  if (r.total != null) return `${n(shown)} of ${n(r.total)} rows`;
  return `${n(shown)} rows, and more`;
}

function Results({
  outcome,
  loading,
  loadMore,
}: {
  outcome: DatabaseQueryResult;
  loading: number | null;
  loadMore: (i: number) => void;
}) {
  return (
    <div className="flex flex-col gap-4">
      <p className="text-xs text-muted-foreground">
        {outcome.statements === 1 ? "1 statement" : `${outcome.statements} statements`} as{" "}
        {outcome.user} in {outcome.elapsed_ms} ms{outcome.read_only ? " · read-only" : ""}
      </p>
      {outcome.results.map((r, i) => (
        // biome-ignore lint/suspicious/noArrayIndexKey: results are in order and never move
        <div key={i} className="flex flex-col gap-1.5">
          <p className="text-xs text-muted-foreground">
            Statement {r.statement}
            {r.result > 1 ? ` (result ${r.result})` : ""}
            {r.affected != null
              ? ` · ${r.affected === 1 ? "1 row" : `${r.affected} rows`} changed`
              : ` · ${rowCount(r)}`}
          </p>
          {r.affected == null &&
            (r.columns.length > 0 ? (
              <Grid
                label={`Result of statement ${r.statement}`}
                columns={r.columns}
                rows={r.rows}
                cells={r.cells}
              />
            ) : (
              <p className="text-sm text-muted-foreground">No rows.</p>
            ))}
          {r.affected == null &&
            r.more &&
            (outcome.read_only ? (
              <div>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={loading !== null}
                  onClick={() => loadMore(i)}
                >
                  {loading === i ? "Loading…" : "Load more rows"}
                </Button>
              </div>
            ) : (
              <p className="text-xs text-muted-foreground">
                The rest were left out. Run it again without Allow changes to page through them.
              </p>
            ))}
        </div>
      ))}
    </div>
  );
}

// Running queries -------------------------------------------------------------------------

export function RunningQueries({ db }: { db: Database }) {
  const { raptr } = useMachine();
  const list = useQuery({
    queryKey: ["db-browse", db.id, "queries"],
    queryFn: () => raptr.call("database_queries", { id: db.id }),
    refetchInterval: 3000,
  });
  const kill = useAction({
    run: (process: string) =>
      raptr.call("database_query_kill", { id: db.id, process, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't stop it",
    refresh: [["db-browse", db.id, "queries"]],
  });
  if (list.isPending) return <Loading />;
  if (list.isError) return <Failed error={list.error} retry={() => void list.refetch()} />;
  if (list.data.length === 0)
    return <p className="text-sm text-muted-foreground">Nothing is connected to it right now.</p>;
  return (
    <ul className="flex flex-col gap-2" aria-label="Connections">
      {list.data.map((c) => {
        const busy = c.query != null && !["Sleep", "idle"].includes(c.state);
        return (
          <li key={c.process} className="flex items-start gap-3 rounded-lg border bg-card p-3">
            <div className="min-w-0 flex-1">
              <p className="flex flex-wrap items-center gap-2 text-sm">
                <span className="font-mono">{c.user}</span>
                <Badge variant={busy ? "default" : "secondary"}>{c.state || "connected"}</Badge>
                <span className="text-xs text-muted-foreground">
                  #{c.process} · {c.seconds} s
                </span>
              </p>
              {c.query && (
                <pre className="mt-1 truncate font-mono text-xs text-muted-foreground selectable">
                  {c.query}
                </pre>
              )}
            </div>
            {busy && (
              <Button
                variant="outline"
                size="sm"
                aria-label={`Kill query ${c.process}`}
                disabled={kill.isPending}
                onClick={() => kill.mutate(c.process)}
              >
                <Square data-icon="inline-start" /> Kill
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}
