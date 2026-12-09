// Settings open as a popup over whatever screen you're on: the address carries
// `?settings=<section>`, so back, forward and links work, and closing it leaves you where
// you were. (The old /settings/<section> addresses send you here.)
import { useRouterState } from "@tanstack/react-router";

export function useSettingsSection(): string | undefined {
  return useRouterState({
    select: (s) => {
      const v = (s.location.search as { settings?: unknown }).settings;
      return typeof v === "string" && v ? v : undefined;
    },
  });
}

export function useSettingsOpen(): boolean {
  return useSettingsSection() !== undefined;
}

/** Opens the settings (at a section), or moves to another section while they're open. */
export function openSettings(section = "general"): void {
  void import("@/router").then(({ router }) => {
    const open = (router.state.location.search as { settings?: unknown }).settings;
    void router.navigate({
      to: ".",
      search: (prev: Record<string, unknown>) => ({ ...prev, settings: section }),
      // Moving between sections doesn't stack up history.
      replace: typeof open === "string",
    } as never);
  });
}

export function closeSettings(): void {
  void import("@/router").then(({ router }) => {
    void router.navigate({
      to: ".",
      search: (prev: Record<string, unknown>) => {
        const { settings: _, ...rest } = prev;
        return rest;
      },
    } as never);
  });
}
