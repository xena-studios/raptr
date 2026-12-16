import { useQuery } from "@tanstack/react-query";
import { Outlet, useNavigate, useRouter, useRouterState } from "@tanstack/react-router";
import { PanelLeft, PanelLeftClose } from "lucide-react";
import { type CSSProperties, useEffect } from "react";
import { CrashNotice } from "@/components/crash-notice";
import { MachineDialogs } from "@/components/machines";
import { SettingsModal } from "@/components/settings-modal";
import { Sidebar } from "@/components/sidebar";
import { Tip } from "@/components/tip";
import { toast } from "@/components/ui/toast";
import {
  isMac,
  modKey,
  setDrawer,
  TOPBAR,
  titleContentLeft,
  toggleSidebar,
  useControlsLeft,
  useDrawerOpen,
  usePhone,
  useSidebarOpen,
} from "@/lib/chrome";
import { preloadAfterStart } from "@/lib/chunks";
import { useCloudMe } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { onServerDeleted } from "@/lib/live";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr, webBuild } from "@/lib/raptr";
import { sidebarOrder } from "@/lib/servers";
import { openSettings } from "@/lib/settings-modal";
import { type ThemeChoice, type ThemeStyle, useTheme } from "@/lib/theme";
import { appUpdateQuery } from "@/lib/updates";

/** The window: the sidebar and the screen beside it. */
export function AppShell() {
  const settings = useQuery(q.settings()).data?.settings;
  useTheme(
    (settings?.theme as ThemeChoice) ?? "system",
    (settings?.theme_style as ThemeStyle) ?? "standard",
    Number(settings?.text_size ?? 16),
  );
  useShortcuts();
  useLeaveDeleted();

  const phone = usePhone();
  const drawer = useDrawerOpen();
  // The web app signed out (or still asking) is only its sign-in screens: no sidebar.
  const me = useCloudMe();
  const bare = webBuild && !me;
  // The screens a click away, fetched while the app is idle (not for the web app's
  // sign-in screens: someone signing in needs none of them yet).
  useEffect(() => {
    if (!bare) preloadAfterStart();
  }, [bare]);
  const docked = useSidebarOpen() && !phone && !bare;
  const open = docked;
  const left = useControlsLeft();
  // Going somewhere closes the phone's drawer.
  const href = useRouterState({ select: (st) => st.location.href });
  useEffect(() => {
    void href;
    setDrawer(false);
  }, [href]);

  return (
    <div className="relative flex h-full">
      {docked && <Sidebar />}
      {phone && !bare && (
        // The phone's sidebar slides over the screen from the left and back the same way.
        // It stays mounted (inert while shut), so a tap mid-slide turns it around.
        <>
          <div
            aria-hidden="true"
            onClick={() => setDrawer(false)}
            className={cn(
              "fixed inset-0 z-30 bg-black/35 transition-opacity duration-300 ease-out dark:bg-black/60",
              drawer ? "opacity-100" : "pointer-events-none opacity-0",
            )}
          />
          <div
            inert={!drawer}
            className={cn(
              "fixed inset-y-0 left-0 z-30 flex shadow-2xl transition-[translate,visibility] duration-300 ease-(--ease-drawer)",
              drawer ? "translate-x-0" : "invisible -translate-x-full",
            )}
          >
            <Sidebar drawer />
          </div>
        </>
      )}
      <main
        // With the sidebar folded away, the window buttons and the toggle sit over the
        // page's top left: title rows make room with --titlebar-inset, so nothing moves
        // down (the .title-row utility).
        style={
          {
            "--titlebar-inset": open || bare ? "0px" : `${titleContentLeft(left)}px`,
          } as CSSProperties
        }
        className="relative flex min-w-0 flex-1 flex-col overflow-hidden"
      >
        <CrashNotice />
        <div className="relative min-h-0 flex-1 overflow-hidden">
          <Outlet />
        </div>
      </main>
      {!bare && <SidebarToggle />}
      <SettingsModal />
      <MachineDialogs />
    </div>
  );
}

/** The open server was deleted (from the CLI or an AI tool, say): back to the overview. */
function useLeaveDeleted() {
  const router = useRouter();
  useEffect(
    () =>
      onServerDeleted((id) => {
        const open = router.state.matches.some(
          (m) => m.routeId === "/servers/$id" && (m.params as { id?: string }).id === id,
        );
        if (open) void router.navigate({ to: "/" });
      }),
    [router],
  );
}

/** Beside the window buttons: fold the sidebar away or bring it back. It stays put
 *  either way; back and forward sit in the sidebar's title strip. */
