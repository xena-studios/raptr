import { Link } from "@tanstack/react-router";
import { Empty } from "@/components/empty";
import { buttonVariants } from "@/components/ui/button";

export function NotFound() {
  return (
    <div className="grid h-full place-items-center p-8">
      <Empty
        title="Nothing here"
        action={
          <Link to="/" className={buttonVariants({ variant: "outline" })}>
            Back to your servers
          </Link>
        }
      >
        That server or screen doesn't exist (any more).
      </Empty>
    </div>
  );
}

export function Crashed({ error, reset }: { error: unknown; reset: () => void }) {
  const text = error instanceof Error ? error.message : String(error);
  return (
    <div className="grid h-full place-items-center p-8">
      <div className="max-w-md">
        <p className="font-mono text-[0.7rem] tracking-[0.2em] text-danger uppercase">
          Something broke
        </p>
        <h1 className="mt-1 text-xl font-semibold">This screen hit a bug</h1>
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
