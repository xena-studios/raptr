import { AlertTriangle, ChevronDown } from "lucide-react";
import { useState } from "react";
import type { Diagnosis } from "@/lib/types";

/** What went wrong, in words, with the lines that show it. */
export function DiagnosisBanner({ diagnosis }: { id: string; diagnosis: Diagnosis }) {
  const [open, setOpen] = useState(false);
  return (
    <div role="alert" className="shrink-0 border-b border-danger/30 bg-danger-wash px-6 py-3">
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
                className="mt-1.5 inline-flex items-center gap-1 font-mono text-[0.65rem] tracking-wider text-muted-foreground uppercase hover:text-foreground"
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
      </div>
    </div>
  );
}
