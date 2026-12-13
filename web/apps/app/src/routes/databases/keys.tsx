// A Valkey database's keys: found a page at a time by pattern (Valkey's SCAN, never
// KEYS), each with its type and time to live; a key's value by its type, a page at a
// time; a string set, and a key deleted.
import type { DatabaseKeysResult } from "@raptr/protocol";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Pencil, Plus, Search, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field, TextArea } from "@/components/form";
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
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { Grid } from "./browse";
import type { Database } from "./shared";

type Key = DatabaseKeysResult["keys"][number];

/** "expires in 29 min", or nothing when it doesn't. */
function ttl(ms: number | null): string | null {
  if (ms == null) return null;
  const s = Math.round(ms / 1000);
  if (s < 90) return `${s} s`;
  if (s < 90 * 60) return `${Math.round(s / 60)} min`;
  if (s < 36 * 3600) return `${Math.round(s / 3600)} h`;
  return `${Math.round(s / 86400)} days`;
}

export function KeysBrowser({ db, asReader }: { db: Database; asReader: boolean }) {
  const { raptr } = useMachine();
  const [pattern, setPattern] = useState("*");
  const [draft, setDraft] = useState("*");
  const [picked, setPicked] = useState<string | null>(null);
  const [setting, setSetting] = useState<{ key: string; value: string } | null>(null);
  const keys = useInfiniteQuery({
    queryKey: ["db-browse", db.id, "keys", pattern, asReader],
    queryFn: ({ pageParam }) =>
      raptr.call("database_keys", {
        id: db.id,
        pattern,
        cursor: pageParam,
        count: 100,
        as_reader: asReader,
      }),
    initialPageParam: "0",
    getNextPageParam: (last) => (last.done ? undefined : last.cursor),
  });
  function search(e: FormEvent) {
    e.preventDefault();
    setPattern(draft.trim() || "*");
    setPicked(null);
  }
  const all: Key[] = keys.data?.pages.flatMap((p) => p.keys) ?? [];
  // A key can come back on two pages of a scan.
  const seen = new Set<string>();
  const list = all.filter((k) => !seen.has(k.key) && seen.add(k.key));
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <form onSubmit={search} className="flex items-center gap-1.5">
          <Input
            aria-label="Key pattern"
            className="w-56 font-mono"
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
          />
          <Button type="submit" variant="outline" size="sm">
            <Search data-icon="inline-start" /> Find
          </Button>
        </form>
        <span className="text-xs text-muted-foreground">* matches anything, ? one character</span>
        {!asReader && (
          <Button
            variant="outline"
            size="sm"
            className="ml-auto"
            onClick={() => setSetting({ key: "", value: "" })}
          >
            <Plus data-icon="inline-start" /> New key
          </Button>
        )}
      </div>
      {keys.isPending ? (
        <Loading label="Looking for keys" />
      ) : keys.isError ? (
        <Failed error={keys.error} retry={() => void keys.refetch()} />
      ) : (
        <div className="grid gap-4 lg:grid-cols-[18rem_1fr]">
          <div className="flex flex-col gap-1">
            {list.length === 0 ? (
              <p className="text-sm text-muted-foreground">No keys match.</p>
            ) : (
              <ul aria-label="Keys" className="flex flex-col gap-0.5">
                {list.map((k) => (
                  <li key={k.key}>
                    <button
                      type="button"
                      aria-pressed={picked === k.key}
                      onClick={() => setPicked(k.key)}
                      className={cn(
                        "flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm",
                        picked === k.key
                          ? "bg-brand-wash text-foreground"
                          : "text-muted-foreground hover:bg-muted",
                      )}
                    >
                      <span className="min-w-0 flex-1 truncate font-mono">{k.key}</span>
                      {ttl(k.ttl_ms) && (
                        <span className="text-xs text-muted-foreground">{ttl(k.ttl_ms)}</span>
                      )}
                      <Badge variant="secondary">{k.type}</Badge>
                    </button>
                  </li>
                ))}
              </ul>
            )}
            {keys.hasNextPage && (
              <Button
                variant="ghost"
                size="sm"
                disabled={keys.isFetchingNextPage}
                onClick={() => void keys.fetchNextPage()}
              >
                Find more
              </Button>
            )}
          </div>
          {picked ? (
            <KeyValue
              db={db}
              name={picked}
              asReader={asReader}
              binary={list.find((k) => k.key === picked)?.binary ?? false}
              onEdit={(value) => setSetting({ key: picked, value })}
              onGone={() => setPicked(null)}
            />
          ) : (
            <p className="text-sm text-muted-foreground">Pick a key to see its value.</p>
          )}
        </div>
      )}
      {setting && (
        <SetKeyDialog
          db={db}
          start={setting}
          onClose={() => setSetting(null)}
          onSaved={(k) => setPicked(k)}
        />
      )}
    </div>
  );
}