function SidebarToggle() {
  const left = useControlsLeft();
  const phone = usePhone();
  const drawer = useDrawerOpen();
  const docked = useSidebarOpen();
  const open = phone ? drawer : docked;
  return (
    <div style={{ left, height: TOPBAR }} className="absolute top-0 z-40 flex items-center">
      <Tip label={`${open ? "Hide" : "Show"} the sidebar (${modKey}B)`}>
        <button
          type="button"
          onClick={toggleSidebar}
          aria-label={open ? "Hide the sidebar" : "Show the sidebar"}
          className="grid size-7 place-items-center rounded-sm text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground coarse:size-9"
        >
          {open ? <PanelLeftClose className="size-4" /> : <PanelLeft className="size-4" />}
        </button>
      </Tip>
    </div>
  );
}

/** Typing somewhere: the editors and console keep their own ⌘[ and ⌘]. */
const typing = (t: EventTarget | null) =>
  t instanceof HTMLElement &&
  (t.isContentEditable || t.closest("input, textarea, select, .monaco-editor, .xterm") !== null);

// On macOS the desktop app's menu bar owns ⌘N, ⌘, and the text size keys, and sends
// them here as `raptr:menu` events (crates/raptr-desktop/src/menu.rs).
const menuBar = inDesktop && isMac;

/** ⌘N new server, ⌘, settings, ⌘1–9 the servers in the sidebar's order (groups too), ⌘+ ⌘− ⌘0
 *  text size, ⌘B the sidebar, ⌘[ ⌘] back and forward; and the same from the macOS menu bar. */
function useShortcuts() {
  const navigate = useNavigate();
  const router = useRouter();
  const servers = useQuery(q.servers()).data;
  const settings = useQuery(q.settings()).data?.settings;
  const size = Number(settings?.text_size ?? 16);
  useEffect(() => {
    const setSize = (next: number) => {
      const clamped = Math.min(24, Math.max(12, next));
      if (clamped === size) return;
      void raptr
        .call("settings_set", { text_size: clamped })
        .then((r) => queryClient.setQueryData(q.settings().queryKey, r))
        .catch((e: unknown) => toast.error("Couldn't change the text size", message(e)));
    };
    const onMenu = (e: Event) => {
      switch ((e as CustomEvent<string>).detail) {
        case "new":
          return void navigate({ to: "/new" });
        case "settings":
          return openSettings();
        case "updates":
          openSettings("general");
          return void queryClient.fetchQuery(appUpdateQuery).catch(() => {});
        case "text-bigger":
          return setSize(size + 1);
        case "text-smaller":
          return setSize(size - 1);
        case "text-reset":
          return setSize(16);
        case "sidebar":
          return toggleSidebar();
        case "back":
          return router.history.back();
        case "forward":
          return router.history.forward();
      }
    };
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey) return;
      // The editors, the console and text fields keep their own ⌘[ and ⌘] (and the menu
      // bar mustn't take them either).
      if ((e.key === "[" || e.key === "]") && typing(e.target)) {
        e.preventDefault();
        return;
      }
      if (menuBar && /^[n,=\-0b[\]]$/.test(e.key)) return;
      if (e.key === "b" && !e.shiftKey) {
        e.preventDefault();
        toggleSidebar();
        return;
      }
      if ((e.key === "[" || e.key === "]") && !e.shiftKey && !typing(e.target)) {
        e.preventDefault();
        if (e.key === "[") router.history.back();
        else router.history.forward();
        return;
      }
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
        openSettings();
      } else if (/^[1-9]$/.test(e.key)) {
        const server = sidebarOrder(servers ?? []).flat[Number(e.key) - 1];
        if (!server) return;
        e.preventDefault();
        void navigate({ to: "/servers/$id", params: { id: server.id } });
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("raptr:menu", onMenu);
    // A menu command that opened the window comes in its address (menu.rs), once the
    // settings (the text size) are known.
    if (settings) {
      const pending = takeMenuCommand();
      if (pending) onMenu(new CustomEvent("raptr:menu", { detail: pending }));
    }
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("raptr:menu", onMenu);
    };
  }, [navigate, router, servers, settings, size]);
}

/** The `?menu=` command the window was opened with, taken out of the address. */
function takeMenuCommand(): string | null {
  const url = new URL(window.location.href);
  const command = url.searchParams.get("menu");
  if (command === null) return null;
  url.searchParams.delete("menu");
  window.history.replaceState(window.history.state, "", url);
  return command;
}
