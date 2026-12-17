// The web app's own notes (cloud.raptr.dev): offline, before or after it knew who's signed
// in, and a new version waiting to take over.
import { useQuery } from "@tanstack/react-query";
import { RefreshCw, WifiOff } from "lucide-react";
import { useEffect, useRef } from "react";
import { Button } from "@/components/ui/button";
import { cloudQ } from "@/lib/cloud";
import { applyUpdate, useOnline, useUpdateReady } from "@/lib/pwa";
import { queryClient } from "@/lib/queries";

/** Asks Raptr Cloud again: who's signed in, and the account's machines. */
function retry(): void {
  void queryClient.refetchQueries({ queryKey: ["cloud"], type: "active" });
}

/** Back online: ask again at once, rather than wait for the next try. */
export function useRetryWhenOnline(): void {
  const online = useOnline();
  const was = useRef(online);
  useEffect(() => {
    if (online && !was.current) void queryClient.invalidateQueries({ queryKey: ["cloud", "me"] });
    was.current = online;
  }, [online]);
}

/** Opened offline, before Raptr knew who's signed in: a page of its own. */
export function OfflineScreen() {
  const me = useQuery(cloudQ.me(), queryClient);
  return (
    <div className="grid h-full place-items-center p-8 max-md:p-4">
      <div role="alert" className="flex max-w-sm flex-col items-center text-center">
        <span className="mb-3 grid size-10 place-items-center rounded-md bg-muted text-muted-foreground">
          <WifiOff className="size-5" aria-hidden="true" />
        </span>
        <h1 className="text-xl font-semibold tracking-tight text-balance">You're offline</h1>
        <p className="mt-2 text-sm text-pretty text-muted-foreground">
          Raptr Cloud can't be reached from this device right now. Your servers keep running. This
          page tries again when the connection is back.
        </p>
        <Button
          variant="outline"
          className="mt-5"
          onClick={() => void me.refetch()}
          disabled={me.isFetching}
        >
          <RefreshCw data-icon="inline-start" /> Try again
        </Button>
      </div>
    </div>
  );
}

/** The connection dropped while the app was open: a strip over the screen. */
export function OfflineBar() {
  return (
    <div
      role="status"
      className="flex shrink-0 flex-wrap items-center gap-3 border-b border-warn/30 bg-warn-wash px-6 py-2 text-sm max-md:px-4"
    >
      <WifiOff className="size-4 shrink-0 text-warn" aria-hidden="true" />
      <span className="min-w-0 flex-1">
        <span className="font-medium">You're offline.</span>{" "}
        <span className="text-muted-foreground">
          Your machines reconnect when the connection is back.
        </span>
      </span>
      <Button size="xs" variant="outline" onClick={retry}>
        <RefreshCw data-icon="inline-start" /> Try again
      </Button>
    </div>
  );
}

/** A new version is installed and waiting: reload into it when it suits. */
export function UpdateBar() {
  const ready = useUpdateReady();
  if (!ready) return null;
  return (
    <div
      role="status"
      className="flex shrink-0 flex-wrap items-center gap-3 border-b bg-muted/40 px-6 py-2 text-sm max-md:px-4"
    >
      <span className="min-w-0 flex-1">A new version of Raptr is ready.</span>
      <Button size="xs" onClick={applyUpdate}>
        Reload
      </Button>
    </div>
  );
}
