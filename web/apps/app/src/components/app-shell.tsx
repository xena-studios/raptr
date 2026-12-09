import { useQuery } from "@tanstack/react-query";
import { Outlet, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { CrashNotice } from "@/components/crash-notice";
import { Sidebar, sidebarOrder } from "@/components/sidebar";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr } from "@/lib/raptr";
import { type ThemeChoice, type ThemeStyle, useTheme } from "@/lib/theme";
import { checkForUpdate } from "@/lib/updates";

/** The window: the sidebar and the screen beside it. */
export function AppShell() {
  const settings = useQuery(q.settings()).data?.settings;
  useTheme(
    (settings?.theme as ThemeChoice) ?? "system",
    (settings?.theme_style as ThemeStyle) ?? "standard",
    Number(settings?.text_size ?? 16),
  );
  useShortcuts();

  return (
    <div className="flex h-full">
      <Sidebar />
      <main className="relative flex min-w-0 flex-1 flex-col overflow-hidden">
        <CrashNotice />
        <div className="relative min-h-0 flex-1 overflow-hidden">
          <Outlet />
        </div>
      </main>
    </div>
  );
}

// On macOS the desktop app's menu bar owns ⌘N, ⌘, and the text size keys, and sends
// them here as `raptr:menu` events (crates/raptr-desktop/src/menu.rs).
const menuBar = inDesktop && typeof navigator !== "undefined" && /Mac/.test(navigator.platform);

/** ⌘N new server, ⌘, settings, ⌘1–9 the servers in the sidebar's order (groups too), ⌘+ ⌘− ⌘0
 *  text size; and the same from the macOS menu bar. */
function useShortcuts() {
  const navigate = useNavigate();
  const servers = useQuery(q.servers()).data;
  const settings = useQuery(q.settings()).data?.settings;
  const size = Number(settings?.text_size ?? 16);
  useEffect(() => {
    const setSize = (next: number) => {
      const clamped = Math.min(24, Math.max(12, next));
      if (clamped === size) return;
      void raptr
        .call("settings_set", { text_size: clamped })
        .then((r) => queryClient.setQueryData(q.settings().queryKey, r));
    };
    const onMenu = (e: Event) => {
      switch ((e as CustomEvent<string>).detail) {
        case "new":
          return void navigate({ to: "/new" });
        case "settings":
          return void navigate({ to: "/settings/$section", params: { section: "general" } });
        case "updates":
          void navigate({ to: "/settings/$section", params: { section: "general" } });
          return void queryClient
            .fetchQuery({ queryKey: ["app-update"], queryFn: checkForUpdate, retry: false })
            .catch(() => {});
        case "text-bigger":
          return setSize(size + 1);
        case "text-smaller":
          return setSize(size - 1);
        case "text-reset":
          return setSize(16);
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
      if (menuBar && /^[n,=\-0]$/.test(e.key)) return;
      if (e.key === "=" || e.key === "+") {
        e.preventDefault();
        setSize(size + 1);
        return;
      }
      if (e.key === "-") {
        e.preventDefault();
        setSize(size - 1);
        return;
      }
      if (e.key === "0") {
        e.preventDefault();
        setSize(16);
        return;
      }
      if (e.shiftKey) return;
      if (e.key === "n") {
        e.preventDefault();
        void navigate({ to: "/new" });
      } else if (e.key === ",") {
        e.preventDefault();
        void navigate({ to: "/settings/$section", params: { section: "general" } });
      } else if (/^[1-9]$/.test(e.key)) {
        const server = sidebarOrder(servers ?? []).flat[Number(e.key) - 1];
        if (!server) return;
        e.preventDefault();
        void navigate({ to: "/servers/$id", params: { id: server.id } });
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("raptr:menu", onMenu);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("raptr:menu", onMenu);
    };
  }, [navigate, servers, size]);
}
