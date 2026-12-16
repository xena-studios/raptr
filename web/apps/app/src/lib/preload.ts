// Code fetched before it's needed: lazy screens that can be loaded ahead (on idle, or when
// the pointer or focus comes to the button that opens them), so opening them shows them at
// once instead of a loading state.
import { type ComponentType, createElement, lazy, useState } from "react";

export type Preloadable<P> = ComponentType<P> & {
  /** Fetches the code (once); later calls return the same promise. */
  preload: () => Promise<unknown>;
};

/**
 * `React.lazy` that can be loaded ahead. Once its code is in, it renders straight away:
 * no Suspense fallback, not even for a frame (plain `lazy` suspends once even when its
 * module is already loaded).
 */
export function lazyPreload<P extends object>(
  load: () => Promise<{ default: ComponentType<P> }>,
): Preloadable<P> {
  let loaded: ComponentType<P> | undefined;
  let pending: Promise<{ default: ComponentType<P> }> | undefined;
  const fetch = () => {
    pending ??= load().then(
      (m) => {
        loaded = m.default;
        return m;
      },
      (e: unknown) => {
        // A failed download (offline, a new version deployed) can be tried again.
        pending = undefined;
        throw e;
      },
    );
    return pending;
  };
  const Lazy = lazy(fetch);
  // Chosen once per mount, so a component that started suspended isn't remade (losing its
  // state) when the code arrives.
  // biome-ignore lint/correctness/noComponentHookFactories: made once per lazy screen, at module load (like React.lazy)
  function Component(props: P) {
    const [Which] = useState<ComponentType<P>>(() => loaded ?? Lazy);
    return createElement(Which, props);
  }
  Component.preload = () => fetch().catch(() => {});
  return Component;
}

type IdleWindow = Window & {
  requestIdleCallback?: (cb: () => void, options?: { timeout: number }) => number;
};

/** Runs `task` when the page is idle (soon after, where there's no requestIdleCallback). */
export function whenIdle(task: () => void, timeout = 2000): void {
  if (typeof window === "undefined") return;
  const w = window as IdleWindow;
  if (w.requestIdleCallback) w.requestIdleCallback(task, { timeout });
  else setTimeout(task, 200);
}

// One queue for every preload: one at a time, each started when the page is idle and the
// last has finished, so preloading never competes with what someone actually opens.
const queue: (() => unknown)[] = [];
let running = false;

function drain(): void {
  const task = queue.shift();
  if (!task) {
    running = false;
    return;
  }
  let result: unknown;
  try {
    result = task();
  } catch {
    // Preloading is only ever a head start.
  }
  void Promise.resolve(result)
    .catch(() => {})
    .then(() => whenIdle(drain));
}

/** Runs the tasks one after another, each when the page is idle, after the first paint. */
export function preloadWhenIdle(tasks: (() => unknown)[]): void {
  if (typeof window === "undefined" || tasks.length === 0) return;
  queue.push(...tasks);
  if (running) return;
  running = true;
  // After the first paint: two frames, then idle.
  requestAnimationFrame(() => requestAnimationFrame(() => whenIdle(drain)));
}

/** Props that run `task` when the pointer comes to an element or it gets focus. */
export function onIntent(task: () => unknown) {
  const run = () => {
    try {
      const r = task();
      if (r instanceof Promise) r.catch(() => {});
    } catch {
      // Only a head start.
    }
  };
  return { onPointerEnter: run, onFocus: run };
}
