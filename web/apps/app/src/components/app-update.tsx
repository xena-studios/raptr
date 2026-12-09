import { useQuery } from "@tanstack/react-query";
import { Download, Loader2, RefreshCw } from "lucide-react";
import { useSyncExternalStore } from "react";
import { useConfirm } from "@/components/confirm";
import { Tip } from "@/components/tip";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { megabytes } from "@/lib/format";
import { q } from "@/lib/queries";
import { inDesktop } from "@/lib/raptr";
import { type AppUpdate, installUpdate, type Progress, useAppUpdate } from "@/lib/updates";

// One install at a time, whichever button started it (the sidebar or Settings).
let installing: { progress: Progress | null } | null = null;
const listeners = new Set<() => void>();
function set(next: typeof installing) {
  installing = next;
  for (const l of listeners) l();
}
function useInstalling() {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => installing,
  );
}

function describe(p: Progress | null): string {
  if (!p) return "Starting…";
  if (p.type === "stopping") return "Stopping servers…";
  if (p.type === "installing") return "Installing…";
  const done = megabytes(p.done / 1_048_576);
  return p.total ? `Downloading ${Math.round((p.done / p.total) * 100)}%` : `Downloading ${done}`;
}

/** Offers the update; installing asks first, since it restarts Raptr and its servers. */
export function useInstallUpdate() {
  const { confirm } = useConfirm();
  const now = useInstalling();
  async function install(update: AppUpdate) {
    if (installing) return;
    const ok = await confirm({
      title: `Update to Raptr ${update.version}?`,
      description:
        "Raptr downloads it, stops your running servers so they can save, installs it and opens again. The servers start again by themselves.",
      confirm: "Update and restart",
    });
    if (!ok || installing) return;
    set({ progress: null });
    try {
      await installUpdate(update.version, (progress) => set({ progress }));
    } catch (e) {
      toast.error("Couldn't update", message(e));
      set(null);
    }
  }
  return { install, busy: now !== null, status: describe(now?.progress ?? null) };
}

/** The sidebar's update control, at the right of its footer. A round button that checks
 *  for a new Raptr; when one is out it shows a download badge and installs it (asking
 *  first); while it installs it widens into a capsule with the progress. Desktop only. */
export function UpdateControl() {
  const checks = useQuery(q.settings()).data?.settings.check_for_updates !== false;
  const update = useAppUpdate(checks);
  const { install, busy, status } = useInstallUpdate();
  if (!inDesktop) return null;
  const found = update.data;

  if (busy)
    return (
      <span className="ml-auto flex h-8 min-w-0 items-center gap-2 rounded-full bg-sidebar-control px-3 text-xs text-sidebar-foreground">
        <Loader2 className="size-3.5 shrink-0 animate-spin text-brand" />
        <span className="truncate">{status}</span>
      </span>
    );

  const check = async () => {
    const r = await update.refetch();
    if (r.isError) toast.error("Couldn't check for updates", message(r.error));
    else if (!r.data) toast.success("Raptr is up to date");
  };

  return (
    <Tip
      side="top"
      label={
        found
          ? `Raptr ${found.version} is out (you have ${found.current}). Update and restart`
          : update.isFetching
            ? "Checking for updates…"
            : "Check for updates"
      }
    >
      <button
        type="button"
        aria-label={found ? `Update to Raptr ${found.version}` : "Check for updates"}
        onClick={() => (found ? void install(found) : void check())}
        disabled={update.isFetching}
        className={cn(
          "relative ml-auto grid size-8 shrink-0 place-items-center rounded-full text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground",
          found && "bg-sidebar-control text-sidebar-foreground",
        )}
      >
        {found ? (
          <>
            <Download className="size-4" />
            <span className="absolute top-1.5 right-1.5 size-1.5 rounded-full bg-brand" />
          </>
        ) : (
          <RefreshCw className={cn("size-4", update.isFetching && "animate-spin")} />
        )}
      </button>
    </Tip>
  );
}
