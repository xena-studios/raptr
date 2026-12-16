import { cn } from "@/lib/cn";
import { stateLabel, stateTone, type Tone } from "@/lib/format";
import type { ServerState } from "@/lib/types";

const dot: Record<Tone, string> = {
  ok: "bg-ok",
  warn: "bg-warn animate-pulse",
  danger: "bg-danger",
  idle: "bg-muted-foreground/50",
};

const text: Record<Tone, string> = {
  ok: "text-ok-text",
  warn: "text-warn-text",
  danger: "text-danger-text",
  idle: "text-muted-foreground",
};

export function StateDot({ state, className }: { state: ServerState; className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn("inline-block size-2 shrink-0 rounded-full", dot[stateTone(state)], className)}
    />
  );
}

/** The state spelled out, as on raptr.dev: `[ RUNNING ]`, in its colour. A state on its
 *  way somewhere (starting, stopping…) carries its pulsing dot as well. */
export function StateLabel({ state, busy }: { state: ServerState; busy?: string | null }) {
  const tone = stateTone(state);
  return (
    <span className={cn("chip inline-flex items-center", text[tone])}>
      {tone === "warn" && <StateDot state={state} className="mr-1.5 size-1.5" />}
      {busy ?? stateLabel[state]}
    </span>
  );
}
