// Small pieces the Network tab's sections share: copying an address, and a status mark.
import { CheckCircle2, Circle, Copy, TriangleAlert, XCircle } from "lucide-react";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";

export function copy(text: string) {
  void navigator.clipboard.writeText(text).then(() => toast.success("Copied", text));
}

/** An address you click to copy. */
export function Address({
  value,
  size = "md",
  className,
}: {
  value: string;
  size?: "sm" | "md" | "lg";
  className?: string;
}) {
  return (
    <button
      type="button"
      onClick={() => copy(value)}
      className={cn(
        "group inline-flex max-w-full items-center gap-2 rounded-md border bg-sunken font-mono transition-colors hover:border-brand/50",
        size === "lg" && "px-3.5 py-2 text-lg font-semibold",
        size === "md" && "px-3 py-1.5 text-sm",
        size === "sm" && "px-2 py-0.5 text-xs",
        className,
      )}
      title="Copy"
      aria-label={`Copy ${value}`}
    >
      <span className="truncate selectable">{value}</span>
      <Copy
        className={cn(
          "shrink-0 text-muted-foreground group-hover:text-foreground",
          size === "lg" ? "size-4" : "size-3.5",
        )}
      />
    </button>
  );
}

export type Status = "ok" | "warn" | "fail" | "skipped" | "off";

/** A check mark, a warning, a cross or an empty circle. */
export function StatusIcon({ status, className }: { status: string; className?: string }) {
  const c = cn("size-4 shrink-0", className);
  if (status === "ok") return <CheckCircle2 className={cn(c, "text-ok")} aria-label="Works" />;
  if (status === "warn")
    return <TriangleAlert className={cn(c, "text-warn-text")} aria-label="Warning" />;
  if (status === "fail") return <XCircle className={cn(c, "text-danger")} aria-label="Problem" />;
  return <Circle className={cn(c, "text-muted-foreground/50")} aria-label="Not checked" />;
}

/** A coloured dot and a few words. */
export function StatusLine({ status, children }: { status: Status; children: React.ReactNode }) {
  return (
    <span className="flex items-center gap-1.5 text-xs">
      <span
        className={cn(
          "size-1.5 shrink-0 rounded-full",
          status === "ok" && "bg-ok",
          status === "warn" && "bg-warn",
          status === "fail" && "bg-danger",
          (status === "skipped" || status === "off") && "bg-muted-foreground/40",
        )}
      />
      <span className={cn(status === "off" || status === "skipped" ? "text-muted-foreground" : "")}>
        {children}
      </span>
    </span>
  );
}

/** Scrolls to a section of the tab. */
export function scrollTo(id: string) {
  document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
}
