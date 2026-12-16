// Plugins, mods and datapacks: what's installed (with icons, on/off, updates) and
// Modrinth to browse by words, category and order. Each one opens its own page.
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
  ArrowUpCircle,
  Check,
  Download,
  Ellipsis,
  ExternalLink,
  Heart,
  LoaderCircle,
  Puzzle,
  RefreshCw,
  Search,
  Trash2,
} from "lucide-react";
import { useDeferredValue, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed } from "@/components/empty";
import { Select } from "@/components/form";
import { Section } from "@/components/page";
import { ListSkeleton } from "@/components/skeleton";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { AddonSortKey } from "@/lib/queries";
import type { AddonKind, ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import {
  AddonIcon,
  CategoryChip,
  compact,
  installedWords,
  PLURAL,
  SINGULAR,
  since,
} from "./shared";

type Installed = NonNullable<ReturnType<typeof useInstalled>["data"]>[number];

function useInstalled(id: string, kind: AddonKind, checking: boolean) {
  const { q } = useMachine();
  return useQuery(q.addons(id, kind, checking));
}

export default function AddonsTab({ server }: { server: ServerDetails }) {
  const kinds = server.addon_kinds;
  const [kind, setKind] = useState<AddonKind>(kinds[0] ?? "plugin");
  const [checking, setChecking] = useState(false);
  const installed = useInstalled(server.id, kind, checking);
  const ids = new Set((installed.data ?? []).map((a) => a.project_id).filter(Boolean));
  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-8 p-6">
      {kinds.length > 1 && (
        <div
          role="tablist"
          aria-label="Kind"
          className="flex gap-1 self-start rounded-lg bg-sunken p-1"
        >
          {kinds.map((k) => (
            <button
              key={k}
              type="button"
              role="tab"
              aria-selected={k === kind}
              onClick={() => setKind(k)}
              className={cn(
                "h-7 rounded-md px-3 font-mono text-[0.7rem] tracking-wider uppercase",
                k === kind
                  ? "bg-card text-foreground shadow-sm ring-1 ring-border"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {PLURAL[k]}
            </button>
          ))}
        </div>
      )}
      <InstalledSection
        server={server}
        kind={kind}
        list={installed}
        checking={checking}
        onCheck={() => (checking ? void installed.refetch() : setChecking(true))}
      />
      <Browse server={server} kind={kind} installed={ids} />
    </div>
  );
}

function InstalledSection({
  server,
  kind,
  list,
  checking,
  onCheck,
}: {
  server: ServerDetails;
  kind: AddonKind;
  list: ReturnType<typeof useInstalled>;
  checking: boolean;
  onCheck: () => void;
}) {
  const { raptr } = useMachine();
  const id = server.id;
  const { confirm } = useConfirm();
  const refresh = [["addons", id]];
  const toggle = useAction({
    run: (v: { file: string; enabled: boolean }) =>
      raptr.call("addon_set_enabled", { id, kind, ...v }),
    done: (r) => r.message,
    refresh,
  });
  const update = useAction({
    run: (file: string) => raptr.call("addon_update", { id, kind, file }),
    done: (r) => r.message,
    failed: "Couldn't update it",
    refresh,
  });
  const updateAll = useAction({
    run: async (files: string[]) => {
      for (const file of files) await raptr.call("addon_update", { id, kind, file });
      return files.length;
    },
    done: (n) => `Updated ${n} ${n === 1 ? SINGULAR[kind] : PLURAL[kind].toLowerCase()}`,
    failed: "Couldn't update them all",
    refresh,
  });
  const remove = useAction({
    run: (file: string) => raptr.call("addon_remove", { id, kind, file, confirm: true }),
    done: (r) => r.message,
    refresh,
  });
  const items = list.data ?? [];
  const updates = items.filter((a) => a.update);
  const busy = checking && list.isFetching;

  return (
    <Section
      title={`Installed ${PLURAL[kind].toLowerCase()}${items.length ? ` · ${items.length}` : ""}`}
      description="Changes load the next time the server starts."
      actions={
        <>
          {updates.length > 1 && (
            <Button
              size="sm"
              onClick={() => updateAll.mutate(updates.map((a) => a.file))}
              disabled={updateAll.isPending}
            >
              <RefreshCw data-icon="inline-start" />
              {updateAll.isPending ? "Updating…" : `Update all (${updates.length})`}
            </Button>
          )}
          <Button variant="outline" size="sm" onClick={onCheck} disabled={busy}>
            {busy ? (
              <LoaderCircle data-icon="inline-start" className="animate-spin" />
            ) : (
              <ArrowUpCircle data-icon="inline-start" />
            )}
            {busy ? "Checking…" : "Check for updates"}
          </Button>
        </>
      }
    >
      {list.isPending && <ListSkeleton />}
      {list.isError && <Failed error={list.error} retry={() => void list.refetch()} />}
      {list.isSuccess && items.length === 0 && (
        <Empty icon={Puzzle} title={`No ${PLURAL[kind].toLowerCase()} yet`}>
          Find some below. Raptr picks the build for this server's version and brings what each one
          needs.
        </Empty>
      )}
      {items.length > 0 && (
        <ul className="divide-y rounded-lg border bg-card">
          {items.map((a) => (
            <InstalledRow
              key={a.file}
              a={a}
              server={server.id}
              kind={kind}
              onToggle={(enabled) => toggle.mutate({ file: a.file, enabled })}
              onUpdate={() => update.mutate(a.file)}
              updating={update.isPending && update.variables === a.file}
              onRemove={async () => {
                const ok = await confirm({
                  title: `Remove ${a.name}?`,
                  description: "It goes to the server's trash, so you can get it back for 7 days.",
                  confirm: "Remove",
                  destructive: true,
                });
                if (ok) remove.mutate(a.file);
              }}
            />
          ))}
        </ul>
      )}
    </Section>
  );
}

function InstalledRow({
  a,
  server,
  kind,
  onToggle,
  onUpdate,
  updating,
  onRemove,
}: {
  a: Installed;
  server: string;
  kind: AddonKind;
  onToggle: (on: boolean) => void;
  onUpdate: () => void;
  updating: boolean;
  onRemove: () => void;
}) {
  const project = a.slug ?? a.project_id;
  const title = (
    <span
      className={cn("block truncate text-sm font-medium", !a.enabled && "text-muted-foreground")}
    >
      {a.name}
    </span>
  );
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <AddonIcon url={a.icon_url} size={36} className={cn(!a.enabled && "opacity-50 grayscale")} />
      <div className="min-w-0 flex-1">
        {project ? (
          <Link
            to="/servers/$id/addons/$project"
            params={{ id: server, project }}
            search={{ kind }}
            className="hover:underline"
          >
            {title}
          </Link>
        ) : (
          title
        )}
        <span className="flex items-center gap-2 text-xs text-muted-foreground">
          <span className="font-mono">{a.version ?? a.file}</span>
          {!a.project_id && <span>· added by hand</span>}
          {a.description && <span className="hidden truncate sm:inline">· {a.description}</span>}
        </span>
      </div>
      {a.update && (
        <Button size="sm" variant="outline" onClick={onUpdate} disabled={updating}>
          <ArrowUpCircle data-icon="inline-start" className="text-brand" />
          {updating ? "Updating…" : `Update to ${a.update}`}
        </Button>
      )}
      <Switch checked={a.enabled} onCheckedChange={onToggle} aria-label={`${a.name} on`} />
      <DropdownMenu>
        <DropdownMenuTrigger
          render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${a.name}`} />}
        >
          <Ellipsis />
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          {project && (
            <DropdownMenuItem
              render={
                <Link
                  to="/servers/$id/addons/$project"
                  params={{ id: server, project }}
                  search={{ kind }}
                />
              }
            >
              <ExternalLink /> Details
            </DropdownMenuItem>
          )}
          {project && <DropdownMenuSeparator />}
          <DropdownMenuItem variant="destructive" onClick={onRemove}>
            <Trash2 /> Remove
          </DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </li>
  );
}

const SORTS: { value: AddonSortKey; label: string }[] = [
  { value: "relevance", label: "Best match" },
  { value: "downloads", label: "Most downloaded" },
  { value: "follows", label: "Most followed" },
  { value: "updated", label: "Recently updated" },
  { value: "newest", label: "Newest" },
];

function Browse({
  server,
  kind,
  installed,
}: {
  server: ServerDetails;
  kind: AddonKind;
  installed: Set<string | null>;
}) {
  const { raptr, q } = useMachine();
  const id = server.id;
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<AddonSortKey>("relevance");
  const [cats, setCats] = useState<string[]>([]);
  const deferred = useDeferredValue(query.trim());
  const categories = useQuery(q.addonCategories(id, kind));
  const hits = useInfiniteQuery({
    ...q.addonSearch(id, kind, deferred, sort, cats),
    placeholderData: (p) => p,
  });
  const install = useAction({
    run: (project: string) => raptr.call("addons_install", { id, kind, project }),
    done: (r, project) =>
      installedWords(list.find((h) => h.project_id === project)?.title, r.installed),
    failed: "Couldn't install it",
    refresh: [["addons", id]],
  });
  const list = hits.data?.pages.flat() ?? [];
  const plural = PLURAL[kind].toLowerCase();

  return (
    <Section
      title={`Find ${plural}`}
      description={`From Modrinth, only ones that fit ${server.game} ${server.version}.`.replace(
        /\s+\./,
        ".",
      )}
    >
      <div className="flex flex-wrap gap-2">
        <div className="relative min-w-60 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            placeholder={`Search ${plural}`}
            className="h-9 pl-8"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label={`Search ${plural}`}
          />
        </div>
        <Select
          aria-label="Order"
          value={sort}
          onChange={(e) => setSort(e.target.value as AddonSortKey)}
          className="h-9 w-48"
        >
          {SORTS.map((s) => (
            <option key={s.value} value={s.value}>
              {s.label}
            </option>
          ))}
        </Select>
      </div>
      {!!categories.data?.length && (
        <fieldset
          className="m-0 flex min-w-0 flex-wrap gap-1.5 border-0 p-0"
          aria-label="Categories"
        >
          {categories.data
            .filter((c) => c.header === "categories")
            .map((c) => (
              <CategoryChip
                key={c.name}
                name={c.name}
                active={cats.includes(c.name)}
                onClick={() =>
                  setCats(
                    cats.includes(c.name) ? cats.filter((x) => x !== c.name) : [...cats, c.name],
                  )
                }
              />
            ))}
          {cats.length > 0 && (
            <button
              type="button"
              onClick={() => setCats([])}
              className="h-6 px-2 text-xs text-muted-foreground hover:text-foreground"
            >
              Clear
            </button>
          )}
        </fieldset>
      )}
      {hits.isPending && <ListSkeleton rows={6} />}
      {hits.isError && <Failed error={hits.error} retry={() => void hits.refetch()} />}
      {hits.isSuccess && list.length === 0 && (
        <Empty icon={Search} title="Nothing found">
          Try other words or fewer categories.
        </Empty>
      )}
      <ul
        className={cn(
          "grid gap-3 md:grid-cols-2",
          hits.isFetching && !hits.isFetchingNextPage && "opacity-70",
        )}
      >
        {list.map((h) => {
          const has = installed.has(h.project_id);
          const installing = install.isPending && install.variables === h.project_id;
          return (
            <li
              key={h.project_id}
              className="group relative flex gap-3 rounded-xl border bg-card p-4 transition-colors hover:border-brand/40"
            >
              <AddonIcon url={h.icon_url} color={h.color} size={52} />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <Link
                      to="/servers/$id/addons/$project"
                      params={{ id, project: h.slug || h.project_id }}
                      search={{ kind }}
                      className="block truncate font-medium after:absolute after:inset-0 after:rounded-xl"
                    >
                      {h.title}
                    </Link>
                    <span className="block truncate text-xs text-muted-foreground">
                      by {h.author}
                    </span>
                  </div>
                  {has ? (
                    <span className="relative z-10 inline-flex h-7 items-center gap-1 rounded-md px-2 text-xs text-ok-text">
                      <Check className="size-3.5" /> Installed
                    </span>
                  ) : (
                    <Button
                      size="sm"
                      variant="outline"
                      className="relative z-10"
                      disabled={installing}
                      onClick={() => install.mutate(h.project_id)}
                      aria-label={`Install ${h.title}`}
                    >
                      {installing ? (
                        <LoaderCircle data-icon="inline-start" className="animate-spin" />
                      ) : (
                        <Download data-icon="inline-start" />
                      )}
                      Install
                    </Button>
                  )}
                </div>
                <p className="line-clamp-2 text-sm text-pretty text-muted-foreground">
                  {h.description}
                </p>
                <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
                  <span
                    className="inline-flex items-center gap-1"
                    title={`${h.downloads.toLocaleString()} downloads`}
                  >
                    <Download className="size-3" /> {compact(h.downloads)}
                  </span>
                  <span
                    className="inline-flex items-center gap-1"
                    title={`${h.follows.toLocaleString()} followers`}
                  >
                    <Heart className="size-3" /> {compact(h.follows)}
                  </span>
                  <span>Updated {since(h.updated)}</span>
                  {h.categories.slice(0, 2).map((c) => (
                    <CategoryChip key={c} name={c} className="h-5 px-2 text-[0.7rem]" />
                  ))}
                </div>
              </div>
            </li>
          );
        })}
      </ul>
      {hits.hasNextPage && (
        <Button
          variant="outline"
          className="self-center"
          onClick={() => void hits.fetchNextPage()}
          disabled={hits.isFetchingNextPage}
        >
          {hits.isFetchingNextPage ? "Loading…" : "Show more"}
        </Button>
      )}
    </Section>
  );
}
