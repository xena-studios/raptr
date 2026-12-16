import { Link } from "@tanstack/react-router";
import { TriangleAlert } from "lucide-react";
import { buttonVariants } from "@/components/ui/button";

export function NotFound() {
  return (
    <div className="grid h-full place-items-center p-8 max-md:p-4">
      <div className="flex max-w-sm flex-col items-center text-center">
        <h1 className="text-xl font-semibold tracking-tight text-balance">Nothing here</h1>
        <p className="mt-2 text-sm text-pretty text-muted-foreground">
          That server or screen doesn't exist (any more). It may have been deleted, or the link is
          old.
        </p>
        <Link to="/" className={`${buttonVariants({ variant: "outline" })} mt-5`}>
          Back to your servers
        </Link>
      </div>
    </div>
  );
}

export function Crashed({ error, reset }: { error: unknown; reset: () => void }) {
  const text = error instanceof Error ? error.message : String(error);
  return (
    <div className="grid h-full place-items-center p-8">
      <div className="max-w-md">
        <h1 className="flex items-center gap-2 text-xl font-semibold tracking-tight">
          <TriangleAlert className="size-5 shrink-0 text-danger" aria-hidden="true" />
          This screen hit a bug
        </h1>
        <p className="mt-2 text-sm text-muted-foreground">
          Your servers are fine: they run in the engine, not in this window. The error is in Raptr's
          log.
        </p>
        <pre className="mt-3 max-h-40 overflow-auto rounded-md bg-terminal p-3 font-mono text-xs text-terminal-text selectable">
          {text}
        </pre>
        <button
          type="button"
          className={`${buttonVariants({ variant: "outline" })} mt-4`}
          onClick={reset}
        >
          Try again
        </button>
      </div>
    </div>
  );
}
