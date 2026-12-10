// What the Schedules tab works with: the shapes, the kinds of step with their words and
// icons, and small helpers for making and reading schedules.
import type {
  ScheduleSaveParams,
  SchedulesListResult,
  ScheduleTemplatesResult,
} from "@raptr/protocol";
import type { LucideIcon } from "lucide-react";
import {
  Archive,
  CirclePlay,
  CircleStop,
  Clock,
  Megaphone,
  MessageSquare,
  RefreshCw,
  SquareTerminal,
  UserX,
  Zap,
} from "lucide-react";

export type Spec = ScheduleSaveParams["schedule"];
export type Step = Spec["steps"][number];
export type When = Spec["when"];
export type View = SchedulesListResult[number];
export type Kit = ScheduleTemplatesResult;
export type Day = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";

export const DAYS: Day[] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
export const WEEKDAYS: Day[] = DAYS.slice(0, 5);
export const WEEKEND: Day[] = DAYS.slice(5);

/** A step as the app offers it. "say" is a command that starts with `say `. */
export type StepKey = Step["type"] | "say";

export type StepInfo = {
  label: string;
  icon: LucideIcon;
  hint: string;
  /** What the game has to allow. */
  needs?: "announce" | "players";
};

export const STEPS: Record<StepKey, StepInfo> = {
  warn: {
    label: "Warn players",
    icon: Megaphone,
    hint: "Counts down in chat, then goes on",
    needs: "announce",
  },
  say: {
    label: "Say something",
    icon: MessageSquare,
    hint: "A message in the game's chat",
    needs: "announce",
  },
  command: { label: "Run a command", icon: SquareTerminal, hint: "Typed into the console" },
  wait: { label: "Wait", icon: Clock, hint: "Pause before the next step" },
  wait_for_empty: {
    label: "Wait until nobody's on",
    icon: UserX,
    hint: "Up to a limit, then goes on",
    needs: "players",
  },
  backup: { label: "Back up", icon: Archive, hint: "A copy of the world and settings" },
  restart: { label: "Restart", icon: RefreshCw, hint: "Stops safely and starts again" },
  stop: { label: "Stop", icon: CircleStop, hint: "Saves and shuts down" },
  start: { label: "Start", icon: CirclePlay, hint: "Starts it if it's off" },
  update_server: {
    label: "Update",
    icon: Zap,
    hint: "Newest build of its version, rolled back if it fails",
  },
};

/** The order the step picker offers them in. */
export const STEP_ORDER: StepKey[] = [
  "warn",
  "say",
  "command",
  "wait",
  "wait_for_empty",
  "backup",
  "restart",
  "stop",
  "start",
  "update_server",
];

export function stepKey(step: Step): StepKey {
  return step.type === "command" && /^say\s/i.test(step.text) ? "say" : step.type;
}

/** A new step of a kind, with a sensible start. */
export function newStep(key: StepKey, steps: Step[]): Step {
  switch (key) {
    case "say":
      return { type: "command", text: "say " };
    case "command":
      return { type: "command", text: "" };
    case "wait":
      return { type: "wait", seconds: 60 };
    case "warn": {
      // Warn about what comes next, or about the last thing in the list.
      const action = [...steps]
        .reverse()
        .find((s) => ["restart", "stop", "update_server"].includes(s.type));
      return { type: "warn", minutes: 5, about: warnAbout(action?.type) };
    }
    case "wait_for_empty":
      return { type: "wait_for_empty", max_minutes: 30 };
    default:
      return { type: key } as Step;
  }
}

export function warnAbout(type: Step["type"] | undefined): string {
  switch (type) {
    case "stop":
      return "The server stops";
    case "update_server":
      return "The server updates";
    default:
      return "The server restarts";
  }
}

/** Where steps go when added: before the action a warning or wait leads up to. */
export function insertAt(steps: Step[], step: Step): number {
  if (step.type === "warn" || step.type === "wait_for_empty") {
    const i = steps.findIndex((s) =>
      ["restart", "stop", "update_server", "backup"].includes(s.type),
    );
    if (i >= 0) return i;
  }
  return steps.length;
}

/** The kind of thing a schedule mostly does: its colour and icon. */
export type Category = "restart" | "backup" | "update" | "power" | "message";

