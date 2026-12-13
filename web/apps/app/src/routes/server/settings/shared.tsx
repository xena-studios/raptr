// What the settings parts share: saving a change, and a titled part the side list can
// go to.
import type { Methods, ServerSettingsResult } from "@raptr/protocol";
import type { ReactNode } from "react";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";

export type Settings = ServerSettingsResult;
export type Change = Omit<Methods["server_settings_set"]["params"], "id">;

/** Saves a change; the page shows the engine's answer straight away. */
export function useChange(id: string, done?: string) {
  const { raptr, q, queryClient } = useMachine();
  return useAction({
    run: (change: Change) => raptr.call("server_settings_set", { id, ...change }),
    done,
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.serverSettings(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["server", id] });
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
    },
  });
}

/** A part of the page, with a heading the side list goes to. */
export function Part({
  id,
  title,
  description,
  actions,
  children,
  className,
}: {
  id: string;
  title: string;
  description?: ReactNode;
  actions?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section
      id={id}
      aria-labelledby={`${id}-title`}
      className={cn("flex scroll-mt-6 flex-col gap-3", className)}
    >
      <div className="flex items-end justify-between gap-4">
        <div>
          <h2 id={`${id}-title`} className="text-base font-semibold">
            {title}
          </h2>
          {description && (
            <p className="mt-0.5 text-sm text-pretty text-muted-foreground">{description}</p>
          )}
        </div>
        {actions && <div className="flex shrink-0 items-center gap-2">{actions}</div>}
      </div>
      {children}
    </section>
  );
}

/** A setting in a card: what it is on the left, its control on the right. */
export function Row({
  icon,
  label,
  help,
  children,
  className,
}: {
  icon?: ReactNode;
  label: ReactNode;
  help?: ReactNode;
  children?: ReactNode;
  className?: string;
}) {
  return (
    <div className={cn("flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3.5", className)}>
      {icon && (
        <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
          {icon}
        </span>
      )}
      <div className="min-w-48 flex-1">
        <div className="text-sm font-medium">{label}</div>
        {help && <div className="text-xs text-pretty text-muted-foreground">{help}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  );
}
