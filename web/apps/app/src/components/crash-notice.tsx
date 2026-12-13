import { useQuery } from "@tanstack/react-query";
import { Bug, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { useMachine } from "@/lib/machine";

/** Raptr closed unexpectedly last time: copy the report (nothing is sent anywhere). */
export function CrashNotice() {
  const { raptr, queryClient } = useMachine();
  const report = useQuery({
    queryKey: ["crash-report"],
    queryFn: () => raptr.call("crash_report"),
  }).data;
  if (!report?.unseen) return null;
  const dismiss = () =>
    void raptr
      .call("crash_dismiss")
      .then(() => queryClient.invalidateQueries({ queryKey: ["crash-report"] }))
      .catch((e: unknown) => toast.error("Couldn't dismiss it", message(e)));
  return (
    <div
      role="alert"
      className="flex items-center gap-3 border-b border-warn/30 bg-warn-wash px-6 py-2 text-sm"
    >
      <Bug className="size-4 shrink-0 text-warn" aria-hidden="true" />
      <span className="flex-1">
        Raptr closed unexpectedly last time. Your servers are fine. The report helps fix it; it
        stays on this computer unless you share it.
      </span>
      <Button
        size="sm"
        variant="outline"
        onClick={() =>
          void copyText(report.text, "Report copied", "Paste it into a GitHub issue.").then(
            (ok) => ok && dismiss(),
          )
        }
      >
        Copy report
      </Button>
      <Button size="icon-sm" variant="ghost" aria-label="Dismiss" onClick={dismiss}>
        <X />
      </Button>
    </div>
  );
}
