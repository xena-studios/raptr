// Share online with playit.gg: a free tunnel that works behind any router, CGNAT included.
import type { NetworkInfoResult, PlayitAccountResult } from "@raptr/protocol";
import type { UseQueryResult } from "@tanstack/react-query";
import { ExternalLink, Waypoints } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Address } from "./shared";

export function PlayitSection({
  server,
  net,
  account,
}: {
  server: ServerDetails;
  net: NetworkInfoResult;
  account: UseQueryResult<PlayitAccountResult>;
}) {
  const { raptr } = useMachine();
  const id = server.id;
  const a = account.data;
  const p = net.playit;
  const share = useAction({
    run: (on: boolean) => raptr.call(on ? "playit_share" : "playit_unshare", { id }),
    done: (r) => r.message,
    refresh: [["network", id]],
  });
  const { confirm } = useConfirm();
  const unlinkNow = useAction({
    run: () => raptr.call("playit_unlink"),
    done: "Unlinked playit.gg",
    refresh: [["playit"], ["network", id]],
  });
  const link = useAction({
    run: () => raptr.call("playit_link"),
    onDone: (r) => {
      if (r.url) window.open(r.url, "_blank", "noopener");
    },
    refresh: [["playit"]],
  });
  const cancel = useAction({
    run: () => raptr.call("playit_cancel_link"),
    refresh: [["playit"]],
  });

  async function unlink() {
    const ok = await confirm({
      title: "Unlink playit.gg?",
      description: "Shared servers stop being reachable through playit.gg until you link again.",
      confirm: "Unlink",
      destructive: true,
    });
    if (ok) unlinkNow.mutate();
  }

  return (
    <Section
      title="Share online with playit.gg"
      description="Friends anywhere join without touching your router, through a free tunnel. Works behind any router, even when your internet provider shares your address (CGNAT)."
      actions={
        a?.state === "linked" && (
          <Button size="sm" variant="ghost" onClick={() => void unlink()}>
            Unlink account
          </Button>
        )
      }
    >
      <div id="playit" className="scroll-mt-6 overflow-hidden rounded-lg border bg-card">
        {a?.state !== "linked" ? (
          <div className="flex flex-wrap items-center gap-4 p-4">
            <span className="grid size-10 place-items-center rounded-lg bg-muted">
              <Waypoints className="size-5 text-muted-foreground" />
            </span>
            <div className="min-w-0 flex-1">
              <p className="text-sm font-medium">
                {a?.state === "linking" ? "Waiting for you on playit.gg…" : "Link a free account"}
              </p>
              <p className="text-xs text-pretty text-muted-foreground">
                {a?.state === "linking"
                  ? "Approve this computer on the page that opened. This updates by itself."
                  : "Takes a minute: sign in to playit.gg and approve this computer. Then turn sharing on for any server."}
              </p>
              {a?.error && <p className="mt-1 text-xs text-danger-text">{a.error}</p>}
            </div>
            {a?.state === "linking" ? (
              <div className="flex gap-1.5">
                <Button size="sm" variant="ghost" onClick={() => cancel.mutate()}>
                  Cancel
                </Button>
                {a.url && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => window.open(a.url ?? "", "_blank", "noopener")}
                  >
                    Open the page <ExternalLink data-icon="inline-end" />
                  </Button>
                )}
              </div>
            ) : (
              <Button size="sm" onClick={() => link.mutate()} disabled={link.isPending}>
                Link playit.gg <ExternalLink data-icon="inline-end" />
              </Button>
            )}
          </div>
        ) : (
          <div className="divide-y px-4">
            <SwitchRow
              label="Share this server online"
              help={p.message ?? "It gets a public address while it runs, the same one each time."}
              checked={p.phase !== "off"}
              onChange={(on) => share.mutate(on)}
              disabled={share.isPending}
            />
            {p.phase !== "off" && (
              <div className="flex flex-wrap items-center gap-3 py-3">
                <span className="text-sm">Public address</span>
                {p.address ? (
                  <Address value={p.address} />
                ) : (
                  <span className="text-sm text-muted-foreground">Not yet</span>
                )}
                <span
                  className={cn(
                    "ml-auto flex items-center gap-1.5 font-mono text-[0.6875rem] tracking-[0.08em] uppercase",
                    p.phase === "online"
                      ? "text-ok-text"
                      : p.phase === "problem"
                        ? "text-danger-text"
                        : "text-muted-foreground",
                  )}
                >
                  <span
                    className={cn(
                      "size-1.5 rounded-full",
                      p.phase === "online"
                        ? "bg-ok"
                        : p.phase === "problem"
                          ? "bg-danger"
                          : "animate-pulse bg-muted-foreground",
                    )}
                  />
                  {p.phase}
                </span>
              </div>
            )}
          </div>
        )}
      </div>
    </Section>
  );
}
