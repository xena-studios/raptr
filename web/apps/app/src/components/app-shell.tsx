import { useQuery } from "@tanstack/react-query";
import { Outlet, useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { Sidebar } from "@/components/sidebar";
import { q } from "@/lib/queries";
import { type ThemeChoice, type ThemeStyle, useTheme } from "@/lib/theme";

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
      <main className="relative min-w-0 flex-1 overflow-hidden">
        <Outlet />
      </main>
    </div>
  );
}

/** ⌘N new server, ⌘, settings, ⌘1–9 the servers in the sidebar's order. */
function useShortcuts() {
  const navigate = useNavigate();
  const servers = useQuery(q.servers()).data;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey) return;
      if (e.key === "n") {
        e.preventDefault();
        void navigate({ to: "/new" });
      } else if (e.key === ",") {
        e.preventDefault();
        void navigate({ to: "/settings/$section", params: { section: "general" } });
      } else if (/^[1-9]$/.test(e.key)) {
        const server = servers?.[Number(e.key) - 1];
        if (!server) return;
        e.preventDefault();
        void navigate({ to: "/servers/$id", params: { id: server.id } });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [navigate, servers]);
}
