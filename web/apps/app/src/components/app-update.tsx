import { ArrowUpCircle } from "lucide-react";
import { useSyncExternalStore } from "react";
import { useConfirm } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { megabytes } from "@/lib/format";
import { type AppUpdate, installUpdate, type Progress } from "@/lib/updates";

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

/** The sidebar's update button, beside Settings, when a newer Raptr is out. */
export function UpdateButton({ update }: { update: AppUpdate }) {
  const { install, busy, status } = useInstallUpdate();
  return (
    <button
      type="button"
      disabled={busy}
      onClick={() => void install(update)}
      title={`Raptr ${update.version} is out (you have ${update.current}). Update and restart.`}
      className="ml-auto flex h-7 min-w-0 items-center gap-1.5 rounded-full border border-brand/40 bg-brand-wash px-2.5 text-xs font-medium text-foreground transition-colors hover:border-brand/70 disabled:opacity-80"
    >
      <ArrowUpCircle className="size-3.5 shrink-0 text-brand" />
      <span className="truncate">{busy ? status : `Update to ${update.version}`}</span>
    </button>
  );
}
