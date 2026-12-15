// What happened to the server: the last week at a glance (uptime by day, restarts,
// crashes, the most players on), then everything by day, with who did it, what changed,
// repeats folded together, a search, and older entries as you scroll.
import type { ActivityListResult, ActivitySummaryResult } from "@raptr/protocol";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import {
  Activity as ActivityIcon,
  Archive,
  ArrowUpRight,
  Bot,
  CalendarClock,
  ChevronRight,
  ClipboardCopy,
  Cloud,
  Download,
  FileText,
  History,
  Network,
  Power,
  Puzzle,
  RotateCcw,
  Search,
  Settings,
  Sparkles,
  TriangleAlert,
  Users,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { Empty, Failed } from "@/components/empty";
import { ListSkeleton } from "@/components/skeleton";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { dateTime } from "@/lib/format";
import { useDebounced } from "@/lib/hooks";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { saveText } from "@/lib/save";
import type { ServerDetails } from "@/lib/types";
import { askAi } from "./diagnosis";

type Entry = ActivityListResult[number];

const KINDS = {
  power: { label: "Power", icon: Power },
  crash: { label: "Crashes", icon: TriangleAlert },
  players: { label: "Players", icon: Users },
  backup: { label: "Backups", icon: Archive },
  settings: { label: "Settings", icon: Settings },
  files: { label: "Files", icon: FileText },
  addons: { label: "Add-ons", icon: Puzzle },
  install: { label: "Installs", icon: Wrench },
  schedule: { label: "Schedules", icon: CalendarClock },
  network: { label: "Network", icon: Network },
} as const;
type Kind = keyof typeof KINDS;

const ACTORS: Record<string, { label: string; icon: typeof Bot } | undefined> = {
  ai: { label: "AI tool", icon: Sparkles },
  schedule: { label: "Schedule", icon: CalendarClock },
  auto: { label: "Automatic", icon: RotateCcw },
  raptr: { label: "Raptr", icon: Bot },
  cloud: { label: "Raptr Cloud", icon: Cloud },
};

const TAB_LABEL: Record<string, string> = {
  backups: "Backups",
  files: "Files",
  addons: "Add-ons",
  players: "Players",
  config: "Config",
  network: "Network",
  settings: "Settings",
  schedules: "Schedules",
  worlds: "Worlds",
};

const PAGE = 150;
const dayFmt = new Intl.DateTimeFormat(undefined, {
  weekday: "long",
  month: "long",
  day: "numeric",
});
const shortDay = new Intl.DateTimeFormat(undefined, { weekday: "short" });
const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

function dayLabel(d: Date): string {
  const today = new Date();
  const y = new Date(today);
  y.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  return dayFmt.format(d);
}

function hours(secs: number): string {
  if (secs < 60) return "0 h";
  const h = secs / 3600;
  return h < 10 ? `${h.toFixed(1).replace(/\.0$/, "")} h` : `${Math.round(h)} h`;
}

/** The YYYY-MM-DD as a local date. */
function localDate(date: string): Date {
  const [y, m, d] = date.split("-").map(Number);
  return new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1);
}

// The week -------------------------------------------------------------------------------

