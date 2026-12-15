import type { LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Busy, LinesSkeleton } from "@/components/skeleton";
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
      {Icon && <Icon className="mb-1 size-6 text-muted-foreground" aria-hidden="true" />}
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
        <button
          type="button"
          onClick={retry}
          className="mt-2 font-mono text-[0.7rem] tracking-wider text-foreground uppercase underline-offset-4 hover:underline"
        >
          Try again
        </button>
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
