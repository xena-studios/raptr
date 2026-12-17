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

// Whether the popup was opened here (a history entry of its own), so closing it can go
// back to where you were instead of adding another entry.
let pushed = false;

/** Opens the settings (at a section), or moves to another section while they're open. */
export function openSettings(section = "general"): void {
  void import("@/router").then(({ router }) => {
    const open = (router.state.location.search as { settings?: unknown }).settings;
    if (typeof open !== "string") pushed = true;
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
    if (pushed) {
      pushed = false;
      router.history.back();
      return;
    }
    void router.navigate({
      to: ".",
      search: (prev: Record<string, unknown>) => {
        const { settings: _, ...rest } = prev;
        return rest;
      },
      replace: true,
    } as never);
  });
}

/** Closes the settings and goes to `to` in place: for when where you were is gone (signing
 *  out of the web app, which then shows its sign-in screen). */
export function leaveSettings(to = "/"): void {
  pushed = false;
  void import("@/router").then(({ router }) => {
    void router.navigate({ to, search: {}, replace: true } as never);
  });
}

/** The popup closed some other way (back, a link): the next close starts afresh. */
export function settingsClosed(): void {
  pushed = false;
}