function Week({ summary }: { summary: ActivitySummaryResult }) {
  const now = Date.now();
  const days = summary.days;
  let up = 0;
  let possible = 0;
  for (const d of days) {
    const start = localDate(d.date).getTime();
    possible += Math.max(0, Math.min(now, start + 86_400_000) - start) / 1000;
    up += d.uptime_secs;
  }
  const pct = possible ? Math.min(100, (up / possible) * 100) : 0;
  const starts = days.reduce((n, d) => n + d.starts, 0);
  const crashes = days.reduce((n, d) => n + d.crashes, 0);
  const backups = days.reduce((n, d) => n + d.backups, 0);
  const peaks = days.map((d) => d.peak_players).filter((p): p is number => p != null);
  const peak = peaks.length ? Math.max(...peaks) : null;
  return (
    <section className="overflow-hidden rounded-xl border bg-card">
      <div className="grid grid-cols-2 divide-y sm:grid-cols-5 sm:divide-y-0 sm:divide-x">
        <Figure label="Uptime" value={`${pct >= 99.95 ? 100 : pct.toFixed(pct >= 10 ? 0 : 1)}%`}>
          {hours(up)} this week
        </Figure>
        <Figure label="Starts" value={String(starts)}>
          restarts included
        </Figure>
        <Figure label="Crashes" value={String(crashes)} tone={crashes ? "danger" : undefined}>
          {crashes ? "look below" : "none, nice"}
        </Figure>
        <Figure label="Backups" value={String(backups)}>
          made this week
        </Figure>
        <Figure label="Most players" value={peak == null ? "—" : String(peak)}>
          on at once
        </Figure>
      </div>
      <div className="border-t px-5 pt-4 pb-3">
        <ol className="grid grid-cols-7 gap-2" aria-label="Uptime by day">
          {days.map((d) => {
            const date = localDate(d.date);
            const start = date.getTime();
            const span = Math.max(1, Math.min(now, start + 86_400_000) - start) / 1000;
            const share = Math.min(1, d.uptime_secs / span);
            const future = start > now;
            return (
              <li
                key={d.date}
                className="flex flex-col items-center gap-1.5"
                title={`${dayLabel(date)}: up ${hours(d.uptime_secs)}, ${d.starts} ${d.starts === 1 ? "start" : "starts"}${d.crashes ? `, ${d.crashes} ${d.crashes === 1 ? "crash" : "crashes"}` : ""}${d.peak_players != null ? `, up to ${d.peak_players} on` : ""}`}
              >
                <span className="relative flex h-12 w-full items-end overflow-hidden rounded-md bg-muted">
                  <span
                    className={cn(
                      "w-full rounded-md transition-[height]",
                      d.crashes ? "bg-warn/80" : "bg-ok/70",
                      future && "opacity-0",
                    )}
                    style={{ height: `${Math.max(share > 0 ? 6 : 0, share * 100)}%` }}
                  />
                  {d.crashes > 0 && (
                    <TriangleAlert className="absolute top-1 left-1/2 size-3 -translate-x-1/2 text-danger" />
                  )}
                </span>
                <span className="font-mono text-[0.6rem] tracking-wider text-muted-foreground uppercase">
                  {d.date === days.at(-1)?.date ? "Today" : shortDay.format(date)}
                </span>
              </li>
            );
          })}
        </ol>
      </div>
    </section>
  );
}

function Figure({
  label,
  value,
  tone,
  children,
}: {
  label: string;
  value: string;
  tone?: "danger";
  children: React.ReactNode;
}) {
  return (
    <div className="px-5 py-4">
      <p className="font-mono text-[0.6rem] tracking-[0.18em] text-muted-foreground uppercase">
        {label}
      </p>
      <p
        className={cn(
          "mt-1 text-2xl font-semibold tracking-tight tabular-nums",
          tone === "danger" && "text-danger-text",
        )}
      >
        {value}
      </p>
      <p className="text-xs text-muted-foreground">{children}</p>
    </div>
  );
}

// Folding repeats ------------------------------------------------------------------------

type Item = { type: "one"; entry: Entry } | { type: "many"; key: string; entries: Entry[] };

/** Repeats fold together within a day: a day's automatic backups into one line, and
 *  people coming and going into one line per busy stretch (no more than two hours
 *  between them). Each fold sits where its newest entry would. */
function fold(list: Entry[]): Item[] {
  const backups = list.filter(
    (e) => e.kind === "backup" && e.actor === "auto" && e.event === "backup",
  );
  const players = list.filter(
    (e) => e.kind === "players" && (e.event === "join" || e.event === "leave"),
  );
  const groups: Entry[][] = [];
  if (backups.length >= 2) groups.push(backups);
  // Newest first: a stretch ends when the next older one is over two hours before.
  let run: Entry[] = [];
  for (const e of players) {
    const prev = run.at(-1);
    if (prev && new Date(prev.time).getTime() - new Date(e.time).getTime() > 2 * 3_600_000) {
      groups.push(run);
      run = [];
    }
    run.push(e);
  }
  if (run.length) groups.push(run);
  const folded = new Map<Entry, Entry[]>();
  for (const g of groups) if (g.length >= 2) for (const e of g) folded.set(e, g);
  const out: Item[] = [];
  for (const e of list) {
    const g = folded.get(e);
    if (!g) out.push({ type: "one", entry: e });
    else if (g[0] === e) out.push({ type: "many", key: `${e.kind}-${e.time}`, entries: g });
  }
  return out;
}

