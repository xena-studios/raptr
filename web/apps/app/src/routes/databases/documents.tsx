// A MongoDB database's browser: its collections (documents, sizes, views), a
// collection's documents a page at a time as extended JSON, filtered and sorted by JSON,
// added, edited and deleted one at a time by their _id; and a find or an aggregation
// pipeline that's always read-only (it runs as a read-only user). Everything else runs
// as the database's own user, or its read-only user when browsing as it.
import type {
  DatabaseDocumentsResult,
  DatabaseFindParams,
  DatabaseFindResult,
  DatabaseTablesResult,
} from "@raptr/protocol";
import { useMutation, useQuery } from "@tanstack/react-query";
import {
  ChevronLeft,
  ChevronRight,
  Lock,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Trash2,
} from "lucide-react";
import { type FormEvent, type KeyboardEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field, Select, TextArea } from "@/components/form";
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
import { bytes } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { RunningQueries, TabRow } from "./browse";
import type { Database } from "./shared";

type Collection = DatabaseTablesResult[number];
type Doc = DatabaseDocumentsResult["documents"][number];

const PAGE = 50;

/** A server error, shown where it happened: it's the answer, not a passing note. */
function ErrorNote({ error }: { error: unknown }) {
  return (
    <div
      role="alert"
      className="rounded-lg border border-danger/40 bg-danger-wash p-3 text-sm text-pretty selectable"
    >
      {message(error)}
    </div>
  );
}

function useCollections(db: Database, asReader: boolean) {
  const { raptr } = useMachine();
  return useQuery({
    queryKey: ["db-browse", db.id, "tables", asReader],
    queryFn: () => raptr.call("database_tables", { id: db.id, as_reader: asReader }),
  });
}

export function DocumentsBrowser({ db, asReader }: { db: Database; asReader: boolean }) {
  const [tab, setTab] = useState<"documents" | "find" | "operations">("documents");
  return (
    <div className="flex flex-col gap-4">
      <TabRow
        label="Browse"
        tab={tab}
        onChange={setTab}
        tabs={[
          ["documents", "Documents"],
          ["find", "Find"],
          ["operations", "Running operations"],
        ]}
      />
      <div role="tabpanel">
        {tab === "documents" && <Collections db={db} asReader={asReader} />}
        {tab === "find" && <Find db={db} asReader={asReader} />}
        {tab === "operations" && <RunningQueries db={db} />}
      </div>
    </div>
  );
}

// Collections and their documents ------------------------------------------------------

function Collections({ db, asReader }: { db: Database; asReader: boolean }) {
  const list = useCollections(db, asReader);
  const [picked, setPicked] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  if (list.isPending) return <Loading label="Loading its collections" />;
  if (list.isError) return <Failed error={list.error} retry={() => void list.refetch()} />;
  const chosen = list.data.find((c) => c.name === picked) ?? list.data[0] ?? null;
  if (!chosen)
    return (
      <div className="flex flex-wrap items-center gap-3">
        <p className="min-w-0 flex-1 text-sm text-muted-foreground">
          No collections yet. They appear when an app or plugin first saves something, or add a
          document to make one.
        </p>
        {!asReader && (
          <Button variant="outline" size="sm" onClick={() => setAdding(true)}>
            <Plus data-icon="inline-start" /> Add document
          </Button>
        )}
        {adding && (
          <DocumentDialog
            db={db}
            collection={null}
            doc={null}
            onClose={() => setAdding(false)}
            onSaved={(c) => setPicked(c)}
          />
        )}
      </div>
    );
  return (
    <div className="grid gap-4 lg:grid-cols-[14rem_1fr]">
      <ul aria-label="Collections" className="flex flex-col gap-0.5">
        {list.data.map((c) => {
          const on = c === chosen;
          return (
            <li key={c.name}>
              <button
                type="button"
                aria-pressed={on}
                onClick={() => setPicked(c.name)}
                className={cn(
                  "flex w-full items-baseline gap-2 rounded-md px-2 py-1.5 text-left text-sm",
                  on ? "bg-brand-wash text-foreground" : "text-muted-foreground hover:bg-muted",
                )}
              >
                <span className="min-w-0 flex-1 truncate font-mono">{c.name}</span>
                <span className="shrink-0 text-xs text-muted-foreground">
                  {c.kind === "view" ? "view" : c.rows_estimate != null ? c.rows_estimate : ""}
                </span>
              </button>
            </li>
          );
        })}
      </ul>
      <CollectionView key={chosen.name} db={db} collection={chosen} asReader={asReader} />
    </div>
  );
}

