// A server's page: its name, state and power, the problem banner when it has one, the
// tabs, and the tab itself.
import { useQuery } from "@tanstack/react-query";
import { Link, Outlet, useParams } from "@tanstack/react-router";
import { Copy } from "lucide-react";
import { Failed, Loading } from "@/components/empty";
import { PowerButtons } from "@/components/power";
import { StateLabel } from "@/components/state";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { q } from "@/lib/queries";
import { inDesktop } from "@/lib/raptr";
import { serverLine } from "@/lib/servers";
import type { ServerDetails } from "@/lib/types";
import { BlueprintChanges, BlueprintDev } from "./blueprint";
import { DiagnosisBanner } from "./diagnosis";
import { OpenMenu } from "./open-menu";
import { RestartBanner } from "./restart-banner";
import { tabsFor } from "./tabs";
import { UpdateBanner } from "./update-banner";

export function ServerLayout() {
  const { id } = useParams({ from: "/servers/$id" });
  const server = useQuery(q.server(id));

  if (server.isPending)
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (server.isError) {
    return (
      <div className="p-8">
        <Failed error={server.error} retry={() => void server.refetch()} />
      </div>
    );
  }
  const s = server.data;
  return (
    <div className="flex h-full flex-col">
      <header
        data-tauri-drag-region="deep"
        className={cn("shrink-0 border-b px-6", inDesktop ? "pt-3" : "pt-5")}
      >
        <div className="title-row flex flex-wrap items-start justify-between gap-4">
          <div className="min-w-0 flex-1">
            <div className="flex min-w-0 items-center gap-3">
              <h1 className="min-w-0 truncate text-xl font-semibold tracking-tight" title={s.name}>
                {s.name}
              </h1>
              <StateLabel state={s.state} busy={s.busy} />
            </div>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-3 text-sm text-muted-foreground">
              <span>{serverLine(s)}</span>
              {s.address && <Address address={s.address} />}
              {s.runtime === "container" && (
                <span className="font-mono text-[0.65rem] tracking-wider uppercase">container</span>
              )}
            </p>
          </div>
          <div className="flex items-center gap-1.5">
            <BlueprintDev id={s.id} />
            <BlueprintChanges server={s} />
            <OpenMenu id={s.id} />
            <PowerButtons id={s.id} state={s.state} online={s.players?.online} />
          </div>
        </div>
        <Tabs server={s} />
      </header>
      {s.diagnosis && (s.state === "crashed" || s.state === "install_failed") ? (
        <DiagnosisBanner id={s.id} diagnosis={s.diagnosis} />
      ) : (
        <UpdateBanner server={s} />
      )}
      <RestartBanner server={s} />
      {/* The bottom scroll padding keeps a focused field clear of a sticky save bar. */}
      <div className="min-h-0 flex-1 scroll-pb-24 overflow-y-auto">
        <Outlet />
      </div>
    </div>
  );
}

function Address({ address }: { address: string }) {
  return (
    <button
      type="button"
      className="inline-flex items-center gap-1 font-mono text-xs text-foreground/80 hover:text-foreground"
      title="Copy the address"
      onClick={() => {
        void navigator.clipboard
          .writeText(address)
          .then(() => toast.success("Address copied", address));
      }}
    >
      {address}
      <Copy className="size-3" />
    </button>
  );
}

function Tabs({ server }: { server: ServerDetails }) {
  return (
    <nav aria-label="Server" className="-mb-px mt-3 flex gap-1 overflow-x-auto">
      {tabsFor(server).map((t) => (
        <Link
          key={t.id}
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: t.id }}
          className="border-b-2 border-transparent px-2.5 pb-2 font-mono text-[0.7rem] tracking-wider whitespace-nowrap text-muted-foreground uppercase transition-colors hover:text-foreground"
          activeProps={{ className: "border-brand! text-foreground!" }}
        >
          {t.label}
        </Link>
      ))}
    </nav>
  );
}
