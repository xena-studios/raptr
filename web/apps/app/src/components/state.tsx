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
  ok: "text-ok",
  warn: "text-warn",
  danger: "text-danger",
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

/** The state as a word with its dot: "● Running". */
export function StateLabel({ state, busy }: { state: ServerState; busy?: string | null }) {
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 font-mono text-[0.7rem] tracking-wider uppercase",
        text[stateTone(state)],
      )}
    >
      <StateDot state={state} />
      {busy ?? stateLabel[state]}
    </span>
  );
}
