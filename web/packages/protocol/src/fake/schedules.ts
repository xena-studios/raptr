// The fake engine's schedules: timings in words, their next runs (cron included), what's
// wrong with one, the ready-made ones, and a schedule as schedules_list shows it.
import type { MethodName, Methods } from "../gen/protocol";

type Result<M extends MethodName> = Methods[M]["result"];
export type Spec = Methods["schedule_save"]["params"]["schedule"];
export type When = Spec["when"];
export type View = Result<"schedules_list">[number];
type Step = Spec["steps"][number];
type TemplateSpec = Result<"schedule_templates">["templates"][number]["schedule"];
type Day = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

const WEEK: Day[] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const MINUTE = 60_000;
const DAY_MS = 86_400_000;

const dayOf = (d: Date): Day => WEEK[(d.getDay() + 6) % 7] as Day;
const parseTime = (t: string): number | null => {
  const m = /^(\d{1,2}):(\d{2})$/.exec(t.trim());
  if (!m) return null;
  const h = Number(m[1]);
  const min = Number(m[2]);
  return h < 24 && min < 60 ? h * 60 + min : null;
};
const friendly = (t: string) => {
  const m = parseTime(t);
  if (m == null) return t;
  const h = Math.floor(m / 60);
  return `${h % 12 || 12}:${String(m % 60).padStart(2, "0")} ${h < 12 ? "AM" : "PM"}`;
};
const NAMES: Record<Day, string> = {
  mon: "Mon",
  tue: "Tue",
  wed: "Wed",
  thu: "Thu",
  fri: "Fri",
  sat: "Sat",
  sun: "Sun",
};

function daysWords(days: Day[]): string {
  const has = (d: Day) => days.includes(d);
  const weekdays = WEEK.slice(0, 5).every(has);
  const weekend = WEEK.slice(5).every(has);
  if (weekdays && weekend) return "Every day";
  if (weekdays && !WEEK.slice(5).some(has)) return "Weekdays";
  if (weekend && !WEEK.slice(0, 5).some(has)) return "Weekends";
  return WEEK.filter(has)
    .map((d) => NAMES[d])
    .join(", ");
}

// Cron ------------------------------------------------------------------------------

const ALIASES: Record<string, number> = {
  sun: 0,
  mon: 1,
  tue: 2,
  wed: 3,
  thu: 4,
  fri: 5,
  sat: 6,
  jan: 1,
  feb: 2,
  mar: 3,
  apr: 4,
  may: 5,
  jun: 6,
  jul: 7,
  aug: 8,
  sep: 9,
  oct: 10,
  nov: 11,
  dec: 12,
};

type Cron = { sets: Set<number>[]; domStar: boolean; dowStar: boolean };

function field(text: string, lo: number, hi: number): Set<number> | null {
  const out = new Set<number>();
  for (const part of text.split(",")) {
    const [range = "", stepText] = part.split("/");
    const step = stepText == null ? 1 : Number(stepText);
    if (!Number.isInteger(step) || step < 1) return null;
    let a: number;
    let b: number;
    if (range === "*") [a, b] = [lo, hi];
    else {
      const [x = "", y] = range.split("-");
      const num = (s: string) => ALIASES[s.toLowerCase()] ?? (/^\d+$/.test(s) ? Number(s) : NaN);
      a = num(x);
      b = y == null ? (stepText == null ? a : hi) : num(y);
    }
    if (Number.isNaN(a) || Number.isNaN(b) || a < lo || b > hi || a > b) return null;
    for (let v = a; v <= b; v += step) out.add(v);
  }
  return out;
}

export function parseCron(expr: string): Cron | null {
  const parts = expr.trim().split(/\s+/);
  if (parts.length !== 5) return null;
  const limits: [number, number][] = [
    [0, 59],
    [0, 23],
    [1, 31],
    [1, 12],
    [0, 7],
  ];
  const sets = parts.map((p, i) => field(p, ...(limits[i] as [number, number])));
  if (sets.some((s) => s == null)) return null;
  const dow = sets[4] as Set<number>;
  if (dow.has(7)) dow.add(0);
  return { sets: sets as Set<number>[], domStar: parts[2] === "*", dowStar: parts[4] === "*" };
}

function cronMatches(c: Cron, d: Date): boolean {
  const [min, hour, dom, month, dow] = c.sets as [
    Set<number>,
    Set<number>,
    Set<number>,
    Set<number>,
    Set<number>,
  ];
  if (!min.has(d.getMinutes()) || !hour.has(d.getHours()) || !month.has(d.getMonth() + 1))
    return false;
  const domOk = dom.has(d.getDate());
  const dowOk = dow.has(d.getDay());
  if (c.domStar || c.dowStar) return domOk && dowOk;
  return domOk || dowOk;
}

