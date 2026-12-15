// How people reach the server: the address to give out and how each way in is doing,
// a step-by-step connection check, the ports, the router, playit.gg, your own domain,
// how it looks in the server list, and the connection settings.
import { useQuery } from "@tanstack/react-query";
import { ArrowUpRight } from "lucide-react";
import { useEffect } from "react";
import { Failed } from "@/components/empty";
import { Rows } from "@/components/form";
import { Section } from "@/components/page";
import { TabSkeleton } from "@/components/skeleton";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { settingFor } from "../config/catalog";
import { PropertyRow, SaveBar, useDraft } from "../config/properties-form";
import { useServerProperties } from "../config/use-config";
import { has } from "../tabs";
import { CheckSection } from "./check";
import { DomainSection } from "./domain";
import { JoinCard, routes } from "./join-card";
import { ListPreview } from "./list-preview";
import { PlayitSection } from "./playit";
import { PortsSection } from "./ports";
import { RouterSection } from "./router";
import { scrollTo } from "./shared";

/** server.properties settings about connections, in this order when the file has them. */
const CONNECTION = [
  "online-mode",
  "enforce-secure-profile",
  "prevent-proxy-connections",
  "network-compression-threshold",
  "player-idle-timeout",
  "enable-status",
  "hide-online-players",
  "accepts-transfers",
  "enable-query",
  "enable-rcon",
  "rcon.password",
  "log-ips",
];

export default function NetworkTab({ server }: { server: ServerDetails }) {
  const { q, queryClient } = useMachine();
  const id = server.id;
  const net = useQuery(q.network(id));
  const account = useQuery({
    ...q.playit(),
    // Linking finishes on playit.gg's page; look until it has.
    refetchInterval: (query) => (query.state.data?.state === "linking" ? 2000 : false),
  });
  const router = useQuery(q.router());
  const mappings = useQuery({ ...q.upnpMappings(), enabled: !router.isError });
  const check = useQuery(q.networkCheck(id));
  // A check from before the server started or stopped no longer says anything. Only
  // going to or from off counts: a check started while it starts is kept once it runs.
  const off = server.state === "stopped" || server.state === "crashed";
  // biome-ignore lint/correctness/useExhaustiveDependencies: clear on a change of state only
  useEffect(() => {
    void queryClient.resetQueries({ queryKey: ["network", id, "check"] });
  }, [id, off]);

  function runCheck() {
    scrollTo("check");
    void check.refetch();
  }

  if (net.isPending) return <TabSkeleton tab="network" />;
  if (net.isError)
    return (
      <div className="p-6">
        <Failed error={net.error} retry={() => void net.refetch()} />
      </div>
    );
  const n = net.data;

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-8 p-6">
      <JoinCard
        server={server}
        net={n}
        routes={routes(server, n, router, account.data)}
        onCheck={runCheck}
        checking={check.isFetching}
      />
      <CheckSection server={server} check={check} onRun={runCheck} />
      <PlayitSection server={server} net={n} account={account} />
      <RouterSection server={server} net={n} router={router} mappings={mappings} />
      <PortsSection server={server} net={n} mappings={mappings.data} />
      <DomainSection server={server} net={n} />
      {has(server, "properties") && <MinecraftParts server={server} />}
    </div>
  );
}

/** The list preview (Java's Multiplayer list) and connection settings, both from
 *  server.properties. Proxies have neither. */
function MinecraftParts({ server }: { server: ServerDetails }) {
  const props = useServerProperties(server);
  const draft = useDraft(props.values);
  const keys = CONNECTION.filter((k) => props.values?.has(k));
  return (
    <>
      {has(server, "tuning") && (
        <ListPreview server={server} motd={props.values?.get("motd") ?? null} />
      )}
      {keys.length > 0 && (
        <Section
          title="Connection settings"
          description="Who's let in and how the server talks to them."
          actions={
            <Link
              to="/servers/$id/$tab"
              params={{ id: server.id, tab: "config" }}
              className="inline-flex items-center gap-0.5 text-xs text-muted-foreground hover:text-foreground"
            >
              Every setting <ArrowUpRight className="size-3" />
            </Link>
          }
        >
          <Rows>
            {keys.map((k) => (
              <PropertyRow
                key={k}
                server={server}
                setting={settingFor(k, props.values?.get(k) ?? "")}
                draft={draft}
              />
            ))}
          </Rows>
          <SaveBar
            draft={draft}
            saving={props.saving}
            sticky
            onSave={async () => {
              if (await props.save(draft.changes, "Saved")) draft.reset();
            }}
          />
        </Section>
      )}
    </>
  );
}
