// Settings → About → "Remove Raptr from this computer…": what goes (the engine's
// uninstall_plan), a box to delete servers and backups too (off, with a warning and the
// size), the clean-up itself (uninstall, the same as `raptr uninstall`), then how to
// delete the app and a way out. Raptr quits at the end; the data folder, when it's to
// go, is deleted once it has.
import type { UninstallPlanResult, UninstallResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Check, Power, Trash2, TriangleAlert, X } from "lucide-react";
import { useState } from "react";
import { CheckRow } from "@/components/form";
import { Section } from "@/components/page";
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
import { bytes } from "@/lib/format";
import { inDesktop, raptr } from "@/lib/raptr";

/** Quits the app (in a browser there's nothing to quit). */
async function quitApp(): Promise<void> {
  if (!inDesktop) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("app_quit");
}

export function RemoveRaptr() {
  const [open, setOpen] = useState(false);
  return (
    <Section title="Remove Raptr">
      <div className="flex flex-wrap items-center gap-3 rounded-lg border px-4 py-3">
        <p className="min-w-0 flex-1 basis-64 text-sm text-pretty text-muted-foreground">
          Takes Raptr off this computer: the service, opening at login, Raptr in your AI tools and
          the Raptr Cloud link. Your servers and backups stay unless you choose otherwise.
        </p>
        <Button variant="outline" size="sm" onClick={() => setOpen(true)}>
          <Trash2 data-icon="inline-start" /> Remove Raptr from this computer…
        </Button>
      </div>
      {open && <RemoveDialog onClose={() => setOpen(false)} />}
    </Section>
  );
}