/** "3 documents", "1 document". */
function documents(n: number): string {
  return n === 1 ? "1 document" : `${n} documents`;
}

function CollectionView({
  db,
  collection: c,
  asReader,
}: {
  db: Database;
  collection: Collection;
  asReader: boolean;
}) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const [offset, setOffset] = useState(0);
  const [applied, setApplied] = useState({ filter: "", sort: "" });
  const [draft, setDraft] = useState({ filter: "", sort: "" });
  const [editing, setEditing] = useState<{ doc: Doc | null } | null>(null);
  const view = c.kind === "view";
  const editable = !asReader && !view;
  const docs = useQuery({
    queryKey: ["db-browse", db.id, "documents", c.name, applied, offset, asReader],
    queryFn: () =>
      raptr.call("database_documents", {
        id: db.id,
        collection: c.name,
        filter: applied.filter.trim() || null,
        sort: applied.sort.trim() || null,
        offset,
        limit: PAGE,
        as_reader: asReader,
      }),
    placeholderData: (previous) => previous,
    retry: false,
  });
  const del = useAction({
    run: (documentId: string) =>
      raptr.call("database_document_delete", {
        id: db.id,
        collection: c.name,
        document_id: documentId,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: "Couldn't delete the document",
    refresh: [["db-browse", db.id]],
  });
  function apply(e: FormEvent) {
    e.preventDefault();
    setApplied(draft);
    setOffset(0);
  }
  const filtered = applied.filter.trim() !== "" || applied.sort.trim() !== "";
  const page = docs.data?.documents ?? [];
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex flex-wrap items-baseline gap-2">
        <h3 className="min-w-0 truncate font-mono text-sm font-semibold">{c.name}</h3>
        {view && <Badge variant="secondary">view</Badge>}
        <span className="text-xs text-muted-foreground">
          {view ? "View: read-only" : "Collection"}
          {c.rows_estimate != null && ` · ${documents(c.rows_estimate)}`}
          {c.size_bytes != null && ` · ${bytes(c.size_bytes)}`}
        </span>
      </div>
      <form onSubmit={apply} className="flex flex-wrap items-center gap-1.5">
        <Input
          aria-label="Filter"
          placeholder='Filter: {"name": "Steve"}'
          spellCheck={false}
          className="min-w-0 flex-[2_1_14rem] font-mono text-xs"
          value={draft.filter}
          onChange={(e) => setDraft({ ...draft, filter: e.target.value })}
        />
        <Input
          aria-label="Sort"
          placeholder='Sort: {"_id": -1}'
          spellCheck={false}
          className="min-w-0 flex-[1_1_9rem] font-mono text-xs"
          value={draft.sort}
          onChange={(e) => setDraft({ ...draft, sort: e.target.value })}
        />
        <Button type="submit" variant="outline" size="sm">
          Filter
        </Button>
        {filtered && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setDraft({ filter: "", sort: "" });
              setApplied({ filter: "", sort: "" });
              setOffset(0);
            }}
          >
            Clear
          </Button>
        )}
        <span className="ml-auto flex items-center gap-1.5">
          {editable && (
            <Button variant="outline" size="sm" onClick={() => setEditing({ doc: null })}>
              <Plus data-icon="inline-start" /> Add document
            </Button>
          )}
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Load the documents again"
            onClick={() => void docs.refetch()}
          >
            <RefreshCw />
          </Button>
        </span>
      </form>
      {docs.isPending ? (
        <Loading label="Loading its documents" />
      ) : docs.isError ? (
        <ErrorNote error={docs.error} />
      ) : page.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          {applied.filter.trim() ? "No documents match." : "No documents yet."}
        </p>
      ) : (
        <ul aria-label={`Documents of ${c.name}`} className="flex flex-col gap-2">
          {page.map((d, i) => {
            const n = offset + i + 1;
            return (
              <li key={d.id ?? n}>
                <DocumentCard
                  doc={d}
                  label={`Document ${n}`}
                  actions={
                    editable &&
                    d.id != null && (
                      <>
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          aria-label={`Edit document ${n}`}
                          disabled={d.cut || d.canonical == null}
                          title={d.cut ? "Too big to edit here" : undefined}
                          onClick={() => setEditing({ doc: d })}
                        >
                          <Pencil />
                        </Button>
                        <Button
                          variant="ghost"
                          size="icon-xs"
                          aria-label={`Delete document ${n}`}
                          disabled={del.isPending}
                          onClick={async () => {
                            if (
                              d.id &&
                              (await confirm({
                                title: "Delete this document?",
                                description: `_id ${d.id}: it's gone for good unless you restore a backup.`,
                                confirm: "Delete",
                                destructive: true,
                              }))
                            )
                              del.mutate(d.id);
                          }}
                        >
                          <Trash2 />
                        </Button>
                      </>
                    )
                  }
                />
              </li>
            );
          })}
        </ul>
      )}
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
        <span>
          {page.length > 0 && `Documents ${offset + 1}–${offset + page.length}`}
          {view && !asReader && <> · A view's documents can't be changed</>}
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
            disabled={!docs.data?.more}
            onClick={() => setOffset(offset + PAGE)}
          >
            Next <ChevronRight data-icon="inline-end" />
          </Button>
        </span>
      </div>
      {editing && (
        <DocumentDialog
          db={db}
          collection={c.name}
          doc={editing.doc}
          onClose={() => setEditing(null)}
        />
      )}
    </div>
  );
}

