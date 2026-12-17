// A server's page: its name, state and power, the problem banner when it has one, the
// tabs, and the tab itself.
import { isUsable, RpcError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Outlet, useParams } from "@tanstack/react-router";
import { Copy } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import { PowerButtons } from "@/components/power";
import { ServerSkeleton } from "@/components/skeleton";
import { StateLabel } from "@/components/state";
import { usePerm } from "@/lib/caller";
import { preloadEditor } from "@/lib/chunks";
import { cn } from "@/lib/cn";
import { copyText } from "@/lib/hooks";
import { Link } from "@/lib/link";
import { useConnection, useMachine } from "@/lib/machine";
import { onIntent, preloadWhenIdle } from "@/lib/preload";
import { inDesktop } from "@/lib/raptr";
import { serverLine } from "@/lib/servers";
import type { ServerDetails } from "@/lib/types";
import { NotFound } from "../not-found";
import { BlueprintChanges, BlueprintDev } from "./blueprint";
import { DiagnosisBanner } from "./diagnosis";
import { OpenMenu } from "./open-menu";
import { RestartBanner } from "./restart-banner";
import { preloadTab, preloadTabs, tabsFor } from "./tabs";
import { ServerUpdate } from "./update-banner";

export function ServerLayout() {
  const { q, id: machine, remote } = useMachine();
  const { id, tab } = useParams({ strict: false }) as { id: string; tab?: string };
  const server = useQuery(q.server(id));
  const connection = useConnection(machine);
  // Once the page has settled: the other tabs' code, and the editor (for the Files tab).
  // The desktop app has these from startup already (lib/chunks.ts); this is for the web.
  useEffect(() => {
    preloadWhenIdle([preloadTabs, preloadEditor]);
  }, []);

  if (server.isPending) return <ServerSkeleton tab={tab} />;
  // A server that isn't there (deleted, or an old link).
  if (server.isError && server.error instanceof RpcError && server.error.isNotFound)
    return <NotFound />;
  // Another machine that can't be reached yet: wait for it rather than show an error.
  // Offline with a reason (the session ended, access changed) says why instead: the
  // note above has the way out (MachineNotes in routes/machine.tsx).
  if (server.isError && remote && !isUsable(connection))
    return (
      <div className="p-8">
        {connection.state === "offline" ? (
          <p className="text-sm text-muted-foreground">{connection.reason}</p>
        ) : (
          <Loading label="Reconnecting…" />
        )}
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
        className={cn("shrink-0 border-b px-6 max-md:px-4", inDesktop ? "pt-3" : "pt-5")}
      >
        {/* The name keeps room of its own: when the actions don't fit beside it (a phone),
            they move under it rather than squeezing it away. */}
        <div className="title-row flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
          <div className="min-w-0 flex-[1_1_16rem]">
            <div className="flex min-w-0 items-center gap-3">
              <h1 className="min-w-0 truncate text-xl font-semibold tracking-tight" title={s.name}>
                {s.name}
              </h1>
              <span className="shrink-0">
                <StateLabel state={s.state} busy={s.busy} />
              </span>
            </div>
            <p className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-sm text-muted-foreground">
              <span className="whitespace-nowrap">{serverLine(s)}</span>
              {s.address && <Address address={s.address} />}
              {s.runtime === "container" && <span className="mono-label">container</span>}
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <BlueprintDev id={s.id} />
            <BlueprintChanges server={s} />
            {!(s.diagnosis && (s.state === "crashed" || s.state === "install_failed")) && (
              <ServerUpdate server={s} />
            )}
            <OpenMenu id={s.id} />
            <PowerButtons
              id={s.id}
              state={s.state}
              online={s.players?.online}
              guarded={s.protected}
            />
          </div>
        </div>
        <Tabs server={s} />
      </header>
      {s.diagnosis && (s.state === "crashed" || s.state === "install_failed") && (
        <DiagnosisBanner id={s.id} diagnosis={s.diagnosis} />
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
      className="-mx-1 inline-flex min-w-0 items-center gap-1 rounded-sm px-1 font-mono text-xs text-foreground/80 transition-colors hover:bg-muted hover:text-foreground"
      title="Copy the address"
      onClick={() => void copyText(address, "Address copied", address)}
    >
      <span className="truncate">{address}</span>
      <Copy className="size-3 shrink-0" aria-hidden="true" />
    </button>
  );
}

/** The server's tabs: mono, one line, scrolling sideways when they don't fit (at any
 *  width) with a fade at whichever edge has more, and the open one brought into view. */
function Tabs({ server }: { server: ServerDetails }) {
  const can = usePerm({ held: true });
  const machine = useMachine();
  const { tab } = useParams({ strict: false }) as { tab?: string };
  const ref = useRef<HTMLElement>(null);
  const [more, setMore] = useState({ left: false, right: false });
  useEffect(() => {
    const nav = ref.current;
    if (!nav) return;
    const check = () => {
      const left = nav.scrollLeft > 1;
      const right = nav.scrollLeft + nav.clientWidth < nav.scrollWidth - 1;
      setMore((m) => (m.left === left && m.right === right ? m : { left, right }));
    };
    check();
    nav.addEventListener("scroll", check, { passive: true });
    const seen = new ResizeObserver(check);
    seen.observe(nav);
    return () => {
      nav.removeEventListener("scroll", check);
      seen.disconnect();
    };
  }, []);
  useEffect(() => {
    void tab;
    const current = ref.current?.querySelector<HTMLElement>('[aria-current="page"]');
    const nav = ref.current;
    if (!current || !nav || nav.scrollWidth <= nav.clientWidth) return;
    // Only sideways, inside the row (scrollIntoView would move the page too).
    const left = current.offsetLeft - nav.offsetLeft;
    if (left < nav.scrollLeft || left + current.offsetWidth > nav.scrollLeft + nav.clientWidth)
      nav.scrollLeft = left - 16;
  }, [tab]);
  const fade =
    more.left || more.right
      ? `linear-gradient(to right, ${more.left ? "transparent, #000 2rem" : "#000"}, ${more.right ? "#000 calc(100% - 2rem), transparent" : "#000"})`
      : undefined;
  return (
    <nav
      ref={ref}
      aria-label="Server"
      style={fade ? { maskImage: fade, WebkitMaskImage: fade } : undefined}
      className="-mb-px mt-3 flex gap-1 overflow-x-auto [scrollbar-width:none] max-md:-mr-4 max-md:pr-8"
    >
      {tabsFor(server, can).map((t) => (
        <Link
          key={t.id}
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: t.id }}
          className="shrink-0 border-b-2 border-transparent px-2.5 pb-2 font-mono text-[0.6875rem] tracking-[0.05em] whitespace-nowrap text-muted-foreground uppercase transition-colors duration-150 hover:text-foreground coarse:pt-2 coarse:pb-3"
          activeProps={{ className: "border-brand! text-foreground!" }}
          // Its code and first data, while the pointer's on its way.
          {...onIntent(() => preloadTab(t, machine, server.id))}
        >
          {t.label}
        </Link>
      ))}
    </nav>
  );
}
