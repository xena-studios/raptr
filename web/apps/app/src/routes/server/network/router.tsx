// Through the router: UPnP on or off, the forwards the router really has, forwarding
// now without a restart, and the values to type in when forwarding by hand.
import type { NetworkInfoResult, RouterInfoResult, UpnpMappingsResult } from "@raptr/protocol";
import type { UseQueryResult } from "@tanstack/react-query";
import { ChevronRight, ExternalLink, RefreshCw, Router as RouterIcon } from "lucide-react";
import { SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Address, copy } from "./shared";

function lease(secs: number): string {
  if (!secs) return "Permanent";
  if (secs < 3600) return `${Math.max(1, Math.round(secs / 60))} min left`;
  return `${Math.round(secs / 3600)} h left`;
}

export function RouterSection({
  server,
  net,
  router,
  mappings,
}: {
  server: ServerDetails;
  net: NetworkInfoResult;
  router: UseQueryResult<RouterInfoResult>;
  mappings: UseQueryResult<UpnpMappingsResult>;
}) {
  const { raptr } = useMachine();
  const id = server.id;
  const running = server.state === "running";
  const cgnat = router.data?.behind_cgnat ?? false;
  const port = net.ports[0];
  const publicAddress = router.data && port ? `${router.data.public_ip}:${port.port}` : null;
  const refresh = [
    ["network", id],
    ["server-settings", id],
    ["router", "mappings"],
  ];
  const upnp = useAction({
    run: async (on: boolean) => {
      await raptr.call("server_settings_set", { id, upnp: on });
      if (running) await raptr.call(on ? "upnp_forward" : "upnp_unforward", { id });
      return on;
    },
    done: (on) =>
      on
        ? running
          ? "Forwarded on the router"
          : "Ports are forwarded when it starts"
        : "Automatic port forwarding is off",
    failed: "The router said no",
    refresh,
  });
  const forward = useAction({
    run: () => raptr.call("upnp_forward", { id }),
    done: (r) => r.message,
    failed: "The router said no",
    refresh,
  });
  const remove = useAction({
    run: () => raptr.call("upnp_unforward", { id }),
    done: (r) => r.message,
    failed: "Couldn't remove it",
    refresh,
  });

  const list = mappings.data ?? [];
  const ours = list.filter((m) => m.server === id);

  return (
    <Section
      title="Through your router"
      description="The classic way: the router sends people from the internet to this computer."
    >
      <div id="router" className="scroll-mt-6 flex flex-col gap-3">
        {cgnat && (
          <p className="rounded-lg border border-warn/40 bg-warn-wash px-4 py-3 text-sm text-pretty">
            Your internet provider shares one address between many homes (CGNAT), so nothing outside
            can reach your router. Port forwarding can't work here; use playit.gg instead.
          </p>
        )}
        <div className="divide-y rounded-lg border bg-card px-4">
          <SwitchRow
            label="Forward ports automatically (UPnP)"
            help="Raptr asks the router to forward this server's ports while it runs, and removes them when it stops. Most routers allow it."
            checked={net.upnp}
            onChange={(on) => upnp.mutate(on)}
            disabled={upnp.isPending || cgnat}
          />
          <div className="flex flex-wrap items-center gap-3 py-3">
            <span className="min-w-0 flex-1">
              <span className="block text-sm font-medium">Your public address</span>
              <span className="block text-xs text-muted-foreground">
                {router.isPending
                  ? "Asking the router…"
                  : router.isError
                    ? "The router didn't answer. Automatic port forwarding (UPnP) may be off in its settings."
                    : "What people outside use once the port is forwarded."}
              </span>
            </span>
            {publicAddress && !cgnat && <Address value={publicAddress} />}
          </div>
          {net.upnp && running && !cgnat && (
            <div className="flex flex-wrap items-center gap-3 py-3">
              <span className="min-w-0 flex-1">
                <span className="block text-sm font-medium">This server's forwards</span>
                <span className="block text-xs text-muted-foreground">
                  {mappings.isPending
                    ? "Reading the router's list…"
                    : ours.length
                      ? `${ours.map((m) => `${m.external_port}/${m.protocol}`).join(", ")} → this computer`
                      : "The router isn't forwarding anything for it."}
                </span>
              </span>
              {ours.length > 0 && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => remove.mutate()}
                  disabled={remove.isPending}
                >
                  Remove
                </Button>
              )}
              <Button
                size="sm"
                variant={ours.length ? "outline" : "default"}
                onClick={() => forward.mutate()}
                disabled={forward.isPending}
              >
                {ours.length ? "Renew" : "Forward now"}
              </Button>
            </div>
          )}
        </div>

        <details className="group rounded-lg border bg-card">
          <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-3 text-sm font-medium select-none">
            <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
            Everything the router forwards
            <span className="ml-auto text-xs font-normal text-muted-foreground">
              {mappings.isError ? "Unavailable" : mappings.data ? `${list.length}` : ""}
            </span>
          </summary>
          <div className="border-t">
            {mappings.isError ? (
              <p className="px-4 py-3 text-sm text-muted-foreground">
                The router didn't share its list. Automatic port forwarding (UPnP) may be off in its
                settings.
              </p>
            ) : list.length === 0 ? (
              <p className="px-4 py-3 text-sm text-muted-foreground">Nothing is forwarded.</p>
            ) : (
              <table className="w-full text-sm">
                <thead>
                  <tr className="text-left font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
                    <th className="px-4 py-2 font-normal">Port</th>
                    <th className="px-2 py-2 font-normal">Goes to</th>
                    <th className="hidden px-2 py-2 font-normal sm:table-cell">Note</th>
                    <th className="px-4 py-2 text-right font-normal">Lease</th>
                  </tr>
                </thead>
                <tbody className="divide-y border-t">
                  {list.map((m) => (
                    <tr key={`${m.external_port}/${m.protocol}`}>
                      <td className="px-4 py-2 font-mono text-xs">
                        {m.external_port}/{m.protocol}
                      </td>
                      <td className={cn("px-2 py-2 text-xs", m.this_computer && "text-ok-text")}>
                        {m.this_computer
                          ? `This computer${m.server ? ` · ${m.server === id ? server.name : m.server}` : ""}`
                          : `${m.internal_client}:${m.internal_port}`}
                      </td>
                      <td className="hidden px-2 py-2 text-xs text-muted-foreground sm:table-cell">
                        {m.description}
                      </td>
                      <td className="px-4 py-2 text-right text-xs text-muted-foreground">
                        {lease(m.lease_secs)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            <div className="flex justify-end border-t px-4 py-2">
              <Button
                size="xs"
                variant="ghost"
                onClick={() => void mappings.refetch()}
                disabled={mappings.isFetching}
              >
                <RefreshCw data-icon="inline-start" /> Ask again
              </Button>
            </div>
          </div>
        </details>

        {!cgnat && port && (
          <details className="group rounded-lg border bg-card">
            <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-3 text-sm font-medium select-none">
              <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
              Forward it by hand
              <span className="ml-auto text-xs font-normal text-muted-foreground">
                When automatic forwarding is off or the router ignores it
              </span>
            </summary>
            <div className="flex flex-col gap-4 border-t px-4 py-4 text-sm">
              <ol className="flex list-decimal flex-col gap-1.5 pl-5 text-pretty">
                <li>
                  Open your router's settings
                  {router.data?.gateway ? (
                    <>
                      {" "}
                      at{" "}
                      <button
                        type="button"
                        className="inline-flex items-center gap-0.5 font-mono text-brand hover:underline"
                        onClick={() =>
                          window.open(`http://${router.data?.gateway}`, "_blank", "noopener")
                        }
                      >
                        {router.data.gateway} <ExternalLink className="size-3" />
                      </button>
                    </>
                  ) : null}
                  . The password is often on a sticker on the router.
                </li>
                <li>
                  Find <em>Port forwarding</em> (sometimes under <em>NAT</em>,{" "}
                  <em>Virtual server</em> or <em>Gaming</em>).
                </li>
                <li>Add a rule for each port with these values, then save.</li>
              </ol>
              <dl className="grid gap-px overflow-hidden rounded-md border bg-border sm:grid-cols-4">
                {[
                  ["Port", net.ports.map((p) => p.port).join(", ")],
                  [
                    "Protocol",
                    [
                      ...new Set(
                        net.ports.map((p) =>
                          p.protocol === "both" ? "TCP+UDP" : p.protocol.toUpperCase(),
                        ),
                      ),
                    ].join(", "),
                  ],
                  ["To address", net.lan_ip ?? "—"],
                  ["Name", `Raptr ${server.name}`],
                ].map(([k, v]) => (
                  <div key={k} className="bg-card px-3 py-2">
                    <dt className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
                      {k}
                    </dt>
                    <dd>
                      <button
                        type="button"
                        onClick={() => copy(v ?? "")}
                        className="font-mono text-sm hover:text-brand"
                        title="Copy"
                      >
                        {v}
                      </button>
                    </dd>
                  </div>
                ))}
              </dl>
              <p className="flex items-start gap-2 text-xs text-pretty text-muted-foreground">
                <RouterIcon className="mt-0.5 size-3.5 shrink-0" />
                Give this computer a fixed address in the router too (often called a DHCP
                reservation), or the rule breaks when its address changes.
              </p>
            </div>
          </details>
        )}
      </div>
    </Section>
  );
}