/** One document, as relaxed extended JSON, with its actions in the corner. */
function DocumentCard({
  doc,
  label,
  actions,
}: {
  doc: Doc;
  label: string;
  actions?: React.ReactNode;
}) {
  return (
    <article className="relative rounded-lg border bg-card" aria-label={label}>
      {actions && (
        <span className="absolute top-1.5 right-1.5 flex gap-0.5 rounded-md bg-card/90">
          {actions}
        </span>
      )}
      <pre
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a tall document scrolls, by keyboard too
        tabIndex={0}
        className="max-h-80 overflow-auto p-3 pr-16 font-mono text-xs leading-relaxed break-all whitespace-pre-wrap selectable"
      >
        {doc.json}
        {doc.cut && (
          <span className="text-muted-foreground"> … (cut: too big to show or edit here)</span>
        )}
      </pre>
    </article>
  );
}

/** Adding a document, or editing one as canonical extended JSON (every type kept), found
 *  by its _id. */
function DocumentDialog({
  db,
  collection,
  doc,
  onClose,
  onSaved,
}: {
  db: Database;
  /** null: a new collection, named here. */
  collection: string | null;
  doc: Doc | null;
  onClose: () => void;
  onSaved?: (collection: string) => void;
}) {
  const { raptr, queryClient } = useMachine();
  const [name, setName] = useState(collection ?? "");
  const [text, setText] = useState(doc?.canonical ?? "{\n  \n}");
  const save = useMutation({
    mutationFn: () =>
      raptr.call("database_document_save", {
        id: db.id,
        collection: name.trim(),
        document_id: doc?.id ?? null,
        document: text,
        confirm: true,
      }),
    onSuccess: (r) => {
      toast.success(r.message);
      void queryClient.invalidateQueries({ queryKey: ["db-browse", db.id] });
      onSaved?.(name.trim());
      onClose();
    },
  });
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-2xl">
        <form
          className="flex min-h-0 flex-col"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate();
          }}
        >
          <div className="flex min-h-0 flex-col gap-4 overflow-y-auto p-6">
            <DialogHeader>
              <DialogTitle>{doc ? "Edit document" : "Add a document"}</DialogTitle>
              <DialogDescription>
                {doc
                  ? `In ${collection}, by its _id, which can't change. The whole document is saved as written.`
                  : `As extended JSON: names and text in double quotes. Without an _id, MongoDB gives it one.`}
              </DialogDescription>
            </DialogHeader>
            {collection === null && (
              <Field label="Collection" htmlFor="doc-collection">
                <Input
                  id="doc-collection"
                  className="font-mono"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                />
              </Field>
            )}
            <Field
              label="Document"
              htmlFor="doc-json"
              help={
                doc
                  ? 'Numbers keep their type: {"$numberInt": "5"}, {"$numberDouble": "1.5"}.'
                  : undefined
              }
            >
              <TextArea
                id="doc-json"
                spellCheck={false}
                className="min-h-64 font-mono text-xs"
                value={text}
                onChange={(e) => setText(e.target.value)}
              />
            </Field>
            {save.isError && <ErrorNote error={save.error} />}
          </div>
          <DialogFooter className="m-0 px-6 py-3">
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!name.trim() || !text.trim() || save.isPending}>
              {doc ? "Save" : "Add document"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Find -------------------------------------------------------------------------------

function Find({ db, asReader }: { db: Database; asReader: boolean }) {
  const { raptr } = useMachine();
  const list = useCollections(db, asReader);
  const [picked, setPicked] = useState("");
  const [pipeline, setPipeline] = useState(false);
  const [form, setForm] = useState({
    filter: "",
    projection: "",
    sort: "",
    limit: "",
    stages: "",
  });
  const [outcome, setOutcome] = useState<DatabaseFindResult | null>(null);
  // The find the results are of: later pages run it again, whatever the form says now.
  const [ran, setRan] = useState<DatabaseFindParams | null>(null);
  const run = useMutation({
    mutationFn: (collection: string) => {
      const params: DatabaseFindParams = {
        id: db.id,
        collection,
        ...(pipeline
          ? { pipeline: form.stages.trim() || "[]" }
          : {
              filter: form.filter.trim() || null,
              projection: form.projection.trim() || null,
              sort: form.sort.trim() || null,
            }),
        limit: form.limit ? Number(form.limit) : null,
        as_reader: asReader,
      };
      return raptr.call("database_find", params).then((r) => ({ r, params }));
    },
    onSuccess: ({ r, params }) => {
      setOutcome(r);
      setRan(params);
    },
    onError: () => {
      setOutcome(null);
      setRan(null);
    },
  });
  // The next documents: the same read-only find again, from where it got to.
  const more = useMutation({
    mutationFn: () => {
      if (!ran || !outcome) throw new Error("Those documents aren't there any more.");
      return raptr.call("database_find", {
        ...ran,
        offset: outcome.offset + outcome.documents.length,
      });
    },
    onSuccess: (page) =>
      setOutcome((o) =>
        o ? { ...o, documents: [...o.documents, ...page.documents], more: page.more } : o,
      ),
  });
  if (list.isPending) return <Loading label="Loading its collections" />;
  if (list.isError) return <Failed error={list.error} retry={() => void list.refetch()} />;
  const collection = list.data.find((c) => c.name === picked)?.name ?? list.data[0]?.name;
  if (!collection)
    return <p className="text-sm text-muted-foreground">No collections to look in yet.</p>;
  function go(e?: FormEvent) {
    e?.preventDefault();
    if (collection && !run.isPending) run.mutate(collection);
  }
  function keys(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      go();
    }
  }
  const set = (k: keyof typeof form) => (e: { target: { value: string } }) =>
    setForm({ ...form, [k]: e.target.value });
  return (
    <form onSubmit={go} onKeyDown={keys} className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <Select
          aria-label="Collection"
          className="w-auto max-w-full font-mono"
          value={collection}
          onChange={(e) => setPicked(e.target.value)}
        >
          {list.data.map((c) => (
            <option key={c.name} value={c.name}>
              {c.name}
            </option>
          ))}
        </Select>
        <div role="radiogroup" aria-label="Kind of find" className="flex rounded-md border p-0.5">
          {(
            [
              [false, "Find"],
              [true, "Aggregation pipeline"],
            ] as const
          ).map(([on, text]) => (
            <button
              key={text}
              type="button"
              aria-pressed={pipeline === on}
              onClick={() => setPipeline(on)}
              className={cn(
                "rounded px-2.5 py-1 text-xs",
                pipeline === on
                  ? "bg-brand-wash font-medium text-foreground"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {text}
            </button>
          ))}
        </div>
        <Badge variant="secondary" className="ml-auto">
          <Lock aria-hidden="true" /> Read-only
        </Badge>
      </div>
      {pipeline ? (
        <TextArea
          aria-label="Pipeline"
          spellCheck={false}
          className="min-h-28 font-mono text-xs"
          placeholder='[{"$match": {"rank": "admin"}}, {"$sort": {"name": 1}}]'
          value={form.stages}
          onChange={set("stages")}
        />
      ) : (
        <div className="grid gap-2 sm:grid-cols-2">
          <Input
            aria-label="Find filter"
            placeholder='Filter: {"coins": {"$gt": 100}}'
            spellCheck={false}
            className="font-mono text-xs sm:col-span-2"
            value={form.filter}
            onChange={set("filter")}
          />
          <Input
            aria-label="Projection"
            placeholder='Projection: {"name": 1, "_id": 0}'
            spellCheck={false}
            className="font-mono text-xs"
            value={form.projection}
            onChange={set("projection")}
          />
          <Input
            aria-label="Find sort"
            placeholder='Sort: {"name": 1}'
            spellCheck={false}
            className="font-mono text-xs"
            value={form.sort}
            onChange={set("sort")}
          />
        </div>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" disabled={run.isPending}>
          <Play data-icon="inline-start" /> Run
        </Button>
        <Input
          aria-label="Most documents"
          inputMode="numeric"
          pattern="[0-9]*"
          placeholder="500"
          className="w-20 font-mono text-xs"
          value={form.limit}
          onChange={set("limit")}
        />
        <span className="min-w-0 flex-1 text-xs text-pretty text-muted-foreground">
          Runs as a read-only user, so it can't change anything: edit documents one at a time in
          Documents. Write it as extended JSON. ⌘↩ runs it. Stops after 30 seconds.
        </span>
      </div>
      {run.isError && <ErrorNote error={run.error} />}
      {outcome && (
        <FindResults outcome={outcome} loading={more.isPending} loadMore={() => more.mutate()} />
      )}
      {more.isError && <ErrorNote error={more.error} />}
    </form>
  );
}

/** "Documents 1–500", "Documents 1–500, and more", or "1 document". */
function foundCount(outcome: DatabaseFindResult): string {
  const shown = outcome.documents.length;
  if (shown === 0) return documents(0);
  const n = (k: number) => k.toLocaleString();
  const span = `Documents ${n(outcome.offset + 1)}–${n(outcome.offset + shown)}`;
  return outcome.more ? `${span}, and more` : span;
}

function FindResults({
  outcome,
  loading,
  loadMore,
}: {
  outcome: DatabaseFindResult;
  loading: boolean;
  loadMore: () => void;
}) {
  return (
    <div className="flex flex-col gap-2">
      <p className="text-xs text-muted-foreground">
        {foundCount(outcome)} · as {outcome.user} in {outcome.elapsed_ms} ms · read-only
      </p>
      {outcome.documents.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nothing matches.</p>
      ) : (
        <ul aria-label="Found documents" className="flex flex-col gap-2">
          {outcome.documents.map((d, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: results are in order and never move
            <li key={i}>
              <DocumentCard doc={d} label={`Found document ${outcome.offset + i + 1}`} />
            </li>
          ))}
        </ul>
      )}
      {outcome.more && (
        <div>
          <Button type="button" variant="outline" size="sm" disabled={loading} onClick={loadMore}>
            {loading ? "Loading…" : "Load more documents"}
          </Button>
        </div>
      )}
    </div>
  );
}
