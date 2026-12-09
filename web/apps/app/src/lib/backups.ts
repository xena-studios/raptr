// Backups in words: which ones are kept, where they are, and the presets for keeping.
import type { BackupsOverviewResult } from "@raptr/protocol";

export type Retention = BackupsOverviewResult["keep"];

/** The rules people pick from; anything else is "Custom". */
export const RETENTION_PRESETS: { id: string; label: string; line: string; keep: Retention }[] = [
  {
    id: "few",
    label: "Just the latest",
    line: "Little space, a short way back.",
    keep: { last: 5, daily: 0, weekly: 0, monthly: 0 },
  },
  {
    id: "balanced",
    label: "Balanced",
    line: "Recent ones, then a day back for a week, a week back for a month.",
    keep: { last: 6, daily: 7, weekly: 4, monthly: 0 },
  },
  {
    id: "history",
    label: "Long history",
    line: "Months back, for when something's noticed late.",
    keep: { last: 12, daily: 14, weekly: 8, monthly: 12 },
  },
];

export const sameRetention = (a: Retention, b: Retention) =>
  a.last === b.last && a.daily === b.daily && a.weekly === b.weekly && a.monthly === b.monthly;

export function presetOf(r: Retention): string {
  return RETENTION_PRESETS.find((p) => sameRetention(p.keep, r))?.id ?? "custom";
}

const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/** "The newest 6, one a day for 7 days and one a week for 4 weeks." */
export function retentionWords(r: Retention): string {
  const parts = [`the newest ${r.last}`];
  if (r.daily) parts.push(`one a day for ${plural(r.daily, "day", "days")}`);
  if (r.weekly) parts.push(`one a week for ${plural(r.weekly, "week", "weeks")}`);
  if (r.monthly) parts.push(`one a month for ${plural(r.monthly, "month", "months")}`);
  const text =
    parts.length === 1 ? (parts[0] ?? "") : `${parts.slice(0, -1).join(", ")} and ${parts.at(-1)}`;
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}.`;
}

/** How far back the rules reach, roughly: "about 4 weeks back". */
export function reachWords(r: Retention, everyHours: number | null): string {
  if (r.monthly) return `about ${plural(r.monthly, "month", "months")} back`;
  if (r.weekly) return `about ${plural(r.weekly, "week", "weeks")} back`;
  if (r.daily) return `about ${plural(r.daily, "day", "days")} back`;
  if (everyHours) {
    const hours = r.last * everyHours;
    return hours >= 48 ? `about ${Math.round(hours / 24)} days back` : `about ${hours} hours back`;
  }
  return `${plural(r.last, "backup", "backups")} back`;
}

/** "in 4 h 12 m", "in 35 m". */
export function untilWords(iso: string | null | undefined, now = Date.now()): string | null {
  if (!iso) return null;
  const ms = Date.parse(iso) - now;
  if (Number.isNaN(ms)) return null;
  if (ms <= 60_000) return "any moment";
  const mins = Math.round(ms / 60_000);
  if (mins < 60) return `in ${mins} m`;
  const h = Math.floor(mins / 60);
  const m = mins % 60;
  if (h < 48) return m ? `in ${h} h ${m} m` : `in ${h} h`;
  return `in ${Math.round(h / 24)} days`;
}

/** "Today", "Yesterday", "Monday", "Dec 1". */
export function dayLabel(iso: string, now = new Date()): string {
  const d = new Date(iso);
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const days = Math.round((start(now) - start(d)) / 86_400_000);
  if (days === 0) return "Today";
  if (days === 1) return "Yesterday";
  if (days < 7) return d.toLocaleDateString(undefined, { weekday: "long" });
  return d.toLocaleDateString(undefined, {
    month: "short",
    day: "numeric",
    ...(d.getFullYear() !== now.getFullYear() ? { year: "numeric" } : {}),
  });
}

export const timeOf = (iso: string) =>
  new Date(iso).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
