// The sidebar: every server with its state, a way to make another, and the settings.
// On macOS the window buttons sit in a strip at the top that drags the window;
// the full logo goes below them.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Plus, Settings } from "lucide-react";
import { useEffect, useState } from "react";
import { UpdateNotice } from "@/components/app-update";
import { Wordmark } from "@/components/logo";
import { StateDot } from "@/components/state";
import { isUp } from "@/lib/format";
import { q } from "@/lib/queries";
import { inDesktop, usingFake } from "@/lib/raptr";
import { useAppUpdate } from "@/lib/updates";

const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl+";

/** Whether the window is full screen, where macOS hides the window buttons. */
function useFullscreen(): boolean {
  const [full, setFull] = useState(false);
  useEffect(() => {
    if (!inDesktop || !isMac) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/window").then(async ({ getCurrentWindow }) => {
      const win = getCurrentWindow();
      const check = () => void win.isFullscreen().then((f) => !gone && setFull(f));
      check();
      const unlisten = await win.onResized(check);
      if (gone) unlisten();
      else stop = unlisten;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, []);
  return full;
}

export function Sidebar() {
  const servers = useQuery(q.servers());
  const list = servers.data ?? [];
  const up = list.filter((s) => isUp(s.state)).length;
  const checks = useQuery(q.settings()).data?.settings.check_for_updates !== false;
  const update = useAppUpdate(checks);
  const fullscreen = useFullscreen();
  const version = useQuery(q.hello()).data?.version;
  const flavor = import.meta.env.DEV ? "DEV" : version?.includes("-") ? "BETA" : null;

  return (
    <nav aria-label="Servers" className="flex h-full w-60 shrink-0 flex-col border-r bg-sunken">
      {inDesktop && isMac && !fullscreen && <div data-tauri-drag-region className="h-9 shrink-0" />}
      <div data-tauri-drag-region className="flex h-14 shrink-0 items-center px-4">
        <Link to="/" aria-label="Raptr home" className="rounded-md">
          <Wordmark />
        </Link>
        {flavor && <FlavorBadge label={flavor} />}
      </div>

      <div className="px-2 pb-2">
        <Link
          to="/new"
          className="flex h-8 items-center gap-2 rounded-md border border-dashed px-2.5 font-mono text-[0.7rem] tracking-wider text-muted-foreground uppercase transition-colors hover:border-brand/60 hover:text-foreground"
          activeProps={{ className: "border-brand/60 text-foreground bg-brand-wash" }}
          title={`New server (${modKey}N)`}
        >
          <Plus className="size-3.5" />
          New server
        </Link>
      </div>

      <div className="flex items-center justify-between px-4 pt-2 pb-1">
        <span className="font-mono text-[0.65rem] tracking-[0.2em] text-muted-foreground uppercase">
          Servers
        </span>
        {list.length > 0 && (
          <span className="font-mono text-[0.65rem] text-muted-foreground tabular-nums">
            {up}/{list.length} on
          </span>
        )}
      </div>

      <ul className="min-h-0 flex-1 overflow-y-auto px-2 pb-2">
        {list.map((s, i) => (
          <li key={s.id}>
            <Link
              to="/servers/$id"
              params={{ id: s.id }}
              className="group flex items-center gap-2.5 rounded-md px-2 py-1.5 text-sm transition-colors hover:bg-muted"
              activeProps={{ className: "bg-muted [&_.name]:text-foreground" }}
              title={i < 9 ? `${s.name} (${modKey}${i + 1})` : s.name}
            >
              <StateDot state={s.state} />
              <span className="min-w-0 flex-1">
                <span className="name block truncate text-foreground/85">{s.name}</span>
                <span className="block truncate text-xs text-muted-foreground">
                  {s.game ?? s.recipe}
                </span>
              </span>
              {s.players && s.state === "running" && (
                <span className="font-mono text-[0.65rem] text-muted-foreground tabular-nums">
                  {s.players.online}/{s.players.max}
                </span>
              )}
            </Link>
          </li>
        ))}
        {servers.isSuccess && list.length === 0 && (
          <li className="px-2 py-3 text-xs text-muted-foreground">No servers yet.</li>
        )}
      </ul>

      <div className="flex flex-col gap-1 border-t p-2">
        {update.data && <UpdateNotice update={update.data} />}
        <Link
          to="/settings/$section"
          params={{ section: "general" }}
          className="flex h-8 items-center gap-2 rounded-md px-2 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
          activeProps={{ className: "bg-muted text-foreground" }}
          title={`Settings (${modKey},)`}
        >
          <Settings className="size-4" />
          Settings
        </Link>
      </div>
    </nav>
  );
}

/** Development and beta builds say so, and say when they're on the test servers. */
function FlavorBadge({ label }: { label: string }) {
  return (
    <span
      className="ml-auto flex flex-col items-end gap-0.5"
      title={
        usingFake
          ? `${label === "DEV" ? "Development" : "Beta"} build, on made-up test servers (Develop → Use Real Servers)`
          : `${label === "DEV" ? "Development" : "Beta"} build: Develop menu has the Web Inspector`
      }
    >
      <span className="rounded border border-brand/50 bg-brand-wash px-1.5 py-px font-mono text-[0.6rem] font-semibold tracking-[0.2em] text-brand">
        {label}
      </span>
      {inDesktop && usingFake && (
        <span className="font-mono text-[0.55rem] tracking-wider text-muted-foreground uppercase">
          Test servers
        </span>
      )}
    </span>
  );
}
