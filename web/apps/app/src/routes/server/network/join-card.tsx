// The top of the Network tab: the one address to give people, and the three ways in
// (this network, the router, playit.gg) with how each is doing.
import type { NetworkInfoResult, PlayitAccountResult, RouterInfoResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import type { LucideIcon } from "lucide-react";
import { Globe, House, Router, Stethoscope, UserPlus, Waypoints } from "lucide-react";
import { Button, buttonVariants } from "@/components/ui/button";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { EmptyWhitelist, lockedOut } from "../empty-whitelist";
import { has } from "../tabs";
import { Address, type Status, StatusLine, scrollTo } from "./shared";

export type Route = {
  key: "lan" | "router" | "playit";
  icon: LucideIcon;
  name: string;
  status: Status;
  words: string;
  address: string | null;
  section: string;
};

/** How each way in is doing, from what's known without asking the internet. */
export function routes(
  server: ServerDetails,
  n: NetworkInfoResult,
  router: { data?: RouterInfoResult; isError: boolean; isPending: boolean },
  account: PlayitAccountResult | undefined,
): Route[] {
  const running = server.state === "running";
  const port = n.ports[0]?.port;
  const publicAddress = router.data && port ? `${router.data.public_ip}:${port}` : null;
  const cgnat = router.data?.behind_cgnat ?? false;
  const p = n.playit;
  return [
    {
      key: "lan",
      icon: House,
      name: "Same network",
      status: n.lan_address ? "ok" : "fail",
      words: n.lan_address ? "Anyone on your Wi-Fi" : "No network found",
      address: n.lan_address,
      section: "ports",
    },
    {
      key: "router",
      icon: Router,
      name: "Through your router",
      status: cgnat
        ? "fail"
        : !n.upnp
          ? "off"
          : router.isError
            ? "warn"
            : running
              ? "ok"
              : "skipped",
      words: cgnat
        ? "Blocked by your provider (CGNAT)"
        : !n.upnp
          ? "Not forwarded"
          : router.isError
            ? "The router didn't answer"
            : running
              ? "Forwarded while it runs"
              : "Forwards when it starts",
      address: cgnat ? null : publicAddress,
      section: "router",
    },
    {
      key: "playit",
      icon: Waypoints,
      name: "playit.gg",
      status:
        p.phase === "online"
          ? "ok"
          : p.phase === "problem"
            ? "fail"
            : p.phase === "off"
              ? "off"
              : "skipped",
      words:
        p.phase === "online"
          ? "Online from anywhere"
          : p.phase === "problem"
            ? (p.message ?? "Something's wrong")
            : p.phase === "off"
              ? account?.state === "linked"
                ? "Not shared"
                : "Not set up"
              : (p.message ?? "Goes online when it starts"),
      address: p.address,
      section: "playit",
    },
  ];
}

/** The address to hand out, and why. */
function best(
  n: NetworkInfoResult,
  rs: Route[],
): { address: string | null; why: string; local: boolean } {
  const playit = rs.find((r) => r.key === "playit");
  const router = rs.find((r) => r.key === "router");
  if (n.domain)
    return {
      address: n.domain,
      why: "Your own domain. Check its DNS records below if people can't get in.",
      local: false,
    };
  if (playit?.status === "ok" && playit.address)
    return {
      address: playit.address,
      why: "Works from anywhere through playit.gg.",
      local: false,
    };
  if (router?.status === "ok" && router.address)
    return {
      address: router.address,
      why: "Your public address. Check the connection to make sure the router lets people in.",
      local: false,
    };
  return {
    address: n.lan_address,
    why: "Only people on your network can join right now. Share it with playit.gg or forward the port so friends anywhere can.",
    local: true,
  };
}

export function JoinCard({
  server,
  net,
  routes: rs,
  onCheck,
  checking,
}: {
  server: ServerDetails;
  net: NetworkInfoResult;
  routes: Route[];
  onCheck: () => void;
  checking: boolean;
}) {
  const b = best(net, rs);
  return (
    <section className="overflow-hidden rounded-md border bg-card">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-4 p-5 max-sm:p-4">
        <span className="grid size-12 shrink-0 place-items-center rounded-md bg-brand-wash text-brand max-sm:hidden">
          <Globe className="size-6" />
        </span>
        <div className="min-w-0 flex-[1_1_16rem]">
          <p className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
            People join with
          </p>
          <div className="mt-1.5">
            {b.address ? (
              <Address value={b.address} size="lg" />
            ) : (
              <span className="text-lg font-semibold">No address yet</span>
            )}
          </div>
          <p className="mt-1.5 text-sm text-pretty text-muted-foreground">{b.why}</p>
          {net.bedrock_port != null && (
            <p className="mt-1 text-xs text-muted-foreground">
              Bedrock players (phones, consoles) use port{" "}
              <span className="font-mono">{net.bedrock_port}</span>.
            </p>
          )}
        </div>
        <div className="flex shrink-0 flex-col items-end gap-1.5 max-sm:w-full max-sm:flex-row max-sm:flex-wrap max-sm:items-center">
          <Button size="sm" variant="outline" onClick={onCheck} disabled={checking}>
            <Stethoscope data-icon="inline-start" />
            {checking ? "Checking…" : "Check the connection"}
          </Button>
          {b.local && (
            <Button size="sm" variant="ghost" onClick={() => scrollTo("playit")}>
              Share it online
            </Button>
          )}
        </div>
      </div>
      <ul className="grid divide-y border-t sm:grid-cols-3 sm:divide-x sm:divide-y-0">
        {rs.map((r) => (
          <li key={r.key}>
            <button
              type="button"
              onClick={() => scrollTo(r.section)}
              className="flex h-full w-full flex-col gap-1.5 px-5 py-3.5 text-left transition-colors hover:bg-muted/50"
            >
              <span className="flex items-center gap-2 text-sm font-medium">
                <r.icon className="size-3.5 text-muted-foreground" /> {r.name}
              </span>
              <StatusLine status={r.status}>{r.words}</StatusLine>
              <span
                className={cn(
                  "truncate font-mono text-xs",
                  r.address ? "text-muted-foreground" : "text-muted-foreground/50",
                )}
              >
                {r.address ?? "—"}
              </span>
            </button>
          </li>
        ))}
      </ul>
      <LockedOut server={server} />
      {server.state !== "running" && (
        <p className="border-t bg-muted/30 px-5 py-2 text-xs text-muted-foreground">
          The server is stopped: nobody can join until it starts.
        </p>
      )}
    </section>
  );
}

/** A Minecraft server whose whitelist is on with nobody on it: nobody can join. */
function LockedOut({ server }: { server: ServerDetails }) {
  const { q } = useMachine();
  const minecraft = has(server, "players");
  const players = useQuery({ ...q.players(server.id), enabled: minecraft });
  const may = usePerm()("console.send", server.id);
  if (!minecraft || !lockedOut(players.data)) return null;
  return (
    <EmptyWhitelist
      bedrock={players.data?.edition === "bedrock"}
      className="rounded-none border-x-0 border-b-0"
      action={
        may && (
          <Link
            to="/servers/$id/$tab"
            params={{ id: server.id, tab: "players" }}
            className={buttonVariants({ variant: "outline", size: "sm" })}
          >
            <UserPlus data-icon="inline-start" /> Add players
          </Link>
        )
      }
    />
  );
}
