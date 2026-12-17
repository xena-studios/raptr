// The web app as an installed app (cloud.raptr.dev): whether the browser is online, a new
// version waiting in the service worker (src/sw.js), and recovering when a deploy has
// replaced the code this tab was loaded with.
import { useSyncExternalStore } from "react";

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
      return () => {
        listeners.delete(l);
      };
    },
  };
}

// Online or not, as the browser knows it (it can say online with no real connection; the
// Cloud calls then fail on their own).
const online = store(typeof navigator === "undefined" ? true : navigator.onLine);
if (typeof window !== "undefined") {
  window.addEventListener("online", () => online.set(true));
  window.addEventListener("offline", () => online.set(false));
}

export function useOnline(): boolean {
  return useSyncExternalStore(online.subscribe, online.get);
}

// A new version, installed and waiting for this tab to let it take over.
const waiting = store<ServiceWorker | null>(null);
// Whether this page asked the waiting version to take over (so its arrival reloads).
let taking = false;

export function useUpdateReady(): boolean {
  return useSyncExternalStore(waiting.subscribe, () => waiting.get() !== null);
}

/** "Reload": the waiting version takes over, and the page reloads with it. */
export function applyUpdate(): void {
  const worker = waiting.get();
  if (!worker) {
    location.reload();
    return;
  }
  taking = true;
  worker.postMessage({ type: "skip-waiting" });
}

/** Registers the service worker, and watches for a new version: it waits (open tabs keep
 *  the code they have) until "Reload" lets it in. */
export function registerServiceWorker(): void {
  if (!("serviceWorker" in navigator)) return;
  navigator.serviceWorker.addEventListener("controllerchange", () => {
    if (!taking) return;
    taking = false;
    location.reload();
  });
  const offer = (worker: ServiceWorker | null) => {
    // With no worker in charge yet it's the first install, not an update.
    if (worker && navigator.serviceWorker.controller) waiting.set(worker);
  };
  void navigator.serviceWorker
    .register("/sw.js")
    .then((reg) => {
      offer(reg.waiting);
      reg.addEventListener("updatefound", () => {
        const worker = reg.installing;
        worker?.addEventListener("statechange", () => {
          if (worker.state === "installed") offer(worker);
        });
      });
      // A tab left open for days still hears about new versions.
      document.addEventListener("visibilitychange", () => {
        if (document.visibilityState === "visible") void reg.update().catch(() => {});
      });
    })
    .catch(() => {});
}

// Code a deploy removed ------------------------------------------------------------------

/** A lazily loaded piece of code that couldn't be fetched (a deploy replaced it, or the
 *  connection dropped). Only a reload can fix it: the browser caches the failed import. */
export function isChunkLoadError(error: unknown): boolean {
  const text = error instanceof Error ? `${error.name} ${error.message}` : String(error);
  return /dynamically imported module|Importing a module script failed|Unable to preload CSS|module script|ChunkLoadError|Load failed for the module/i.test(
    text,
  );
}

const RELOADED = "raptr.reloadedForCode";

/** Reloads the page for code a deploy removed, once: if it fails again soon after, the
 *  error shows instead of a reload loop. */
export function reloadForMissingCode(): boolean {
  try {
    const last = Number(sessionStorage.getItem(RELOADED));
    if (last && Date.now() - last < 60_000) return false;
    sessionStorage.setItem(RELOADED, String(Date.now()));
  } catch {
    // No session storage: reload anyway (a loop needs a second failure right after).
  }
  location.reload();
  return true;
}

/** Vite's signal that a lazily loaded file couldn't be fetched: reload once, rather than
 *  crash the window. */
export function watchMissingCode(): void {
  window.addEventListener("vite:preloadError", (event) => {
    if (reloadForMissingCode()) event.preventDefault();
  });
}