export const CATEGORY: Record<Category, { label: string; dot: string; tile: string }> = {
  restart: { label: "Restarts", dot: "bg-brand", tile: "bg-brand-wash text-brand" },
  backup: { label: "Backups", dot: "bg-ok", tile: "bg-ok-wash text-ok-text" },
  update: { label: "Updates", dot: "bg-warn", tile: "bg-warn-wash text-warn-text" },
  power: { label: "Start and stop", dot: "bg-foreground", tile: "bg-muted text-foreground" },
  message: {
    label: "Messages and commands",
    dot: "bg-muted-foreground",
    tile: "bg-muted text-muted-foreground",
  },
};

export function category(steps: Step[]): Category {
  const has = (t: Step["type"]) => steps.some((s) => s.type === t);
  if (has("update_server")) return "update";
  if (has("restart")) return "restart";
  if (has("stop") || has("start")) return "power";
  if (has("backup")) return "backup";
  return "message";
}

export function mainIcon(steps: Step[]): LucideIcon {
  const c = category(steps);
  if (c === "power") return has(steps, "stop") ? CircleStop : CirclePlay;
  if (c === "message") {
    const first = steps.find((s) => s.type !== "wait");
    return first ? STEPS[stepKey(first)].icon : SquareTerminal;
  }
  return { restart: RefreshCw, backup: Archive, update: Zap }[c];
}

function has(steps: Step[], type: Step["type"]) {
  return steps.some((s) => s.type === type);
}

/** Set off by something happening rather than the clock. */
export function isEvent(when: When): boolean {
  return when.type === "started" || when.type === "crashed" || when.type === "empty";
}

/** Only what schedule_save takes: the list's rows also carry status, next run and the like. */
export function specOf(s: View): Spec {
  return {
    id: s.id ?? null,
    name: s.name,
    enabled: s.enabled,
    only_when_running: s.only_when_running,
    players: s.players ?? "any",
    when: s.when,
    steps: s.steps,
  };
}

export function blank(): Spec {
  return {
    name: "",
    enabled: true,
    only_when_running: true,
    players: "any",
    when: { type: "daily", time: "04:00", days: [...DAYS], more_times: [] },
    steps: [],
  };
}

/** How long the steps take at least, from the waits and warnings: "about 5 minutes". */
export function duration(steps: Step[]): string | null {
  const seconds = steps.reduce(
    (t, s) => t + (s.type === "wait" ? s.seconds : s.type === "warn" ? s.minutes * 60 : 0),
    0,
  );
  if (seconds === 0) return null;
  return `at least ${span(seconds)}`;
}

/** 90 → "1 minute 30 seconds", 7200 → "2 hours". */
export function span(seconds: number): string {
  const h = Math.floor(seconds / 3600);
  const m = Math.floor((seconds % 3600) / 60);
  const s = seconds % 60;
  const part = (n: number, unit: string) => (n ? `${n} ${unit}${n === 1 ? "" : "s"}` : "");
  return [part(h, "hour"), part(m, "minute"), part(s, "second")].filter(Boolean).join(" ");
}

/** "in 3 hours", "in 12 minutes", "in 2 days". */
export function until(iso: string, now = Date.now()): string {
  const ms = new Date(iso).getTime() - now;
  if (ms < 60_000) return "in under a minute";
  const minutes = Math.round(ms / 60_000);
  if (minutes < 60) return `in ${minutes} minute${minutes === 1 ? "" : "s"}`;
  const hours = Math.round(minutes / 60);
  if (hours < 36) return `in ${hours} hour${hours === 1 ? "" : "s"}`;
  const days = Math.round(hours / 24);
  return `in ${days} days`;
}

/** "Tue 4:00 AM", or "Today 4:00 AM" / "Tomorrow 4:00 AM". */
export function when(iso: string, now = new Date()): string {
  const d = new Date(iso);
  const time = d.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const day = new Date(d);
  day.setHours(0, 0, 0, 0);
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const diff = Math.round((day.getTime() - today.getTime()) / 86_400_000);
  if (diff === 0) return `Today ${time}`;
  if (diff === 1) return `Tomorrow ${time}`;
  if (diff < 7) return `${d.toLocaleDateString(undefined, { weekday: "short" })} ${time}`;
  return `${d.toLocaleDateString(undefined, { month: "short", day: "numeric" })} ${time}`;
}
