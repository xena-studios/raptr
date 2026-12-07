import { ArrowUpCircle } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { megabytes } from "@/lib/format";
import { type AppUpdate, installUpdate, type Progress } from "@/lib/updates";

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
  const [progress, setProgress] = useState<Progress | null>(null);
  const [busy, setBusy] = useState(false);
  async function install(update: AppUpdate) {
    const ok = await confirm({
      title: `Update to Raptr ${update.version}?`,
      description:
        "Raptr downloads it, stops your running servers so they can save, installs it and opens again. The servers start again by themselves.",
      confirm: "Update and restart",
    });
    if (!ok) return;
    setBusy(true);
    try {
      await installUpdate(setProgress);
    } catch (e) {
      toast.error("Couldn't update", message(e));
      setBusy(false);
      setProgress(null);
    }
  }
  return { install, busy, status: describe(progress) };
}

/** The sidebar's notice when a newer Raptr is out. */
export function UpdateNotice({ update }: { update: AppUpdate }) {
  const { install, busy, status } = useInstallUpdate();
  return (
    <button
      type="button"
      disabled={busy}
      onClick={() => void install(update)}
      className="flex w-full items-center gap-2 rounded-md bg-brand-wash px-2 py-1.5 text-left text-sm text-foreground transition-colors hover:bg-brand-wash/70 disabled:opacity-80"
    >
      <ArrowUpCircle className="size-4 shrink-0 text-brand" />
      <span className="min-w-0 flex-1 truncate">
        {busy ? status : `Update to ${update.version}`}
      </span>
    </button>
  );
}
