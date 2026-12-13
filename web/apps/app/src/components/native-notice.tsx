import { NATIVE_REFUSAL } from "@raptr/protocol";
import { Lock } from "lucide-react";
import { cn } from "@/lib/cn";

/** In place of what someone through Raptr Cloud can't change on a server that runs on the
 *  computer itself (its files, add-ons, game settings, Java and version). */
export function NativeNotice({ className }: { className?: string }) {
  return (
    <p
      role="note"
      className={cn(
        "flex items-start gap-2 rounded-lg border bg-sunken/60 px-3 py-2 text-sm text-muted-foreground",
        className,
      )}
    >
      <Lock className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
      <span>{NATIVE_REFUSAL}</span>
    </p>
  );
}