function names(list: string[]): string {
  const unique = [...new Set(list)];
  if (unique.length <= 2) return unique.join(" and ");
  return `${unique.slice(0, 2).join(", ")} and ${unique.length - 2} ${unique.length - 2 === 1 ? "other" : "others"}`;
}

function groupText(entries: Entry[]): string {
  if (entries[0]?.kind === "players") {
    const joined = entries.filter((e) => e.event === "join").map((e) => e.subject ?? "someone");
    const left = entries.filter((e) => e.event === "leave").map((e) => e.subject ?? "someone");
    if (joined.length && !left.length) return `${names(joined)} joined`;
    if (left.length && !joined.length) return `${names(left)} left`;
    return `${names([...joined, ...left])} came and went`;
  }
  return `Backed up automatically ${entries.length} times`;
}

// The page -------------------------------------------------------------------------------

export default function ActivityTab({ server }: { server: ServerDetails }) {
  const { raptr, q } = useMachine();
  const id = server.id;
  const [only, setOnly] = useState<Kind | null>(null);
  const [search, setSearch] = useState("");
  const needle = useDebounced(search.trim(), 250);

  const summary = useQuery(q.activitySummary(id));
  const list = useInfiniteQuery({
    queryKey: ["activity", id, "list", only, needle],
    queryFn: ({ pageParam }) =>
      raptr.call("activity_list", {
        id,
        limit: PAGE,
        before: pageParam,
        kinds: only ? [only] : null,
        search: needle || null,
      }),
    initialPageParam: null as string | null,
    getNextPageParam: (last) => (last.length < PAGE ? undefined : (last.at(-1)?.time ?? undefined)),
    // A new filter or search keeps the list there until its results arrive.
    placeholderData: (prev) => prev,
  });

  const entries = useMemo(() => list.data?.pages.flat() ?? [], [list.data]);
  const groups = useMemo(() => {
    const m = new Map<string, { date: Date; items: Entry[] }>();
    for (const e of entries) {
      const d = new Date(e.time);
      const key = d.toDateString();
      const g = m.get(key) ?? { date: d, items: [] };
      g.items.push(e);
      m.set(key, g);
    }
    return [...m.values()];
  }, [entries]);

  // Older entries load when the end comes into view.
  const end = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = end.current;
    if (!el) return;
    const io = new IntersectionObserver((xs) => {
      if (xs.some((x) => x.isIntersecting) && list.hasNextPage && !list.isFetchingNextPage)
        void list.fetchNextPage();
    });
    io.observe(el);
    return () => io.disconnect();
  }, [list.hasNextPage, list.isFetchingNextPage, list.fetchNextPage]);

  function copyAll() {
    const text = entries
      .map(
        (e) =>
          `${dateTime(e.time)}\t${KINDS[e.kind as Kind]?.label ?? e.kind}\t${e.text}${e.actor && ACTORS[e.actor] ? ` (${e.by ?? ACTORS[e.actor]?.label})` : ""}${e.detail ? `\n\t\t${e.detail.replace(/\n/g, "\n\t\t")}` : ""}`,
      )
      .join("\n");
    void navigator.clipboard
      .writeText(text)
      .then(() => toast.success("Copied", `${entries.length} entries`));
  }

  /** The whole log as a file (the engine keeps the newest when it's very long). */
  async function exportAs(format: "json" | "csv") {
    try {
      const r = await raptr.call("activity_export", { id, format });
      const where = await saveText(r.filename, r.content);
      if (where === false) return;
      toast.success(
        `Saved ${r.count} ${r.count === 1 ? "entry" : "entries"}`,
        r.truncated ? "The oldest were left out to keep the file small." : (where ?? r.filename),
      );
    } catch (e) {
      toast.error("Couldn't export it", message(e));
    }
  }

  const counts = summary.data?.counts ?? {};
  const filtered = only != null || needle !== "";

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-6 p-6">
      {summary.data && <Week summary={summary.data} />}

      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-48 flex-1">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              value={search}
              onChange={(e) => setSearch(e.target.value)}
              placeholder="Search: a player, a file, a setting…"
              className="pr-8 pl-8"
              aria-label="Search the activity"
            />
            {search && (
              <button
                type="button"
                onClick={() => setSearch("")}
                className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                aria-label="Clear the search"
              >
                <X className="size-3.5" />
              </button>
            )}
          </div>
          <Button size="sm" variant="ghost" onClick={copyAll} disabled={!entries.length}>
            <ClipboardCopy data-icon="inline-start" /> Copy as text
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger render={<Button size="sm" variant="ghost" />}>
              <Download data-icon="inline-start" /> Export
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-44">
              <DropdownMenuItem onClick={() => void exportAs("json")}>JSON</DropdownMenuItem>
              <DropdownMenuItem onClick={() => void exportAs("csv")}>
                CSV (for a spreadsheet)
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
        <div className="flex flex-wrap gap-1">
          {[null, ...(Object.keys(KINDS) as Kind[])]
            .filter((k) => k == null || k === only || (counts[k] ?? 0) > 0 || !summary.data)
            .map((k) => (
              <button
                key={k ?? "all"}
                type="button"
                aria-pressed={only === k}
                onClick={() => setOnly(k)}
                className={cn(
                  "inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 font-mono text-[0.65rem] tracking-wider uppercase",
                  only === k ? "bg-brand-wash text-brand" : "text-muted-foreground hover:bg-muted",
                )}
              >
                {k ? KINDS[k].label : "All"}
                {k && counts[k] != null && <span className="tabular-nums">{counts[k]}</span>}
              </button>
            ))}
        </div>
      </div>

      {list.isPending && <ListSkeleton rows={6} action={false} />}
      {list.isError && <Failed error={list.error} retry={() => void list.refetch()} />}
      {list.isSuccess && entries.length === 0 && (
        <Empty
          icon={filtered ? Search : History}
          title={filtered ? "Nothing matches" : "Nothing yet"}
        >
          {filtered
            ? "Try another word, or show every kind."
            : "Starts, stops, crashes, players, backups and changes show up here."}
        </Empty>
      )}

      {groups.map((g) => (
        <section key={g.date.toDateString()}>
          <h2 className="sticky top-0 z-[1] -mx-2 mb-1 bg-background/90 px-2 py-1.5 font-mono text-[0.7rem] tracking-[0.2em] text-muted-foreground uppercase backdrop-blur">
            {dayLabel(g.date)}
          </h2>
          <ol className="relative flex flex-col border-l pl-5">
            {fold(g.items).map((item) =>
              item.type === "one" ? (
                <Row
                  key={`${item.entry.time}-${item.entry.text}`}
                  server={server}
                  entry={item.entry}
                />
              ) : (
                <Group key={item.key} entries={item.entries} />
              ),
            )}
          </ol>
        </section>
      ))}

      <div ref={end} className="h-px" />
      {list.isFetchingNextPage && <ListSkeleton rows={2} action={false} />}
      {list.isSuccess && !list.hasNextPage && entries.length > 20 && (
        <p className="text-center font-mono text-[0.65rem] tracking-[0.2em] text-muted-foreground uppercase">
          That's everything
        </p>
      )}
    </div>
  );
}

