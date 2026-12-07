// How people reach the server: on this network, through the router (UPnP or by hand),
// or from anywhere through playit.gg without touching the router.
import { useQuery } from "@tanstack/react-query";
import { Copy, ExternalLink, Globe, House, Radar, Router } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Rows, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { q } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

function copy(text: string) {
  void navigator.clipboard.writeText(text).then(() => toast.success("Copied", text));
}

function Address({ value }: { value: string }) {
  return (
    <button
      type="button"
      onClick={() => copy(value)}
      className="inline-flex items-center gap-2 rounded-md border bg-sunken px-3 py-1.5 font-mono text-sm hover:border-brand/50"
      title="Copy"
    >
      {value} <Copy className="size-3.5 text-muted-foreground" />
    </button>
  );
}

export default function NetworkTab({ server }: { server: ServerDetails }) {
  const id = server.id;
  const net = useQuery(q.network(id));
  const account = useQuery({
    ...q.playit(),
    // Linking finishes on playit.gg's page; look until it has.
    refetchInterval: (query) => (query.state.data?.state === "linking" ? 2000 : false),
  });
  const router = useQuery(q.router());
  const refresh = [
    ["network", id],
    ["server-settings", id],
  ];

  const upnp = useAction({
    run: (on: boolean) => raptr.call("server_settings_set", { id, upnp: on }),
    done: (_, on) => (on ? "Ports are forwarded from the next start" : "UPnP is off"),
    refresh,
  });
  const test = useAction({
    run: () => raptr.call("connection_test", { id }),
    onDone: (r) =>
      r.reachable
        ? toast.success("Reachable from the internet", r.address)
        : toast.error("Not reachable", r.detail),
    failed: "Couldn't test it",
  });
  const share = useAction({
    run: (on: boolean) => raptr.call(on ? "playit_share" : "playit_unshare", { id }),
    done: (r) => r.message,
    refresh,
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

  async function unlink() {
    const ok = await confirm({
      title: "Unlink playit.gg?",
      description: "Shared servers stop being reachable through playit.gg until you link again.",
      confirm: "Unlink",
      destructive: true,
    });
    if (ok) unlinkNow.mutate();
  }

  if (net.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (net.isError)
    return (
      <div className="p-6">
        <Failed error={net.error} retry={() => void net.refetch()} />
      </div>
    );
  const n = net.data;
  const publicAddress =
    router.data && n.ports[0] ? `${router.data.public_ip}:${n.ports[0].port}` : null;
  const playit = n.playit;

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-8 p-6">
      <Section
        title="On your network"
        description="People on the same Wi-Fi or network join with this."
      >
        <div className="flex items-start gap-3 rounded-lg border bg-card p-4">
          <House className="mt-1 size-4 text-muted-foreground" />
          <div className="flex flex-col gap-2">
            {n.lan_address ? (
              <Address value={n.lan_address} />
            ) : (
              <p className="text-sm text-muted-foreground">No network found.</p>
            )}
            {n.ports.length > 1 && (
              <ul className="flex flex-wrap gap-1.5">
                {n.ports.map((p) => (
                  <li key={p.key}>
                    <Badge variant="outline">
                      {p.label} {p.port}/{p.protocol}
                    </Badge>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </Section>

      <Section
        title="Share online (playit.gg)"
        description="Friends anywhere join without you changing your router, through a free playit.gg tunnel. Works behind any router, CGNAT included."
      >
        <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
          <div className="flex items-center gap-3">
            <Globe className="size-4 text-muted-foreground" />
            <span className="flex-1 text-sm">
              {account.data?.state === "linked"
                ? "Linked to playit.gg. Turn on sharing below."
                : account.data?.state === "linking"
                  ? "Waiting for you to approve this computer on playit.gg…"
                  : "Link a free playit.gg account to share servers."}
            </span>
            {account.data?.state === "linked" && (
              <Button size="sm" variant="ghost" onClick={() => void unlink()}>
                Unlink
              </Button>
            )}
            {account.data?.state === "not_linked" && (
              <Button size="sm" onClick={() => link.mutate()} disabled={link.isPending}>
                Link playit.gg <ExternalLink data-icon="inline-end" />
              </Button>
            )}
            {account.data?.state === "linking" && account.data.url && (
              <Button
                size="sm"
                variant="outline"
                onClick={() => window.open(account.data?.url ?? "", "_blank", "noopener")}
              >
                Open the page <ExternalLink data-icon="inline-end" />
              </Button>
            )}
          </div>
          {account.data?.error && <p className="text-xs text-danger">{account.data.error}</p>}
          {account.data?.state === "linked" && (
            <div className="flex flex-col gap-2 border-t pt-1">
              <SwitchRow
                label="Share this server online"
                help={playit.message ?? "It gets its public address while it runs."}
                checked={playit.phase !== "off"}
                onChange={(on) => share.mutate(on)}
                disabled={share.isPending}
              />
              {playit.phase !== "off" && (
                <div className="flex flex-wrap items-center gap-3 pb-2">
                  <span className="text-sm">Public address</span>
                  {playit.address ? (
                    <Address value={playit.address} />
                  ) : (
                    <span className="text-sm text-muted-foreground">Not yet</span>
                  )}
                  <span
                    className={cn(
                      "ml-auto font-mono text-[0.7rem] tracking-wider uppercase",
                      playit.phase === "online"
                        ? "text-ok"
                        : playit.phase === "problem"
                          ? "text-danger"
                          : "text-muted-foreground",
                    )}
                  >
                    {playit.phase}
                  </span>
                </div>
              )}
            </div>
          )}
        </div>
      </Section>

      <Section
        title="Through your router"
        description="The classic way: the router forwards the port to this computer."
      >
        <Rows>
          <SwitchRow
            label="Forward ports automatically (UPnP)"
            help="Asks the router to forward this server's ports while it runs. Many routers allow it; some turn it off."
            checked={n.upnp}
            onChange={(on) => upnp.mutate(on)}
          />
          <div className="flex flex-wrap items-center gap-3 py-3">
            <Router className="size-4 text-muted-foreground" />
            <span className="flex-1 text-sm">
              {router.isPending ? (
                "Asking the router…"
              ) : router.isError ? (
                "The router didn't answer (UPnP may be off)."
              ) : router.data?.behind_cgnat ? (
                "Your internet provider shares your address with others (CGNAT), so forwarding can't work. Use playit.gg."
              ) : publicAddress ? (
                <>
                  People outside join with <span className="font-mono">{publicAddress}</span> once
                  it's forwarded.
                </>
              ) : null}
            </span>
            {publicAddress && !router.data?.behind_cgnat && <Address value={publicAddress} />}
          </div>
          <div className="flex items-center gap-3 py-3">
            <Radar className="size-4 text-muted-foreground" />
            <span className="flex-1 text-sm text-muted-foreground">
              Check from the internet whether people can reach it.
            </span>
            <Button
              size="sm"
              variant="outline"
              onClick={() => test.mutate()}
              disabled={test.isPending || server.state !== "running"}
            >
              {test.isPending ? "Testing…" : "Test it"}
            </Button>
          </div>
        </Rows>
      </Section>
    </div>
  );
}
