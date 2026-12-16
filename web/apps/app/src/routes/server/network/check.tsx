// "Why can't people join?": the engine's check, step by step, stopping at the first
// thing that's wrong with a button for the fix when Raptr can do it.
import type { NetworkCheckResult } from "@raptr/protocol";
import type { UseQueryResult } from "@tanstack/react-query";
import { RefreshCw, Stethoscope } from "lucide-react";
import { Failed } from "@/components/empty";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { usePower } from "@/lib/actions";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Address, StatusIcon, scrollTo } from "./shared";

type Step = NetworkCheckResult["steps"][number];

const FIX_LABEL: Record<string, string> = {
  start: "Start it",
  upnp_on: "Forward ports automatically",
  forward_now: "Forward it now",
  playit: "Use playit.gg",
  open_firewall: "Open Firewall settings",
};

function verdict(r: NetworkCheckResult): { tone: "ok" | "warn" | "fail"; text: string } {
  const failed = r.steps.find((s) => s.status === "fail");
  const playit = r.steps.find((s) => s.key === "playit");
  if (r.join_address)
    return {
      tone: failed && playit?.status !== "ok" ? "warn" : "ok",
      text: "People can join from anywhere.",
    };
  if (failed?.key === "running") return { tone: "fail", text: "The server isn't running." };
  if (failed && ["local", "lan"].includes(failed.key))
    return { tone: "fail", text: "The server isn't answering. Look at its console." };
  if (failed)
    return {
      tone: "warn",
      text: "People on your network can join, but nobody outside can yet.",
    };
  return { tone: "warn", text: "Couldn't be sure it's reachable from outside." };
}

export function CheckSection({
  server,
  check,
  onRun,
}: {
  server: ServerDetails;
  check: UseQueryResult<NetworkCheckResult>;
  onRun: () => void;
}) {
  const { raptr } = useMachine();
  const id = server.id;
  const power = usePower(id);
  const fix = useAction({
    run: async (what: string) => {
      if (what === "upnp_on") {
        await raptr.call("server_settings_set", { id, upnp: true });
        if (server.state === "running") await raptr.call("upnp_forward", { id });
        return "Automatic port forwarding is on";
      }
      if (what === "forward_now") return (await raptr.call("upnp_forward", { id })).message;
      return "";
    },
    done: (m) => m || undefined,
    failed: "Couldn't fix it",
    refresh: [["network", id], ["server-settings", id], ["router"]],
    onDone: () => onRun(),
  });

  function doFix(s: Step) {
    if (!s.fix) return;
    if (s.fix === "start") power.mutate("start", { onSuccess: () => setTimeout(onRun, 4000) });
    else if (s.fix === "playit") scrollTo("playit");
    else if (s.fix === "open_firewall")
      window.open(
        "x-apple.systempreferences:com.apple.Network-Settings.extension?Firewall",
        "_blank",
        "noopener",
      );
    else fix.mutate(s.fix);
  }

  const r = check.data;
  const v = r ? verdict(r) : null;
  return (
    <Section
      title="Connection check"
      description="Follows the way in step by step and stops at whatever's in the way. For Minecraft, the last step sends your internet address and the server's port to mcsrvstat.us, a public service, so it can try joining."
      actions={
        r && (
          <Button size="sm" variant="ghost" onClick={onRun} disabled={check.isFetching}>
            <RefreshCw
              data-icon="inline-start"
              className={cn(check.isFetching && "animate-spin")}
            />
            Again
          </Button>
        )
      }
    >
      <div id="check" className="scroll-mt-6">
        {check.isError && <Failed error={check.error} retry={onRun} />}
        {/* Started from the join card's "Check the connection"; this only explains it. */}
        {!r && !check.isError && (
          <div className="flex flex-wrap items-center gap-4 rounded-lg border border-dashed p-5">
            <Stethoscope className="size-5 text-muted-foreground" />
            <p className="flex-1 text-sm text-pretty text-muted-foreground">
              {check.isFetching
                ? "Checking… It asks mcsrvstat.us to try joining, so it takes a few seconds."
                : "Check the connection (above) to see what's in the way. It checks the server, this computer's firewall, your router and the internet, in that order."}
            </p>
          </div>
        )}
        {r && v && (
          <div
            className={cn(
              "overflow-hidden rounded-lg border bg-card",
              check.isFetching && "opacity-70",
            )}
          >
            <div
              className={cn(
                "flex flex-wrap items-center gap-3 border-b px-4 py-3",
                v.tone === "ok" && "bg-ok-wash",
                v.tone === "warn" && "bg-warn-wash",
                v.tone === "fail" && "bg-danger-wash",
              )}
            >
              <StatusIcon status={v.tone} />
              <span className="flex-1 text-sm font-medium">{v.text}</span>
              {r.join_address && <Address value={r.join_address} size="sm" />}
            </div>
            <ol className="divide-y">
              {r.steps.map((s, i) => (
                <li
                  key={s.key}
                  className={cn(
                    "flex items-start gap-3 px-4 py-2.5",
                    s.status === "skipped" && "text-muted-foreground",
                  )}
                >
                  <span className="mt-0.5 flex items-center gap-2">
                    <span className="w-4 text-right font-mono text-[0.6875rem] text-muted-foreground tabular-nums">
                      {i + 1}
                    </span>
                    <StatusIcon status={s.status} />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="block text-sm font-medium">{s.label}</span>
                    <span className="block text-xs text-pretty text-muted-foreground selectable">
                      {s.detail}
                    </span>
                  </span>
                  {s.fix && s.status !== "ok" && (s.status !== "skipped" || s.fix === "playit") && (
                    <Button
                      size="xs"
                      variant={s.status === "fail" ? "default" : "outline"}
                      onClick={() => doFix(s)}
                      disabled={fix.isPending || power.isPending}
                    >
                      {FIX_LABEL[s.fix] ?? "Fix it"}
                    </Button>
                  )}
                </li>
              ))}
            </ol>
          </div>
        )}
      </div>
    </Section>
  );
}
