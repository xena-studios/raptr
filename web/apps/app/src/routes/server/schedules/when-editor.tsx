// Picking when a schedule runs: a time of day, every so often, monthly, once, when
// something happens, or a cron expression, with what it means and its next runs below.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { CalendarClock, Plus, TriangleAlert, X } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/cn";
import { raptr } from "@/lib/raptr";
import { DAYS, type Day, WEEKDAYS, WEEKEND, type When, when as whenText } from "./model";

type Mode = "daily" | "every" | "monthly" | "once" | "event" | "cron";

const MODES: { mode: Mode; label: string }[] = [
  { mode: "daily", label: "At set times" },
  { mode: "every", label: "Every so often" },
  { mode: "monthly", label: "Monthly" },
  { mode: "once", label: "Once" },
  { mode: "event", label: "When something happens" },
  { mode: "cron", label: "Cron" },
];

function modeOf(w: When): Mode {
  if (w.type === "started" || w.type === "crashed" || w.type === "empty") return "event";
  return w.type;
}

/** Tomorrow at noon, as "YYYY-MM-DDTHH:MM". */
function tomorrowNoon(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T12:00`;
}

function fresh(mode: Mode, from: When): When {
  const time = "time" in from ? from.time : "04:00";
  switch (mode) {
    case "daily":
      return { type: "daily", time, days: [...DAYS], more_times: [] };
    case "every":
      return { type: "every", minutes: 360, from: null, until: null, days: null };
    case "monthly":
      return { type: "monthly", day: 1, time };
    case "once":
      return { type: "once", at: tomorrowNoon() };
    case "event":
      return { type: "started" };
    case "cron":
      return { type: "cron", expr: "0 */6 * * *" };
  }
}

export function WhenEditor({
  server,
  value,
  onChange,
  countsPlayers,
}: {
  server: string;
  value: When;
  onChange: (w: When) => void;
  countsPlayers: boolean;
}) {
  const mode = modeOf(value);
  return (
    <div className="flex flex-col gap-3">
      <fieldset
        aria-label="How it's timed"
        className="m-0 flex min-w-0 flex-wrap gap-1 rounded-lg border-0 bg-sunken p-1"
      >
        {MODES.map((m) => (
          <button
            key={m.mode}
            type="button"
            aria-pressed={mode === m.mode}
            onClick={() => mode !== m.mode && onChange(fresh(m.mode, value))}
            className={cn(
              "rounded-md px-2.5 py-1 text-xs transition-colors",
              mode === m.mode
                ? "bg-card font-medium text-foreground shadow-sm ring-1 ring-border"
                : "text-muted-foreground hover:text-foreground",
            )}
          >
            {m.label}
          </button>
        ))}
      </fieldset>
      <div className="flex flex-col gap-3 rounded-lg border bg-card p-3">
        {value.type === "daily" && <Daily value={value} onChange={onChange} />}
        {value.type === "every" && <Every value={value} onChange={onChange} />}
        {value.type === "monthly" && <Monthly value={value} onChange={onChange} />}
        {value.type === "once" && (
          <Row label="On">
            <Input
              type="datetime-local"
              aria-label="Date and time"
              value={value.at}
              onChange={(e) => onChange({ type: "once", at: e.target.value })}
              className="w-56"
            />
          </Row>
        )}
        {mode === "event" && (
          <Event value={value} onChange={onChange} countsPlayers={countsPlayers} />
        )}
        {value.type === "cron" && <Cron value={value.expr} onChange={onChange} />}
      </div>
      <Preview server={server} value={value} />
    </div>
  );
}

function Row({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-2">
      <span className="w-14 shrink-0 text-xs text-muted-foreground">{label}</span>
      {children}
    </div>
  );
}

function DayPicker({ days, onChange }: { days: Day[]; onChange: (d: Day[]) => void }) {
  const same = (a: Day[]) => a.length === days.length && a.every((d) => days.includes(d));
  const preset = (label: string, set: Day[]) => (
    <button
      type="button"
      onClick={() => onChange([...set])}
      aria-pressed={same(set)}
      className={cn(
        "rounded-md px-2 py-1 text-xs",
        same(set) ? "text-brand" : "text-muted-foreground hover:text-foreground",
      )}
    >
      {label}
    </button>
  );
  return (
    <div className="flex flex-wrap items-center gap-1">
      {DAYS.map((d) => {
        const on = days.includes(d);
        return (
          <button
            key={d}
            type="button"
            aria-pressed={on}
            aria-label={d}
            onClick={() =>
              onChange(
                on ? days.filter((x) => x !== d) : DAYS.filter((x) => x === d || days.includes(x)),
              )
            }
            className={cn(
              "h-8 w-10 rounded-md border font-mono text-[0.7rem] uppercase",
              on ? "border-brand/60 bg-brand-wash text-brand" : "text-muted-foreground",
            )}
          >
            {d}
          </button>
        );
      })}
      <span className="ml-1 flex">
        {preset("Every day", DAYS)}
        {preset("Weekdays", WEEKDAYS)}
        {preset("Weekends", WEEKEND)}
      </span>
    </div>
  );
}

function Daily({
  value,
  onChange,
}: {
  value: Extract<When, { type: "daily" }>;
  onChange: (w: When) => void;
}) {
  const more = value.more_times ?? [];
  const setMore = (m: string[]) => onChange({ ...value, more_times: m });
  return (
    <>
      <Row label="At">
        <div className="flex flex-wrap items-center gap-2">
          <Input
            type="time"
            aria-label="Time"
            value={value.time}
            onChange={(e) => onChange({ ...value, time: e.target.value })}
            className="w-32"
          />
          {more.map((t, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: times have no ids; order is the identity
            <span key={i} className="flex items-center">
              <Input
                type="time"
                aria-label={`Time ${i + 2}`}
                value={t}
                onChange={(e) => setMore(more.map((x, j) => (j === i ? e.target.value : x)))}
                className="w-32"
              />
              <Button
                type="button"
                variant="ghost"
                size="icon-xs"
                aria-label={`Remove time ${i + 2}`}
                onClick={() => setMore(more.filter((_, j) => j !== i))}
              >
                <X />
              </Button>
            </span>
          ))}
          {more.length < 11 && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => setMore([...more, value.time === "16:00" ? "20:00" : "16:00"])}
            >
              <Plus data-icon="inline-start" /> Another time
            </Button>
          )}
        </div>
      </Row>
      <Row label="On">
        <DayPicker days={value.days} onChange={(days) => onChange({ ...value, days })} />
      </Row>
    </>
  );
}

const EVERY = [5, 10, 15, 30, 60, 120, 180, 240, 360, 480, 720, 1440];
const everyLabel = (m: number) =>
  m < 60 ? `${m} minutes` : m === 60 ? "hour" : m === 1440 ? "day" : `${m / 60} hours`;

function Every({
  value,
  onChange,
}: {
  value: Extract<When, { type: "every" }>;
  onChange: (w: When) => void;
}) {
  const windowed = value.from != null || value.until != null;
  const someDays = value.days != null;
  const custom = !EVERY.includes(value.minutes);
  return (
    <>
      <Row label="Every">
        <Select
          aria-label="Every"
          value={custom ? "custom" : value.minutes}
          onChange={(e) =>
            onChange({
              ...value,
              minutes: e.target.value === "custom" ? 45 : Number(e.target.value),
            })
          }
          className="w-40"
        >
          {EVERY.map((m) => (
            <option key={m} value={m}>
              {everyLabel(m)}
            </option>
          ))}
          <option value="custom">Other…</option>
        </Select>
        {custom && (
          <span className="flex items-center gap-2 text-xs text-muted-foreground">
            <Input
              type="number"
              aria-label="Minutes"
              min={5}
              max={1440}
              value={value.minutes}
              onChange={(e) => onChange({ ...value, minutes: Number(e.target.value) })}
              className="w-20"
            />
            minutes
          </span>
        )}
      </Row>
      <Row label="Between">
        <label className="flex items-center gap-2 text-xs">
          <input
            type="checkbox"
            checked={windowed}
            onChange={(e) =>
              onChange({
                ...value,
                from: e.target.checked ? "09:00" : null,
                until: e.target.checked ? "23:00" : null,
              })
            }
            className="accent-brand"
          />
          {windowed ? "" : "All day"}
        </label>
        {windowed && (
          <span className="flex items-center gap-2 text-xs text-muted-foreground">
            <Input
              type="time"
              aria-label="From"
              value={value.from ?? "09:00"}
              onChange={(e) => onChange({ ...value, from: e.target.value })}
              className="w-32"
            />
            and
            <Input
              type="time"
              aria-label="Until"
              value={value.until ?? "23:00"}
              onChange={(e) => onChange({ ...value, until: e.target.value })}
              className="w-32"
            />
          </span>
        )}
      </Row>
      <Row label="On">
        <label className="flex items-center gap-2 text-xs">
          <input
            type="checkbox"
            checked={someDays}
            onChange={(e) => onChange({ ...value, days: e.target.checked ? [...WEEKDAYS] : null })}
            className="accent-brand"
          />
          {someDays ? "" : "Every day"}
        </label>
        {someDays && (
          <DayPicker days={value.days ?? []} onChange={(days) => onChange({ ...value, days })} />
        )}
      </Row>
    </>
  );
}

const ordinal = (n: number) => {
  const s = ["th", "st", "nd", "rd"];
  const v = n % 100;
  return `${n}${s[(v - 20) % 10] ?? s[v] ?? s[0]}`;
};

function Monthly({
  value,
  onChange,
}: {
  value: Extract<When, { type: "monthly" }>;
  onChange: (w: When) => void;
}) {
  return (
    <>
      <Row label="On the">
        <Select
          aria-label="Day of the month"
          value={value.day}
          onChange={(e) => onChange({ ...value, day: Number(e.target.value) })}
          className="w-28"
        >
          {Array.from({ length: 31 }, (_, i) => i + 1).map((d) => (
            <option key={d} value={d}>
              {ordinal(d)}
            </option>
          ))}
        </Select>
        {value.day > 28 && (
          <span className="text-xs text-muted-foreground">Shorter months use their last day.</span>
        )}
      </Row>
      <Row label="At">
        <Input
          type="time"
          aria-label="Time"
          value={value.time}
          onChange={(e) => onChange({ ...value, time: e.target.value })}
          className="w-32"
        />
      </Row>
    </>
  );
}

function Event({
  value,
  onChange,
  countsPlayers,
}: {
  value: When;
  onChange: (w: When) => void;
  countsPlayers: boolean;
}) {
  const choices: { type: "started" | "crashed" | "empty"; label: string; hint: string }[] = [
    {
      type: "started",
      label: "It starts",
      hint: "Each time the server finishes starting: set game rules, say hello.",
    },
    {
      type: "crashed",
      label: "It crashes",
      hint: "Each time it crashes: back up what's there, or start it again.",
    },
    {
      type: "empty",
      label: "Everyone leaves",
      hint: countsPlayers
        ? "Once each time nobody's been on for a while: back up, restart in peace."
        : "Raptr can't count this game's players.",
    },
  ];
  return (
    <div className="flex flex-col gap-2">
      <div className="grid gap-2 sm:grid-cols-3">
        {choices.map((c) => {
          const on = value.type === c.type;
          const disabled = c.type === "empty" && !countsPlayers;
          return (
            <button
              key={c.type}
              type="button"
              aria-pressed={on}
              disabled={disabled}
              onClick={() =>
                onChange(c.type === "empty" ? { type: "empty", minutes: 10 } : { type: c.type })
              }
              className={cn(
                "flex flex-col items-start gap-1 rounded-md border p-2.5 text-left disabled:opacity-50",
                on ? "border-brand/60 bg-brand-wash" : "hover:border-foreground/30",
              )}
            >
              <span className="text-sm font-medium">{c.label}</span>
              <span className="text-xs text-pretty text-muted-foreground">{c.hint}</span>
            </button>
          );
        })}
      </div>
      {value.type === "empty" && (
        <Row label="After">
          <Select
            aria-label="Minutes with nobody on"
            value={value.minutes}
            onChange={(e) => onChange({ type: "empty", minutes: Number(e.target.value) })}
            className="w-44"
          >
            {[1, 5, 10, 15, 30, 60, 120].map((m) => (
              <option key={m} value={m}>
                {m < 60
                  ? `${m} minute${m === 1 ? "" : "s"}`
                  : `${m / 60} hour${m === 60 ? "" : "s"}`}{" "}
                with nobody on
              </option>
            ))}
          </Select>
        </Row>
      )}
    </div>
  );
}

const CRON_EXAMPLES: { expr: string; words: string }[] = [
  { expr: "*/15 * * * *", words: "every 15 minutes" },
  { expr: "0 */6 * * *", words: "every 6 hours" },
  { expr: "30 4 * * 1-5", words: "4:30 AM on weekdays" },
  { expr: "0 3 1,15 * *", words: "3 AM on the 1st and 15th" },
  { expr: "0 20 * * fri", words: "8 PM on Fridays" },
];

function Cron({ value, onChange }: { value: string; onChange: (w: When) => void }) {
  return (
    <div className="flex flex-col gap-2">
      <Input
        aria-label="Cron expression"
        value={value}
        onChange={(e) => onChange({ type: "cron", expr: e.target.value })}
        className="font-mono"
        spellCheck={false}
        autoCapitalize="off"
        autoComplete="off"
      />
      <div className="grid grid-cols-5 gap-1 text-center font-mono text-[0.6rem] tracking-wider text-muted-foreground uppercase">
        <span>minute</span>
        <span>hour</span>
        <span>day</span>
        <span>month</span>
        <span>weekday</span>
      </div>
      <div className="flex flex-wrap gap-1">
        {CRON_EXAMPLES.map((ex) => (
          <button
            key={ex.expr}
            type="button"
            onClick={() => onChange({ type: "cron", expr: ex.expr })}
            className="rounded-md border px-2 py-0.5 text-xs text-muted-foreground hover:border-foreground/30 hover:text-foreground"
            title={ex.expr}
          >
            {ex.words}
          </button>
        ))}
      </div>
    </div>
  );
}

/** The timing in words and its next runs, from the engine, so it matches what will happen. */
function Preview({ server, value }: { server: string; value: When }) {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setSettled(value), 250);
    return () => clearTimeout(t);
  }, [value]);
  const preview = useQuery({
    queryKey: ["schedule-preview", server, JSON.stringify(settled)],
    queryFn: () => raptr.call("schedule_preview", { id: server, when: settled }),
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });
  const p = preview.data;
  if (!p) return <div className="h-12" />;
  return (
    <div
      aria-live="polite"
      className={cn(
        "flex flex-col gap-1.5 rounded-lg px-3 py-2.5 text-sm",
        p.problem ? "bg-warn-wash" : "bg-sunken",
      )}
    >
      <span className="flex items-center gap-2 font-medium">
        {p.problem ? (
          <TriangleAlert className="size-3.5 text-warn-text" />
        ) : (
          <CalendarClock className="size-3.5 text-brand" />
        )}
        {p.problem ?? p.describe}
      </span>
      {!p.problem && p.upcoming.length > 0 && (
        <span className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
          Next:
          {p.upcoming.map((t) => (
            <span key={t} className="rounded bg-card px-1.5 py-0.5 font-mono text-[0.7rem]">
              {whenText(t)}
            </span>
          ))}
        </span>
      )}
    </div>
  );
}
