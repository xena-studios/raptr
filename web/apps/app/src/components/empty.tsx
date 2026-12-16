import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Busy, LinesSkeleton } from "@/components/skeleton";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";

/** Nothing here yet: what this place is for, and the way to fill it. */
export function Empty({
  icon: Icon,
  title,
  children,
  action,
  className,
}: {
  icon?: LucideIcon;
  title: string;
  children?: ReactNode;
  action?: ReactNode;
  className?: string;
}) {
  return (
    <div
      className={cn(
        "flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed px-6 py-12 text-center",
        className,
      )}
    >
      {Icon && (
        <span className="mb-1 grid size-10 place-items-center rounded-md bg-muted text-muted-foreground">
          <Icon className="size-5" aria-hidden="true" />
        </span>
      )}
      <p className="font-medium">{title}</p>
      {children && (
        <div className="max-w-md text-sm text-pretty text-muted-foreground">{children}</div>
      )}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

/** Something failed to load: what, and a way to try again. */
export function Failed({ error, retry }: { error: unknown; retry?: () => void }) {
  const text = error instanceof Error ? error.message : String(error);
  return (
    <div role="alert" className="rounded-lg border border-danger/40 bg-danger-wash p-4 text-sm">
      <p className="font-medium text-danger">That didn't load</p>
      <p className="mt-1 text-muted-foreground selectable">{text}</p>
      {retry && (
        <Button type="button" variant="outline" size="sm" onClick={retry} className="mt-3">
          Try again
        </Button>
      )}
    </div>
  );
}

/**
 * Something on its way. Shows only after a moment, so a quick load never flashes it. With
 * a `label` it says what's happening ("Signing you in"); without one it's a few lines of
 * placeholder text. Screens that know their shape use components/skeleton.tsx instead.
 */
export function Loading({ label }: { label?: string }) {
  if (!label) return <LinesSkeleton />;
  const text = label.replace(/…$/, "");
  return (
    <Busy
      label={text}
      className="flex items-center gap-2 py-8 font-mono text-xs tracking-wider text-muted-foreground uppercase"
    >
      <span aria-hidden="true" className="size-1.5 animate-pulse rounded-full bg-brand" />
      <span aria-hidden="true">{text}…</span>
    </Busy>
  );
}