function KeyValue({
  db,
  name,
  asReader,
  binary,
  onEdit,
  onGone,
}: {
  db: Database;
  name: string;
  asReader: boolean;
  binary: boolean;
  onEdit: (value: string) => void;
  onGone: () => void;
}) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const value = useInfiniteQuery({
    queryKey: ["db-browse", db.id, "key", name, asReader],
    queryFn: ({ pageParam }) =>
      raptr.call("database_key", {
        id: db.id,
        key: name,
        cursor: pageParam,
        count: 100,
        as_reader: asReader,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => last.next ?? undefined,
  });
  const del = useAction({
    run: () => raptr.call("database_key_delete", { id: db.id, key: name, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't delete it",
    refresh: [["db-browse", db.id, "keys"]],
    onDone: onGone,
  });
  if (value.isPending) return <Loading />;
  if (value.isError) return <Failed error={value.error} retry={() => void value.refetch()} />;
  const first = value.data.pages[0];
  if (!first) return null;
  const items = value.data.pages.flatMap((p) => p.items);
  const editable = !asReader && !binary && first.type === "string" && !first.cut;
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="min-w-0 truncate font-mono text-sm font-semibold">{name}</h3>
        <Badge variant="secondary">{first.type}</Badge>
        <span className="text-xs text-muted-foreground">
          {first.length != null &&
            (first.type === "string" ? `${first.length} bytes` : `${first.length} items`)}
          {ttl(first.ttl_ms) ? ` · expires in ${ttl(first.ttl_ms)}` : ""}
          {first.binary ? " · has bytes that aren't text" : ""}
        </span>
        {!asReader && !binary && (
          <span className="ml-auto flex gap-1">
            {editable && (
              <Button variant="outline" size="sm" onClick={() => onEdit(first.text ?? "")}>
                <Pencil data-icon="inline-start" /> Edit
              </Button>
            )}
            <Button
              variant="ghost"
              size="sm"
              aria-label={`Delete ${name}`}
              disabled={del.isPending}
              onClick={async () => {
                if (
                  await confirm({
                    title: `Delete ${name}?`,
                    description: "It's gone for good unless you restore a backup.",
                    confirm: "Delete",
                    destructive: true,
                  })
                )
                  del.mutate();
              }}
            >
              <Trash2 data-icon="inline-start" /> Delete
            </Button>
          </span>
        )}
      </div>
      {first.type === "string" ? (
        <pre className="max-h-96 overflow-auto rounded-lg border bg-card p-3 font-mono text-sm whitespace-pre-wrap break-all selectable">
          {first.text}
          {first.cut && <span className="text-muted-foreground"> … (cut: too long to show)</span>}
        </pre>
      ) : first.type === "other" ? (
        <p className="text-sm text-muted-foreground">Raptr can't show this type of value.</p>
      ) : (
        <Grid
          label={`Items of ${name}`}
          columns={
            first.type === "hash"
              ? ["Field", "Value"]
              : first.type === "zset"
                ? ["Member", "Score"]
                : first.type === "stream"
                  ? ["Entry", "Fields"]
                  : ["Value"]
          }
          cells={[]}
          rows={items.map((i) =>
            first.type === "zset"
              ? [i.value, i.score]
              : i.field != null
                ? [i.field, i.value]
                : [i.value],
          )}
        />
      )}
      {value.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          disabled={value.isFetchingNextPage}
          onClick={() => void value.fetchNextPage()}
        >
          Show more
        </Button>
      )}
    </div>
  );
}

function SetKeyDialog({
  db,
  start,
  onClose,
  onSaved,
}: {
  db: Database;
  start: { key: string; value: string };
  onClose: () => void;
  onSaved: (key: string) => void;
}) {
  const { raptr } = useMachine();
  const [key, setKey] = useState(start.key);
  const [value, setValue] = useState(start.value);
  const [ttlSecs, setTtl] = useState("");
  const isNew = start.key === "";
  const save = useAction({
    run: () =>
      raptr.call("database_key_set", {
        id: db.id,
        key,
        value,
        ttl_secs: ttlSecs ? Number(ttlSecs) : null,
        confirm: true,
      }),
    done: (r) => r.message,
    failed: "Couldn't save the key",
    refresh: [["db-browse", db.id]],
    onDone: () => {
      onSaved(key);
      onClose();
    },
  });
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            save.mutate();
          }}
        >
          <DialogHeader>
            <DialogTitle>{isNew ? "New key" : `Edit ${start.key}`}</DialogTitle>
            <DialogDescription>A string value. Setting it replaces what's there.</DialogDescription>
          </DialogHeader>
          {isNew && (
            <Field label="Key" htmlFor="key-name">
              <Input
                id="key-name"
                className="font-mono"
                value={key}
                onChange={(e) => setKey(e.target.value)}
              />
            </Field>
          )}
          <Field label="Value" htmlFor="key-value">
            <TextArea
              id="key-value"
              className="min-h-28 font-mono"
              value={value}
              onChange={(e) => setValue(e.target.value)}
            />
          </Field>
          <Field label="Expires after (seconds)" htmlFor="key-ttl" help="Empty: never.">
            <Input
              id="key-ttl"
              inputMode="numeric"
              pattern="[0-9]*"
              className="w-40"
              value={ttlSecs}
              onChange={(e) => setTtl(e.target.value)}
            />
          </Field>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!key || save.isPending}>
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
