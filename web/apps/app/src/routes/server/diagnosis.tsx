import { AlertTriangle, ChevronDown, Network, Share2, Sparkles, Wrench } from "lucide-react";
import { useState } from "react";
import { ShareLogDialog } from "@/components/share-log";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { Link } from "@/lib/link";
import { type Machine, useCan, useMachine } from "@/lib/machine";
import type { Diagnosis } from "@/lib/types";
import { useAction } from "@/lib/use-action";

/** What went wrong, in words, with the fix Raptr can apply, Ask AI, and the lines
 *  that show it. */
export function DiagnosisBanner({ id, diagnosis }: { id: string; diagnosis: Diagnosis }) {
  const machine = useMachine();
  const { raptr } = machine;
  const [open, setOpen] = useState(false);
  const canShare = useCan()("share_log", id);
  const [sharing, setSharing] = useState(false);
  const fix = useAction({
    run: () => raptr.call("apply_fix", { id }),
    done: (r) => r.message,
    failed: "Couldn't fix it",
    refresh: [
      ["server", id],
      ["server-settings", id],
    ],
  });
  return (
    <div
      role="alert"
      className="shrink-0 border-b border-danger/30 bg-danger-wash px-6 py-3 max-md:px-4"
    >
      <div className="flex items-start gap-3">
        <AlertTriangle className="mt-0.5 size-4 shrink-0 text-danger" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">{diagnosis.title}</p>
          <p className="mt-0.5 text-sm text-pretty text-muted-foreground">
            {diagnosis.explanation}
          </p>
          {diagnosis.details.length > 0 && (
            <>
              <button
                type="button"
                className="mt-1.5 inline-flex items-center gap-1 font-mono text-[0.6875rem] tracking-wider text-muted-foreground uppercase hover:text-foreground"
                onClick={() => setOpen(!open)}
                aria-expanded={open}
              >
                <ChevronDown className={open ? "size-3 rotate-180" : "size-3"} /> The lines that
                show it
              </button>
              {open && (
                <pre className="mt-2 max-h-40 overflow-auto rounded-md bg-terminal p-2 font-mono text-xs text-terminal-text selectable">
                  {diagnosis.details.join("\n")}
                </pre>
              )}
            </>
          )}
        </div>
        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
          {canShare && (
            <Button variant="outline" size="sm" onClick={() => setSharing(true)}>
              <Share2 data-icon="inline-start" /> Share log
            </Button>
          )}
          {!machine.remote && (
            <Button variant="outline" size="sm" onClick={() => void askAi(machine, id)}>
              <Sparkles data-icon="inline-start" /> Ask AI
            </Button>
          )}
          {/* A taken port Raptr can't fix by itself: the ports are on the Network tab. */}
          {!diagnosis.fix && /\bport\b/i.test(diagnosis.title) && (
            <Button
              size="sm"
              nativeButton={false}
              render={<Link to="/servers/$id/$tab" params={{ id, tab: "network" }} />}
            >
              <Network data-icon="inline-start" /> Change the port
            </Button>
          )}
          {diagnosis.fix && (
            <Button size="sm" onClick={() => fix.mutate()} disabled={fix.isPending}>
              <Wrench data-icon="inline-start" /> {diagnosis.fix_label ?? "Fix it"}
            </Button>
          )}
        </div>
      </div>
      {canShare && <ShareLogDialog id={id} open={sharing} onClose={() => setSharing(false)} />}
    </div>
  );
}

/** Opens the preferred AI assistant (Claude Code, Codex, Gemini CLI…) in the server's
 *  folder, asking about its problem or `question`. */
export async function askAi(machine: Machine, id: string, question?: string) {
  try {
    const r = await machine.raptr.call("ask_ai", { id, question: question ?? null });
    toast.success(`Opened ${r.opened}`, "It's in a terminal, with the server's folder and log.");
  } catch (e) {
    toast.error("Couldn't open an AI assistant", message(e));
    void machine.queryClient.invalidateQueries({ queryKey: ["tools"] });
  }
}
