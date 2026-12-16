// The week at a glance: a line per day, a mark for every run, coloured by what the
// schedule does, and the ones set off by events listed under it.
import { Zap } from "lucide-react";
import { cn } from "@/lib/cn";
import { CATEGORY, type Category, category, isEvent, type View } from "./model";

const DAY = 86_400_000;

export function Week({ schedules, now = new Date() }: { schedules: View[]; now?: Date }) {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const days = Array.from({ length: 7 }, (_, i) => new Date(start.getTime() + i * DAY));
  const timed = schedules.filter((s) => s.enabled && !isEvent(s.when));
  const events = schedules.filter((s) => s.enabled && isEvent(s.when));
  const marks = timed.flatMap((s) =>
    s.upcoming.map((t) => ({ t: new Date(t), s, c: category(s.steps) })),
  );
  const used = [...new Set(marks.map((m) => m.c))] as Category[];
  const nowPct = ((now.getTime() - start.getTime()) / DAY) * 100;

  return (
    <section aria-label="The week ahead" className="rounded-lg border bg-card p-4">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-sm font-medium">The week ahead</h3>
        <ul className="flex flex-wrap gap-3 text-xs text-muted-foreground">
          {used.map((c) => (
            <li key={c} className="flex items-center gap-1.5">
              <span className={cn("size-2 rounded-full", CATEGORY[c].dot)} />
              {CATEGORY[c].label}
            </li>
          ))}
        </ul>
      </div>
      <div className="grid grid-cols-[3.5rem_1fr] items-center gap-x-3 gap-y-1">
        <span />
        <div className="relative h-4 font-mono text-[0.6875rem] text-muted-foreground">
          {[0, 6, 12, 18].map((h) => (
            <span
              key={h}
              className="absolute -translate-x-1/2"
              style={{ left: `${(h / 24) * 100}%` }}
            >
              {h === 0 ? "" : h === 12 ? "noon" : `${h > 12 ? h - 12 : h}${h < 12 ? "am" : "pm"}`}
            </span>
          ))}
        </div>
        {days.map((d, i) => {
          const end = d.getTime() + DAY;
          const today = i === 0;
          const mine = marks.filter((m) => m.t.getTime() >= d.getTime() && m.t.getTime() < end);
          return (
            <div key={d.toISOString()} className="contents">
              <span
                className={cn(
                  "text-xs",
                  today ? "font-medium text-foreground" : "text-muted-foreground",
                )}
              >
                {today ? "Today" : d.toLocaleDateString(undefined, { weekday: "short" })}
              </span>
              <div className="relative h-6 rounded-md bg-sunken">
                {[6, 12, 18].map((h) => (
                  <span
                    key={h}
                    className="absolute inset-y-1 w-px bg-border"
                    style={{ left: `${(h / 24) * 100}%` }}
                  />
                ))}
                {today && (
                  <span
                    className="absolute inset-y-0 w-0.5 rounded bg-danger/70"
                    style={{ left: `${nowPct}%` }}
                    title="Now"
                  />
                )}
                {mine.map((m) => (
                  <span
                    key={`${m.s.id}-${m.t.getTime()}`}
                    title={`${m.s.name} · ${m.t.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`}
                    className={cn(
                      "absolute top-1/2 size-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full ring-2 ring-card",
                      CATEGORY[m.c].dot,
                    )}
                    style={{
                      left: `${((m.t.getTime() - d.getTime()) / DAY) * 100}%`,
                    }}
                  />
                ))}
              </div>
            </div>
          );
        })}
      </div>
      {events.length > 0 && (
        <ul className="mt-3 flex flex-col gap-1 border-t pt-3 text-xs text-muted-foreground">
          {events.map((s) => (
            <li key={s.id} className="flex items-center gap-2">
              <Zap className="size-3 text-brand" />
              <span className="text-foreground">{s.name}</span>
              <span>· {s.status.split(" · ")[0]}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
