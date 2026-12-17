// Recovering from code a deploy removed: which errors mean that, and reloading for it once.
import { afterEach, describe, expect, it, vi } from "vitest";
import { isChunkLoadError, reloadForMissingCode } from "./pwa";

describe("isChunkLoadError", () => {
  it("knows each browser's words for a lazy import that failed", () => {
    for (const text of [
      "Failed to fetch dynamically imported module: https://cloud.raptr.dev/assets/new-abc.js",
      "Importing a module script failed.",
      "error loading dynamically imported module: https://cloud.raptr.dev/assets/x.js",
      "Unable to preload CSS for /assets/index-abc.css",
    ])
      expect(isChunkLoadError(new TypeError(text))).toBe(true);
  });

  it("leaves other errors alone", () => {
    expect(isChunkLoadError(new Error('no server with id "x"'))).toBe(false);
    expect(isChunkLoadError("Cannot read properties of undefined")).toBe(false);
  });
});

describe("reloadForMissingCode", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  function stub() {
    const saved = new Map<string, string>();
    const reload = vi.fn();
    vi.stubGlobal("sessionStorage", {
      getItem: (k: string) => saved.get(k) ?? null,
      setItem: (k: string, v: string) => saved.set(k, v),
    });
    vi.stubGlobal("location", { reload });
    return reload;
  }

  it("reloads once, then lets the error show rather than loop", () => {
    vi.useFakeTimers();
    const reload = stub();
    expect(reloadForMissingCode()).toBe(true);
    expect(reloadForMissingCode()).toBe(false);
    expect(reload).toHaveBeenCalledTimes(1);
    // A later deploy, a while after, reloads again.
    vi.advanceTimersByTime(61_000);
    expect(reloadForMissingCode()).toBe(true);
    expect(reload).toHaveBeenCalledTimes(2);
  });
});
