// "Export server": the server's folder and settings as one .zip that "Import" takes on
// another computer. The engine packs it in the background (a transfer, with progress);
// on this computer it writes straight to where the save dialog said, and from a machine
// elsewhere the .zip comes back in pieces. Opened from the server's ⋯ menu and its
// Settings, so the dialog lives once in the window (the menu is gone once clicked).
import { CheckCircle2, FileArchive } from "lucide-react";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { bytes, isUp } from "@/lib/format";
import type { Machine } from "@/lib/machine";
import { inDesktop } from "@/lib/raptr";
import { pickSavePath, saveAs } from "@/lib/save";
import { base64Length, PIECE } from "@/lib/transfer";
import type { ServerSummary } from "@/lib/types";

type Target = { machine: Machine; server: ServerSummary };

let open: Target | null = null;
const listeners = new Set<() => void>();
function set(next: Target | null) {
  open = next;
  for (const l of listeners) l();
}

/** Opens "Export server" for `server` on `machine`. */
export function openExport(machine: Machine, server: ServerSummary): void {
  set({ machine, server });
}

/** The name the .zip gets, as the engine names it. */
export function exportName(name: string): string {
  const clean = name
    .trim()
    .replace(/[^\p{L}\p{N} ._()-]/gu, "-")
    .replace(/^[.\s]+|[.\s]+$/g, "");
  return `${clean || "server"}.zip`;
}

/** Minecraft: Java Edition pauses saving while it's copied; other games are stopped first. */
const pausesSaving = (s: ServerSummary) => s.game === "Minecraft: Java Edition";

type Phase =
  | { step: "ready" }
  | { step: "packing"; done: number; total: number | null }
  | { step: "downloading"; done: number; total: number }
  | { step: "done"; where: string | null; size: number }
  | { step: "failed"; error: string };

/** Where "Export server" lives (once, in the window). */
export function ExportDialogs() {
  const target = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => open,
  );
  if (!target) return null;
  return (
    <ExportDialog
      key={`${target.machine.id}/${target.server.id}`}
      {...target}
      onClose={() => set(null)}
    />
  );
}

