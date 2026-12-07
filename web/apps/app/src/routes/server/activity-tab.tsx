import { useQuery } from "@tanstack/react-query";
import {
  Archive,
  CalendarClock,
  FileText,
  History,
  Power,
  Puzzle,
  Settings,
  TriangleAlert,
  Wrench,
} from "lucide-react";
import { useState } from "react";
import { Empty, Failed, Loading } from "@/components/empty";
import { cn } from "@/lib/cn";
import { dateTime } from "@/lib/format";
import { q } from "@/lib/queries";
import type { ServerDetails } from "@/lib/types";

const KINDS = {
  power: { label: "Power", icon: Power, tone: "text-foreground" },
  crash: { label: "Crashes", icon: TriangleAlert, tone: "text-danger" },
  install: { label: "Installs", icon: Wrench, tone: "text-foreground" },
  settings: { label: "Settings", icon: Settings, tone: "text-foreground" },
  backup: { label: "Backups", icon: Archive, tone: "text-foreground" },
  files: { label: "Files", icon: FileText, tone: "text-foreground" },
  addons: { label: "Add-ons", icon: Puzzle, tone: "text-foreground" },
  schedule: { label: "Schedules", icon: CalendarClock, tone: "text-foreground" },
} as const;
type Kind = keyof typeof KINDS;

const day = new Intl.DateTimeFormat(undefined, { weekday: "long", month: "long", day: "numeric" });
const time = new Intl.DateTimeFormat(undefined, { hour: "numeric", minute: "2-digit" });

export default function ActivityTab({ server }: { server: ServerDetails }) {
  const activity = useQuery(q.activity(server.id));
  const [only, setOnly] = useState<Kind | null>(null);

  if (activity.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (activity.isError)
    return (
      <div className="p-6">
        <Failed error={activity.error} retry={() => void activity.refetch()} />
      </div>
    );
  const entries = activity.data.filter((e) => !only || e.kind === only);
  const groups = new Map<string, typeof entries>();
  for (const e of entries) {
    const key = day.format(new Date(e.time));
    groups.set(key, [...(groups.get(key) ?? []), e]);
  }

  return (
    <div className="mx-auto flex max-w-3xl flex-col gap-6 p-6">
      <div className="flex flex-wrap gap-1">
        {[null, ...(Object.keys(KINDS) as Kind[])].map((k) => (
          <button
            key={k ?? "all"}
            type="button"
            aria-pressed={only === k}
            onClick={() => setOnly(k)}
            className={cn(
              "h-7 rounded-md px-2.5 font-mono text-[0.65rem] tracking-wider uppercase",
              only === k ? "bg-brand-wash text-brand" : "text-muted-foreground hover:bg-muted",
            )}
          >
            {k ? KINDS[k].label : "All"}
          </button>
        ))}
      </div>
      {entries.length === 0 && (
        <Empty icon={History} title="Nothing yet">
          Starts, stops, crashes, backups and changes show up here.
        </Empty>
      )}
      {[...groups].map(([label, list]) => (
        <section key={label}>
          <h2 className="mb-2 font-mono text-[0.7rem] tracking-[0.2em] text-muted-foreground uppercase">
            {label}
          </h2>
          <ol className="relative flex flex-col border-l pl-5">
            {list.map((e) => {
              const k = KINDS[e.kind as Kind] ?? KINDS.settings;
              const Icon = k.icon;
              return (
                <li
                  key={`${e.time}-${e.text}`}
                  className="relative py-1.5"
                  title={dateTime(e.time)}
                >
                  <span className="absolute top-2 -left-[1.95rem] grid size-5 place-items-center rounded-full border bg-background">
                    <Icon className={cn("size-3", k.tone)} />
                  </span>
                  <span className="flex items-baseline gap-3 text-sm">
                    <span className="w-16 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
                      {time.format(new Date(e.time))}
                    </span>
                    <span className={cn("selectable", e.kind === "crash" && "text-danger")}>
                      {e.text}
                    </span>
                  </span>
                </li>
              );
            })}
          </ol>
        </section>
      ))}
    </div>
  );
}