function Dot({ kind }: { kind: string }) {
  const k = KINDS[kind as Kind];
  const Icon = k?.icon ?? ActivityIcon;
  return (
    <span
      className={cn(
        "absolute top-2 -left-[1.95rem] grid size-5 place-items-center rounded-full border bg-background",
        kind === "crash" && "border-danger/50 bg-danger-wash",
      )}
    >
      <Icon className={cn("size-3", kind === "crash" ? "text-danger" : "text-muted-foreground")} />
    </span>
  );
}

function Actor({ actor, by }: { actor: string | null; by: string | null }) {
  const a = actor ? ACTORS[actor] : undefined;
  if (!a) return null;
  return (
    <span className="inline-flex shrink-0 items-center gap-1 rounded-full border px-1.5 py-px text-[0.65rem] text-muted-foreground">
      <a.icon className="size-2.5" /> {by ?? a.label}
    </span>
  );
}

function Row({ server, entry: e }: { server: ServerDetails; entry: Entry }) {
  const machine = useMachine();
  const crash = e.kind === "crash";
  const [open, setOpen] = useState(crash);
  const tab = e.tab && TAB_LABEL[e.tab] ? e.tab : null;
  return (
    <li className="group relative py-1.5" title={dateTime(e.time)}>
      <Dot kind={e.kind} />
      <div className="flex items-baseline gap-3 text-sm">
        <span className="w-16 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
          {time.format(new Date(e.time))}
        </span>
        <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1">
          {e.detail ? (
            <button
              type="button"
              onClick={() => setOpen(!open)}
              aria-expanded={open}
              className={cn(
                "inline-flex items-center gap-1 text-left hover:underline",
                crash && "text-danger-text",
              )}
            >
              {e.text}
              <ChevronRight
                className={cn(
                  "size-3 text-muted-foreground transition-transform",
                  open && "rotate-90",
                )}
              />
            </button>
          ) : (
            <span className={cn("selectable", crash && "text-danger-text")}>{e.text}</span>
          )}
          <Actor actor={e.actor} by={e.by} />
          {tab && (
            <Link
              to="/servers/$id/$tab"
              params={{ id: server.id, tab }}
              className="ml-auto inline-flex items-center gap-0.5 text-xs text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:text-foreground focus-visible:opacity-100"
            >
              {TAB_LABEL[tab]} <ArrowUpRight className="size-3" />
            </Link>
          )}
        </span>
      </div>
      {open && e.detail && (
        <div className="mt-1.5 ml-19 flex flex-col gap-2">
          <pre
            className={cn(
              "overflow-x-auto rounded-md border bg-sunken px-3 py-2 font-mono text-xs whitespace-pre-wrap selectable",
              crash && "border-danger/30",
            )}
          >
            {e.detail}
          </pre>
          {crash && !machine.remote && (
            <div className="flex gap-1.5">
              <Button size="xs" variant="outline" onClick={() => void askAi(machine, server.id)}>
                <Sparkles data-icon="inline-start" /> Ask AI about it
              </Button>
            </div>
          )}
        </div>
      )}
    </li>
  );
}

