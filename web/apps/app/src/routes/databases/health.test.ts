import { describe, expect, it } from "vitest";
import { nearly, uptime } from "./health";

describe("a database host's health", () => {
  it("says how long it's been up", () => {
    const now = Date.parse("2026-12-12T12:00:00Z");
    expect(uptime("2026-12-12T11:55:30Z", now)).toBe("4 min");
    expect(uptime("2026-12-12T09:46:00Z", now)).toBe("2 h 14 min");
    expect(uptime("2026-12-09T08:00:00Z", now)).toBe("3 d 4 h");
    expect(uptime("2026-12-12T12:00:05Z", now)).toBe("0 min");
  });

  it("warns at 90%, like the engine's alerts", () => {
    expect(nearly(89, 100)).toBe(false);
    expect(nearly(90, 100)).toBe(true);
    expect(nearly(5, 0)).toBe(false);
  });
});