function ExportDialog({ machine, server, onClose }: Target & { onClose: () => void }) {
  const { raptr } = machine;
  const [phase, setPhase] = useState<Phase>({ step: "ready" });
  const job = useRef<number | null>(null);
  const stopped = useRef(false);
  const running = isUp(server.state);
  const blocked = running && !pausesSaving(server);
  const working = phase.step === "packing" || phase.step === "downloading";
  const name = exportName(server.name);
  // On this computer's desktop app the engine writes where the save dialog says.
  const direct = inDesktop && !machine.remote;

  useEffect(
    () => () => {
      stopped.current = true;
    },
    [],
  );

  async function run() {
    stopped.current = false;
    try {
      const path = direct ? await pickSavePath(name) : null;
      if (direct && !path) return;
      const save = direct ? null : await saveAs(name);
      if (!direct && !save) return;
      setPhase({ step: "packing", done: 0, total: null });
      const started = await raptr.call("server_export", { id: server.id, path });
      job.current = started.job;
      const finished = await follow(started.job);
      if (!finished) return;
      if (direct) {
        setPhase({ step: "done", where: finished.path, size: finished.done });
        return;
      }
      // From a machine elsewhere: the .zip comes back in pieces.
      const reference = finished.path ?? "";
      let offset = 0;
      let size = 0;
      setPhase({ step: "downloading", done: 0, total: finished.done });
      for (;;) {
        if (stopped.current) return;
        const chunk = await raptr.call("export_download", {
          id: server.id,
          export: reference,
          offset,
          length: PIECE,
        });
        await save?.write(chunk.data, offset);
        offset += base64Length(chunk.data);
        size = chunk.size;
        setPhase({ step: "downloading", done: offset, total: chunk.size });
        if (chunk.eof || chunk.data.length === 0) break;
      }
      setPhase({ step: "done", where: save?.finish() ?? null, size });
    } catch (e) {
      setPhase({ step: "failed", error: message(e) });
    }
  }

  /** Watches the export until it ends; its transfer when done, null if it stopped. */
  async function follow(number: number) {
    for (;;) {
      await new Promise((r) => setTimeout(r, 400));
      const list = await raptr.call("transfers_list", { id: server.id });
      const t = list.find((j) => j.job === number);
      if (!t) throw new Error("The export stopped without saying why. Try again.");
      if (t.state === "running") {
        if (!stopped.current) setPhase({ step: "packing", done: t.done, total: t.total });
        continue;
      }
      if (t.state === "done") return t;
      if (t.state === "cancelled") {
        setPhase({ step: "ready" });
        return null;
      }
      throw new Error(t.error ?? "The export didn't finish.");
    }
  }

  async function stop() {
    stopped.current = true;
    if (phase.step === "packing" && job.current !== null)
      await raptr
        .call("transfer_cancel", { id: server.id, job: job.current })
        .catch((e) => toast.error("Couldn't stop it", message(e)));
    setPhase({ step: "ready" });
  }

  const pct =
    phase.step === "packing" || phase.step === "downloading"
      ? phase.total
        ? Math.min(100, Math.round((phase.done / phase.total) * 100))
        : null
      : null;

  return (
    <Dialog open onOpenChange={(o) => !o && !working && onClose()}>
      <DialogContent className="sm:max-w-md" showCloseButton={!working}>
        <DialogHeader>
          <DialogTitle>Export {server.name}</DialogTitle>
          <DialogDescription>
            One .zip with its folder and settings. On the other computer, add it with New server →
            Import.
          </DialogDescription>
        </DialogHeader>

        {phase.step === "ready" && (
          <div className="flex flex-col gap-2 text-sm text-pretty">
            {blocked ? (
              <p className="rounded-md border border-warn/40 bg-warn-wash px-3 py-2">
                Stop the server first: its files change while it runs.
              </p>
            ) : running ? (
              <p className="rounded-md border px-3 py-2 text-muted-foreground">
                It keeps running: Raptr pauses saving while it copies the files. Stopping it first
                is safest.
              </p>
            ) : null}
            <p className="text-xs text-muted-foreground">
              Worlds, plugins, mods and configs are all in it. Caches Minecraft rebuilds by itself
              are left out. Nothing that runs by itself or opens it to the internet is turned on
              when it's imported.
            </p>
          </div>
        )}

        {(phase.step === "packing" || phase.step === "downloading") && (
          <div className="flex flex-col gap-1.5" aria-live="polite">
            <div className="flex items-center justify-between text-sm">
              <span>{phase.step === "packing" ? "Packing the files…" : "Downloading…"}</span>
              {pct !== null && (
                <span className="font-mono text-xs text-muted-foreground tabular-nums">{pct}%</span>
              )}
            </div>
            <div
              className="h-1.5 overflow-hidden rounded-full bg-muted"
              role="progressbar"
              aria-label={phase.step === "packing" ? "Packing" : "Downloading"}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={pct ?? undefined}
            >
              <div
                className="h-full w-full origin-left rounded-full bg-brand transition-transform duration-300 ease-out"
                style={{ transform: `scaleX(${(pct ?? 0) / 100})` }}
              />
            </div>
            <p className="font-mono text-xs text-muted-foreground tabular-nums">
              {bytes(phase.done)}
              {phase.total ? ` of ${bytes(phase.total)}` : ""}
            </p>
          </div>
        )}

        {phase.step === "done" && (
          <div className="flex items-start gap-2.5 text-sm" role="status">
            <CheckCircle2 className="mt-0.5 size-4 shrink-0 text-ok" aria-hidden="true" />
            <div className="min-w-0">
              <p>Exported ({bytes(phase.size)}).</p>
              <p
                className="truncate font-mono text-xs text-muted-foreground"
                title={phase.where ?? ""}
              >
                {phase.where ?? `${name}, in your downloads`}
              </p>
            </div>
          </div>
        )}

        {phase.step === "failed" && (
          <p className="text-sm text-danger" role="alert">
            {phase.error}
          </p>
        )}

        <DialogFooter>
          {working ? (
            <Button variant="outline" onClick={() => void stop()}>
              Stop
            </Button>
          ) : phase.step === "done" ? (
            <Button onClick={onClose}>Done</Button>
          ) : (
            <>
              <Button variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button disabled={blocked} onClick={() => void run()}>
                <FileArchive data-icon="inline-start" />
                {phase.step === "failed" ? "Try again" : inDesktop ? "Export…" : "Export"}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
