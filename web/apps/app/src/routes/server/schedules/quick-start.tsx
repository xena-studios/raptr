// Ready-made schedules to start from: pick one, change what you like, save.
import { PencilLine } from "lucide-react";
import { cn } from "@/lib/cn";
import { CATEGORY, category, type Kit, mainIcon, type Spec } from "./model";

export function QuickStart({
  kit,
  onPick,
  taken,
}: {
  kit: Kit;
  onPick: (s: Spec | null) => void;
  /** Names already in use, so a template that's been added says so. */
  taken: string[];
}) {
  return (
    <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
      {kit.templates.map((t) => {
        const Icon = mainIcon(t.schedule.steps);
        const added = taken.includes(t.schedule.name);
        return (
          <li key={t.key}>
            <button
              type="button"
              onClick={() => onPick({ ...t.schedule, id: null })}
              className="flex h-full w-full items-start gap-3 rounded-lg border bg-card p-3 text-left transition-colors hover:border-brand/50 hover:bg-muted/40"
            >
              <span
                className={cn(
                  "grid size-8 shrink-0 place-items-center rounded-md",
                  CATEGORY[category(t.schedule.steps)].tile,
                )}
              >
                <Icon className="size-4" />
              </span>
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className="text-sm font-medium">
                  {t.title}
                  {added && (
                    <span className="ml-1.5 text-xs font-normal text-muted-foreground">
                      · added
                    </span>
                  )}
                </span>
                <span className="text-xs text-pretty text-muted-foreground">{t.description}</span>
              </span>
            </button>
          </li>
        );
      })}
      <li>
        <button
          type="button"
          onClick={() => onPick(null)}
          className="flex h-full w-full items-start gap-3 rounded-lg border border-dashed p-3 text-left transition-colors hover:border-brand/50 hover:bg-muted/40"
        >
          <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
            <PencilLine className="size-4" />
          </span>
          <span className="flex flex-col gap-0.5">
            <span className="text-sm font-medium">Start from scratch</span>
            <span className="text-xs text-muted-foreground">
              Any timing, any steps, in any order.
            </span>
          </span>
        </button>
      </li>
    </ul>
  );
}