function RemoveDialog({ onClose }: { onClose: () => void }) {
  const plan = useQuery({
    queryKey: ["uninstall-plan"],
    queryFn: () => raptr.call("uninstall_plan"),
    gcTime: 0,
  });
  const [deleteData, setDeleteData] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<UninstallResult | null>(null);
  const remove = async () => {
    setBusy(true);
    try {
      setReport(await raptr.call("uninstall", { delete_data: deleteData, confirm: true }));
    } catch (e) {
      toast.error("Couldn't remove Raptr", message(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    // Once it's done there's no going back to the app: only quitting.
    <Dialog open onOpenChange={(o) => !o && !busy && !report && onClose()}>
      <DialogContent className="sm:max-w-lg" showCloseButton={!busy && !report}>
        {report ? (
          <Done report={report} deleted={deleteData} />
        ) : (
          <>
            <DialogHeader>
              <DialogTitle>Remove Raptr from this computer?</DialogTitle>
              <DialogDescription>
                Running servers stop first, so they save. Then this goes:
              </DialogDescription>
            </DialogHeader>
            {plan.isPending && <p className="text-muted-foreground">Looking…</p>}
            {plan.isError && (
              <p role="alert" className="text-danger-text">
                {message(plan.error)}
              </p>
            )}
            {plan.data && (
              <Plan plan={plan.data} deleteData={deleteData} setDeleteData={setDeleteData} />
            )}
            <DialogFooter>
              <Button variant="outline" disabled={busy} onClick={onClose}>
                Cancel
              </Button>
              <Button
                variant="destructive"
                disabled={busy || !plan.data}
                onClick={() => void remove()}
              >
                {busy ? "Removing…" : deleteData ? "Remove Raptr and delete data" : "Remove Raptr"}
              </Button>
            </DialogFooter>
          </>
        )}
      </DialogContent>
    </Dialog>
  );
}

function Plan({
  plan,
  deleteData,
  setDeleteData,
}: {
  plan: UninstallPlanResult;
  deleteData: boolean;
  setDeleteData: (on: boolean) => void;
}) {
  return (
    <div className="flex max-h-[55vh] flex-col gap-4 overflow-y-auto">
      {plan.remove.length > 0 ? (
        <ul aria-label="What's removed" className="flex flex-col gap-2">
          {plan.remove.map((item) => (
            <li key={`${item.kind}:${item.path ?? item.what}`} className="flex flex-col">
              <span>{item.what}</span>
              {item.path && (
                <span className="font-mono text-xs break-all text-muted-foreground selectable">
                  {item.path}
                </span>
              )}
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-muted-foreground">Raptr has nothing else set up on this computer.</p>
      )}
      {plan.data.length > 0 && (
        <div className="flex flex-col gap-2 rounded-lg border p-3">
          <CheckRow checked={deleteData} onChange={setDeleteData}>
            Also delete my servers and backups ({bytes(plan.data_bytes)})
          </CheckRow>
          {deleteData ? (
            <div
              role="alert"
              className="flex gap-2 rounded-md bg-danger/10 px-3 py-2 text-danger-text"
            >
              <TriangleAlert className="mt-0.5 size-4 shrink-0" />
              <div className="flex flex-col gap-1">
                <p>
                  Every server, world, backup and database is deleted for good, with Raptr's
                  settings. This can't be undone.
                </p>
                <ul className="flex flex-col gap-0.5">
                  {plan.data.map((item) => (
                    <li key={`${item.kind}:${item.path ?? item.what}`}>
                      {item.path ? (
                        <span className="font-mono text-xs break-all selectable">{item.path}</span>
                      ) : (
                        item.what
                      )}
                    </li>
                  ))}
                </ul>
              </div>
            </div>
          ) : (
            <p className="text-muted-foreground">
              Off: they stay in{" "}
              {plan.data
                .flatMap((item) => (item.path ? [item.path] : []))
                .map((path, i) => (
                  <span key={path}>
                    {i > 0 && " and "}
                    <span className="font-mono text-xs break-all selectable">{path}</span>
                  </span>
                ))}
              , ready if you install Raptr again.
            </p>
          )}
        </div>
      )}
    </div>
  );
}

function Done({ report, deleted }: { report: UninstallResult; deleted: boolean }) {
  const failed = report.steps.filter((s) => !s.ok);
  return (
    <>
      <DialogHeader>
        <DialogTitle>
          {failed.length ? "Raptr is mostly removed" : "Raptr is removed from this computer"}
        </DialogTitle>
        <DialogDescription>Last step: delete the app itself.</DialogDescription>
      </DialogHeader>
      <div className="flex max-h-[55vh] flex-col gap-4 overflow-y-auto">
        {report.steps.length > 0 && (
          <ul aria-label="What was done" className="flex flex-col gap-1.5">
            {report.steps.map((step) => (
              <li key={step.what} className="flex gap-2">
                {step.ok ? (
                  <Check className="mt-0.5 size-4 shrink-0 text-success" />
                ) : (
                  <X className="mt-0.5 size-4 shrink-0 text-danger" />
                )}
                <span className="min-w-0">
                  {step.what}
                  {step.error && (
                    <span className="block text-xs text-danger-text selectable">{step.error}</span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        )}
        {deleted ? (
          <p>Your servers, backups and settings are deleted as Raptr quits.</p>
        ) : (
          report.kept.length > 0 && (
            <div className="flex flex-col gap-1">
              <p>Your servers, backups and settings are still in:</p>
              {report.kept.map((path) => (
                <p key={path} className="font-mono text-xs break-all selectable">
                  {path}
                </p>
              ))}
              <p className="text-muted-foreground">Delete that to remove them too.</p>
            </div>
          )
        )}
        {report.notes.map((note) => (
          <p key={note} className="text-muted-foreground selectable">
            {note}
          </p>
        ))}
        <div className="rounded-lg border bg-card px-3 py-2">
          <p className="font-medium">To delete the app</p>
          <p className="text-muted-foreground">{report.app}</p>
        </div>
      </div>
      <DialogFooter>
        <Button onClick={() => void quitApp()}>
          <Power data-icon="inline-start" /> Quit Raptr
        </Button>
      </DialogFooter>
    </>
  );
}