// Timing -----------------------------------------------------------------------------

export function isEvent(w: When): boolean {
  return w.type === "started" || w.type === "crashed" || w.type === "empty";
}

export function describe(w: When): string {
  switch (w.type) {
    case "daily": {
      const times = [w.time, ...(w.more_times ?? [])].map(friendly);
      const list =
        times.length > 1 ? `${times.slice(0, -1).join(", ")} and ${times.at(-1)}` : times[0];
      return w.days.length === 0
        ? "Never (no days picked)"
        : `${daysWords(w.days as Day[])} at ${list}`;
    }
    case "every": {
      const m = w.minutes;
      let s =
        m === 60 ? "Every hour" : m % 60 === 0 ? `Every ${m / 60} hours` : `Every ${m} minutes`;
      if (w.from && w.until) s += ` from ${friendly(w.from)} to ${friendly(w.until)}`;
      if (w.days) s += ` on ${daysWords(w.days as Day[]).toLowerCase()}`;
      return s;
    }
    case "monthly": {
      const n = w.day;
      const suffix =
        n % 10 === 1 && n !== 11
          ? "st"
          : n % 10 === 2 && n !== 12
            ? "nd"
            : n % 10 === 3 && n !== 13
              ? "rd"
              : "th";
      return `Monthly on the ${n}${suffix} at ${friendly(w.time)}`;
    }
    case "once": {
      const d = new Date(w.at);
      return Number.isNaN(d.getTime())
        ? "Once"
        : `Once on ${d.toLocaleDateString("en-US", { weekday: "short", month: "short", day: "numeric" })} at ${d.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" })}`;
    }
    case "cron":
      return `Custom: ${w.expr}`;
    case "started":
      return "When the server starts";
    case "crashed":
      return "When the server crashes";
    case "empty":
      return `When nobody's been on for ${w.minutes} minute${w.minutes === 1 ? "" : "s"}`;
  }
}

export function problem(w: When): string | null {
  switch (w.type) {
    case "daily":
      if ([w.time, ...(w.more_times ?? [])].some((t) => parseTime(t) == null))
        return "Write the time as HH:MM, like 04:00.";
      return w.days.length ? null : "Pick at least one day.";
    case "every":
      if (w.minutes < 5 || w.minutes > 1440) return "Pick a number of minutes from 5 to 1440.";
      if ((w.from && parseTime(w.from) == null) || (w.until && parseTime(w.until) == null))
        return "Write the time as HH:MM, like 04:00.";
      return w.days && w.days.length === 0 ? "Pick at least one day." : null;
    case "monthly":
      if (w.day < 1 || w.day > 31) return "Pick a day from 1 to 31.";
      return parseTime(w.time) == null ? "Write the time as HH:MM, like 04:00." : null;
    case "once":
      return Number.isNaN(new Date(w.at).getTime()) ? "Pick a date and time." : null;
    case "cron":
      return parseCron(w.expr)
        ? null
        : "That isn't a cron expression: five parts, like 0 */6 * * *.";
    case "empty":
      return w.minutes < 1 || w.minutes > 1440 ? "Pick from 1 to 1440 minutes." : null;
    default:
      return null;
  }
}

function matches(w: When, d: Date, cron: Cron | null): boolean {
  const minute = d.getHours() * 60 + d.getMinutes();
  switch (w.type) {
    case "daily":
      return (
        w.days.includes(dayOf(d)) &&
        [w.time, ...(w.more_times ?? [])].some((t) => parseTime(t) === minute)
      );
    case "every": {
      if (w.days && !w.days.includes(dayOf(d))) return false;
      const from = w.from ? (parseTime(w.from) ?? 0) : 0;
      const to = w.until ? (parseTime(w.until) ?? 1439) : 1439;
      return minute >= from && minute <= to && (minute - from) % w.minutes === 0;
    }
    case "monthly": {
      const last = new Date(d.getFullYear(), d.getMonth() + 1, 0).getDate();
      return d.getDate() === Math.min(w.day, last) && parseTime(w.time) === minute;
    }
    case "once": {
      const at = new Date(w.at);
      return Math.abs(at.getTime() - d.getTime()) < MINUTE / 2;
    }
    case "cron":
      return cron ? cronMatches(cron, d) : false;
    default:
      return false;
  }
}

