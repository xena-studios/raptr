import type { ReactNode } from "react";
import { cn } from "@/lib/cn";
import { inDesktop } from "@/lib/raptr";

/** The top of a screen, shaped like a server's header: its title, a line about it, and
 *  its actions on the right, over a rule. It moves the window, and its title row makes
 *  room for the window buttons while the sidebar is folded away. */
export function ScreenHeader({
  title,
  children,
  actions,
}: {
  title: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region="deep"
      className={cn("shrink-0 border-b px-6 pb-4 max-md:px-4", inDesktop ? "pt-3" : "pt-5")}
    >
      {/* The title keeps a basis of its own, so on a narrow window the actions always sit
          under it (not beside it on one load and under it on the next, as fonts arrive). */}
      <div className="title-row flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
        <div className="min-w-0 flex-[1_1_16rem]">
          <h1 className="truncate text-xl font-semibold tracking-tight">{title}</h1>
          {children && <p className="mt-0.5 text-sm text-muted-foreground">{children}</p>}
        </div>
        {actions && <div className="flex shrink-0 items-center gap-1.5">{actions}</div>}
      </div>
    </header>
  );
}

/** A heading inside a screen's content: an eyebrow, a title, what it's for, and its actions on the right.
 */
export function PageHeader({
  eyebrow,
  title,
  children,
  actions,
}: {
  eyebrow?: ReactNode;
  title: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
}) {
  return (
    <header
      data-tauri-drag-region="deep"
      className="flex flex-wrap items-end justify-between gap-4"
    >
      <div className="min-w-0">
        {eyebrow && (
          <p className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
            {eyebrow}
          </p>
        )}
        <h1 className="mt-1 truncate text-2xl font-semibold tracking-tight">{title}</h1>
        {children && <p className="mt-1 text-sm text-muted-foreground">{children}</p>}
      </div>
      {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
    </header>
  );
}

/** A titled block on a screen. */
export function Section({
  title,
  description,
  actions,
  children,
  className,
}: {
  title?: ReactNode;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("flex flex-col gap-3", className)}>
      {(title || actions) && (
        <div className="flex items-end justify-between gap-4">
          <div>
            {title && <h2 className="text-base font-semibold">{title}</h2>}
            {description && (
              <p className="mt-0.5 text-sm text-pretty text-muted-foreground">{description}</p>
            )}
          </div>
          {actions && <div className="flex items-center gap-2">{actions}</div>}
        </div>
      )}
      {children}
    </section>
  );
}

/** A label and its value, in a grid of facts. */
export function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="mt-1 truncate text-sm selectable">{children}</dd>
    </div>
  );
}
