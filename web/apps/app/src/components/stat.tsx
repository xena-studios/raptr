// A figure in a tile: a small label with its icon, the value, and optionally a
// sparkline of its recent history (the console's CPU and memory, Home's totals).
import type { LucideIcon } from "lucide-react";
import { Sparkline } from "@/components/sparkline";

export function Stat({
  icon: Icon,
  label,
  value,
  line,
  hint,
}: {
  icon: LucideIcon;
  label: string;
  value: string;
  line?: (number | null)[];
  hint?: string;
}) {
  return (
    <div className="relative overflow-hidden rounded-md border bg-card px-4 py-3" title={hint}>
      <p className="flex items-center gap-1.5 font-mono text-[0.6875rem] font-medium tracking-[0.08em] text-muted-foreground uppercase">
        <Icon className="size-3 text-brand" aria-hidden="true" /> {label}
      </p>
      <p className="mt-1 text-lg font-semibold tabular-nums">{value}</p>
      {line && line.length > 1 && (
        <Sparkline values={line} className="absolute right-0 bottom-0 h-10 w-1/2 text-brand/70" />
      )}
    </div>
  );
}