/** Its runs after `from` within `within` milliseconds, at most `max`. */
export function upcoming(w: When, from: Date, within: number, max: number): string[] {
  if (isEvent(w) || problem(w)) return [];
  const cron = w.type === "cron" ? parseCron(w.expr) : null;
  const out: string[] = [];
  const start = new Date(from);
  start.setSeconds(0, 0);
  const end = start.getTime() + within;
  for (let t = start.getTime() + MINUTE; t <= end && out.length < max; t += MINUTE) {
    const d = new Date(t);
    if (matches(w, d, cron)) out.push(d.toISOString());
  }
  return out;
}

// Steps, templates and views ---------------------------------------------------------

function stepSummary(s: Step): string {
  switch (s.type) {
    case "command":
      return s.text;
    case "wait":
      return `wait ${s.seconds % 60 === 0 ? `${s.seconds / 60}m` : `${s.seconds}s`}`;
    case "warn":
      return `warn ${s.minutes}m: ${s.about}`;
    case "wait_for_empty":
      return `wait for empty (≤${s.max_minutes}m)`;
    case "update_server":
      return "update server (safe)";
    default:
      return s.type;
  }
}

export function view(
  s: Spec & { id: string },
  extra: Partial<Pick<View, "last_run" | "last_ok" | "last_message" | "running">> = {},
  now = new Date(),
): View {
  const enabled = s.enabled ?? true;
  const week = enabled ? upcoming(s.when, now, 7 * DAY_MS, 300) : [];
  const next = enabled ? (week[0] ?? upcoming(s.when, now, 366 * DAY_MS, 1)[0] ?? null) : null;
  const words = describe(s.when);
  const nextWords = next
    ? new Date(next).toDateString() === now.toDateString()
      ? `next at ${friendly(`${new Date(next).getHours()}:${String(new Date(next).getMinutes()).padStart(2, "0")}`)}`
      : `next ${new Date(next).toLocaleDateString("en-US", { weekday: "short" })}`
    : isEvent(s.when) && enabled
      ? "on"
      : "off";
  return {
    id: s.id,
    name: s.name,
    enabled,
    only_when_running: s.only_when_running ?? true,
    players: s.players ?? "any",
    when: s.when,
    steps: s.steps,
    status: `${words} · ${nextWords}`,
    summary: s.steps.length ? s.steps.map(stepSummary).join(" → ") : "no steps",
    next_run: next,
    upcoming: week,
    last_run: extra.last_run ?? null,
    last_ok: extra.last_ok ?? null,
    last_message: extra.last_message ?? null,
    running: extra.running ?? false,
  };
}

const daily = (time: string): When => ({ type: "daily", time, days: [...WEEK], more_times: [] });
const base = { enabled: true, only_when_running: true, players: "any" as const };

export function templates(warn: boolean, counts: boolean): Result<"schedule_templates"> {
  const say = (text: string): Step => ({ type: "command", text: `say ${text}` });
  const t = (
    key: string,
    title: string,
    description: string,
    schedule: Omit<Spec, "enabled" | "only_when_running" | "players"> & Partial<Spec>,
  ) => ({ key, title, description, schedule: { ...base, ...schedule, id: null } as TemplateSpec });
  const list = [
    t(
      "nightly_restart",
      "Restart every night",
      warn
        ? "At 4 AM: warns players 5 minutes ahead, backs up, restarts."
        : "At 4 AM: backs up, then restarts.",
      {
        name: "Restart every night",
        when: daily("04:00"),
        steps: [
          ...(warn ? [{ type: "warn", minutes: 5, about: "The server restarts" } as Step] : []),
          { type: "backup" },
          { type: "restart" },
        ],
      },
    ),
    t("backups", "Back up every 6 hours", "A copy of the world four times a day.", {
      name: "Back up every 6 hours",
      when: { type: "every", minutes: 360, from: null, until: null, days: null },
      steps: [{ type: "backup" }],
    }),
    t(
      "update",
      "Update overnight",
      "At 5 AM: the newest build of its version, undone if it fails.",
      {
        name: "Update overnight",
        only_when_running: false,
        when: daily("05:00"),
        steps: [{ type: "update_server" }],
      },
    ),
    ...(counts
      ? [
          t(
            "empty_backup",
            "Back up when everyone leaves",
            "Once nobody's been on for 10 minutes, so each session is saved.",
            {
              name: "Back up when everyone leaves",
              when: { type: "empty", minutes: 10 },
              steps: [{ type: "backup" }],
            },
          ),
        ]
      : []),
    t(
      "bedtime",
      "Stop at night",
      warn ? "At 11 PM: warns players, then stops the server." : "At 11 PM: stops the server.",
      {
        name: "Stop at night",
        when: daily("23:00"),
        steps: [
          ...(warn ? [{ type: "warn", minutes: 5, about: "The server stops" } as Step] : []),
          { type: "stop" },
        ],
      },
    ),
    t("morning", "Start in the morning", "At 8 AM: starts the server if it's off.", {
      name: "Start in the morning",
      only_when_running: false,
      when: daily("08:00"),
      steps: [{ type: "start" }],
    }),
    ...(counts
      ? [
          t("empty_restart", "Restart when it's quiet", "At 4 AM, but only if nobody's playing.", {
            name: "Restart when it's quiet",
            players: "none",
            when: daily("04:00"),
            steps: [{ type: "restart" }],
          }),
        ]
      : []),
    ...(warn
      ? [
          t(
            "announce",
            "Announce every 30 minutes",
            "A message in chat while people are playing.",
            {
              name: "Announce every 30 minutes",
              players: "some",
              when: { type: "every", minutes: 30, from: null, until: null, days: null },
              steps: [say("Thanks for playing!")],
            },
          ),
          t(
            "after_start",
            "Run commands after it starts",
            "Each time it's up: game rules, a hello.",
            {
              name: "Run commands after it starts",
              only_when_running: false,
              when: { type: "started" },
              steps: [say("The server is up.")],
            },
          ),
        ]
      : []),
  ];
  return { templates: list, can_announce: warn, counts_players: counts };
}

