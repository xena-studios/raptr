// The window's own controls: where the sidebar toggle sits (beside the macOS window
// buttons, which full screen hides), the sidebar's width and whether it's folded away,
// and where back and forward can go.
import { useEffect, useSyncExternalStore } from "react";
import { inDesktop } from "./raptr";

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl+";

/** The title strip's height, with the macOS window buttons centred in it
 *  (crates/raptr-desktop/src/window.rs places them). */
export const TOPBAR = 52;

/** The toggle's width; the title strip's content starts this far after it. */
const TOGGLE = 28;
const AFTER_TOGGLE = 10;

/** Where a title strip's own content starts: past the window buttons and the toggle. */
export function titleContentLeft(controlsLeft: number): number {
  return controlsLeft + TOGGLE + AFTER_TOGGLE;
}

/** A tiny store: a value, who's listening, and a way to change it. */
function store<T>(initial: T) {
  let value = initial;
  const listeners = new Set<() => void>();
  return {
    get: () => value,
    set(next: T) {
      if (Object.is(next, value)) return;
      value = next;
      for (const l of listeners) l();
    },
    subscribe(l: () => void) {
      listeners.add(l);
      return () => listeners.delete(l);
    },
  };
}

// Full screen, where macOS hides the window buttons: one watcher for the whole app,
// asking the window only once a resize settles.
const fullscreen = store(false);
let watching = false;
function watchFullscreen(): void {
  if (watching || !inDesktop || !isMac) return;
  watching = true;
  void import("@tauri-apps/api/window").then(({ getCurrentWindow }) => {
    const win = getCurrentWindow();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const check = () => void win.isFullscreen().then(fullscreen.set);
    check();
    void win.onResized(() => {
      clearTimeout(timer);
      timer = setTimeout(check, 120);
    });
  });
}

/** Where the sidebar toggle sits: after the macOS window buttons, or at the edge (in
 *  full screen, and outside the desktop app). */
export function useControlsLeft(): number {
  useEffect(watchFullscreen, []);
  const full = useSyncExternalStore(fullscreen.subscribe, fullscreen.get);
  return inDesktop && isMac && !full ? 84 : 10;
}

// The sidebar, shown or folded away; remembered on this computer.
const SIDEBAR_KEY = "raptr.sidebar";
const sidebar = store(
  (() => {
    try {
      return localStorage.getItem(SIDEBAR_KEY) !== "hidden";
    } catch {
      return true;
    }
  })(),
);

export function useSidebarOpen(): boolean {
  return useSyncExternalStore(sidebar.subscribe, sidebar.get);
}

// Phones (and very narrow windows): the sidebar is a drawer over the screen, closed
// until the toggle opens it, and closed again by going somewhere.
const PHONE = "(max-width: 767px)";
const phoneQuery =
  typeof window !== "undefined" && typeof window.matchMedia === "function"
    ? window.matchMedia(PHONE)
    : null;

export function usePhone(): boolean {
  return useSyncExternalStore(
    (l) => {
      phoneQuery?.addEventListener("change", l);
      return () => phoneQuery?.removeEventListener("change", l);
    },
    () => phoneQuery?.matches ?? false,
  );
}

const drawer = store(false);

export function useDrawerOpen(): boolean {
  return useSyncExternalStore(drawer.subscribe, drawer.get);
}

export function setDrawer(open: boolean): void {
  drawer.set(open);
}

export function toggleSidebar(): void {
  if (phoneQuery?.matches) {
    drawer.set(!drawer.get());
    return;
  }
  const next = !sidebar.get();
  sidebar.set(next);
  try {
    localStorage.setItem(SIDEBAR_KEY, next ? "shown" : "hidden");
  } catch {
    // Not remembered; it still toggles.
  }
}

// The sidebar's width, dragged by its edge; remembered on this computer.
const WIDTH_KEY = "raptr.sidebar.width";
export const SIDEBAR_DEFAULT = 272;
export const SIDEBAR_MIN = 232;
const width = store(
  (() => {
    try {
      const n = Number(localStorage.getItem(WIDTH_KEY));
      return Number.isFinite(n) && n >= SIDEBAR_MIN ? n : SIDEBAR_DEFAULT;
    } catch {
      return SIDEBAR_DEFAULT;
    }
  })(),
);

export function useSidebarWidth(): number {
  return useSyncExternalStore(width.subscribe, width.get);
}

/** A width the sidebar may have: at least SIDEBAR_MIN, at most 420, and the screen
 *  beside it keeps 640px. */
export function clampSidebarWidth(next: number): number {
  const max = Math.max(SIDEBAR_MIN, Math.min(420, window.innerWidth - 640));
  return Math.round(Math.min(max, Math.max(SIDEBAR_MIN, next)));
}

/** Sets and remembers the sidebar's width. */
export function setSidebarWidth(next: number): void {
  width.set(clampSidebarWidth(next));
  try {
    localStorage.setItem(WIDTH_KEY, String(width.get()));
  } catch {
    // Not remembered.
  }
}

// Back and forward: where this window is in its own history, and how far it went.
type HistoryLike = {
  location: { state: unknown };
  subscribe: (cb: (o: { action: { type: string; index?: number } }) => void) => () => void;
  back: () => void;
  forward: () => void;
};
const position = store({ at: 0, end: 0 });

/** Follows the router's history (called once, with the router's). */
export function trackHistory(history: HistoryLike): () => void {
  // After a reload the router's own index says how far back there is to go.
  const index = (history.location.state as { __TSR_index?: unknown } | null)?.__TSR_index;
  if (typeof index === "number" && index > 0) position.set({ at: index, end: index });
  return history.subscribe(({ action }) => {
    const { at, end } = position.get();
    switch (action.type) {
      case "PUSH":
        position.set({ at: at + 1, end: at + 1 });
        break;
      case "BACK":
        position.set({ at: Math.max(0, at - 1), end });
        break;
      case "FORWARD":
        position.set({ at: Math.min(end, at + 1), end });
        break;
      case "GO": {
        const to = Math.min(end, Math.max(0, at + (action.index ?? 0)));
        position.set({ at: to, end });
        break;
      }
    }
  });
}

export function useHistoryPosition(): { canBack: boolean; canForward: boolean } {
  const p = useSyncExternalStore(position.subscribe, position.get);
  return { canBack: p.at > 0, canForward: p.at < p.end };
}