function Group({ entries }: { entries: Entry[] }) {
  const [open, setOpen] = useState(false);
  const first = entries[0] as Entry;
  const last = entries.at(-1) as Entry;
  return (
    <li className="relative py-1.5">
      <Dot kind={first.kind} />
      <div className="flex items-baseline gap-3 text-sm">
        <span className="w-16 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
          {time.format(new Date(first.time))}
        </span>
        <button
          type="button"
          onClick={() => setOpen(!open)}
          aria-expanded={open}
          className="inline-flex min-w-0 items-center gap-1.5 text-left hover:underline"
        >
          {groupText(entries)}
          <span className="rounded-full bg-muted px-1.5 font-mono text-[0.6rem] text-muted-foreground tabular-nums">
            {entries.length}
          </span>
          <ChevronRight
            className={cn("size-3 text-muted-foreground transition-transform", open && "rotate-90")}
          />
        </button>
        <span className="ml-auto hidden font-mono text-[0.65rem] text-muted-foreground sm:block">
          from {time.format(new Date(last.time))}
        </span>
      </div>
      {open && (
        <ol className="mt-1 ml-19 flex flex-col border-l border-dashed pl-3">
          {entries.map((e) => (
            <li key={`${e.time}-${e.text}`} className="flex items-baseline gap-3 py-0.5 text-sm">
              <span className="w-14 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                {time.format(new Date(e.time))}
              </span>
              <span className="selectable">{e.text}</span>
            </li>
          ))}
        </ol>
      )}
    </li>
  );
}