// The backup frequency -----------------------------------------------------------------
// Like the engine: "every N hours" is the server's one plain "Automatic backup" schedule.

/** Backs up and does nothing that restarts or stops the server. */
export function isBackup(s: Pick<Spec, "steps">): boolean {
  return (
    s.steps.some((x) => x.type === "backup") &&
    !s.steps.some((x) => x.type === "restart" || x.type === "stop")
  );
}

/** Only a backup, every so many minutes: what the setting makes, changes and removes. */
function isPlainBackup(s: Pick<Spec, "steps" | "when">): boolean {
  return s.steps.length === 1 && s.steps[0]?.type === "backup" && s.when.type === "every";
}

/** How often it backs up by itself, in hours, from its enabled backup-only schedules. */
export function backupEveryHours(all: View[]): number | null {
  let min: number | null = null;
  for (const s of all) {
    if (!s.enabled || !isBackup(s)) continue;
    const w = s.when;
    const hours =
      w.type === "every"
        ? Math.max(1, Math.ceil(w.minutes / 60))
        : w.type === "daily" || w.type === "monthly" || w.type === "cron"
          ? 24
          : null;
    if (hours != null && (min == null || hours < min)) min = hours;
  }
  return min;
}

/** When the next of those runs (RFC 3339). */
export function nextBackup(all: View[]): string | null {
  const next = all
    .filter((s) => s.enabled && isBackup(s) && s.next_run)
    .map((s) => s.next_run as string)
    .sort();
  return next[0] ?? null;
}

/**
 * Sets the frequency: one "Automatic backup" every `hours` (1 to 24), or none for null or 0.
 * Changes the one there rather than adding another, removes extras, and turns other
 * backup-only schedules off so what's shown is what was set.
 */
export function setBackupEvery(all: View[], hours: number | null, newId: string): View[] {
  const h = hours && hours > 0 ? Math.min(hours, 24) : null;
  const name = (n: number) => (n >= 24 ? "Daily backup" : "Automatic backup");
  let kept = false;
  const out: View[] = [];
  for (const s of all) {
    if (isPlainBackup(s)) {
      if (h == null || kept) continue;
      kept = true;
      const when: When = { type: "every", minutes: h * 60, from: null, until: null, days: null };
      const renamed = s.name === "Automatic backup" || s.name === "Daily backup";
      out.push(
        view({ ...s, id: s.id ?? "", when, enabled: true, name: renamed ? name(h) : s.name }, s),
      );
    } else if (isBackup(s) && s.enabled) {
      out.push(view({ ...s, id: s.id ?? "", enabled: false }, s));
    } else out.push(s);
  }
  if (h != null && !kept)
    out.push(
      view({
        ...base,
        id: newId,
        name: name(h),
        when: { type: "every", minutes: h * 60, from: null, until: null, days: null },
        steps: [{ type: "backup" }],
      }),
    );
  return out;
}
