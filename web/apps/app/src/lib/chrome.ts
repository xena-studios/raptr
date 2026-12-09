// The window's own controls: whether it's full screen (macOS hides the window buttons
// then), whether the sidebar is folded away, and where back and forward can go.
import { useEffect, useState, useSyncExternalStore } from "react";
import { inDesktop } from "./raptr";

export const isMac = typeof navigator !== "undefined" && /Mac/.test(navigator.platform);
export const modKey = isMac ? "⌘" : "Ctrl+";

/** The title strip's height, with the macOS window buttons centred in it
 *  (crates/raptr-desktop/src/window.rs places them). */
export const TOPBAR = 52;

/** Where the sidebar toggle sits: after the window buttons, or at the edge. */
export function useControlsLeft(): number {
  return useWindowButtons() ? 84 : 10;
}

/** Room for the macOS window buttons at the top left (the desktop app draws over the
 *  title bar there). */
export function useWindowButtons(): boolean {
  const fullscreen = useFullscreen();
  return inDesktop && isMac && !fullscreen;
}

/** Whether the window is full screen. */
export function useFullscreen(): boolean {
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

export function toggleSidebar(): void {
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

/** The widest it may be: the screen beside it keeps at least 640px. */
export function maxSidebarWidth(): number {
  return Math.max(SIDEBAR_MIN, Math.min(420, window.innerWidth - 640));
}

export function setSidebarWidth(next: number, save = false): void {
  width.set(Math.round(Math.min(maxSidebarWidth(), Math.max(SIDEBAR_MIN, next))));
  if (!save) return;
  try {
    localStorage.setItem(WIDTH_KEY, String(width.get()));
  } catch {
    // Not remembered.
  }
}

/** Opens the sidebar if it's folded away. */
export function showSidebar(): void {
  if (!sidebar.get()) toggleSidebar();
}

// Back and forward: where this window is in its own history, and how far it went.
type HistoryLike = {
  subscribe: (cb: (o: { action: { type: string; index?: number } }) => void) => () => void;
  back: () => void;
  forward: () => void;
};
const position = store({ at: 0, end: 0 });

/** Follows the router's history (called once, with the router's). */
export function trackHistory(history: HistoryLike): () => void {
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
