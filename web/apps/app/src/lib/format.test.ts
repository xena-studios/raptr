import { describe, expect, it } from "vitest";
import {
  ago,
  bytes,
  gameLine,
  isUp,
  megabytes,
  playerCount,
  stateTone,
  terminalText,
} from "./format";

describe("format", () => {
  it("sizes", () => {
    expect(bytes(512)).toBe("512 B");
    expect(bytes(1536)).toBe("1.5 KB");
    expect(bytes(482_000_000)).toBe("460 MB");
    expect(megabytes(2048)).toBe("2 GB");
    expect(megabytes(1536)).toBe("1.5 GB");
    expect(megabytes(900)).toBe("900 MB");
  });

  it("times relative to now", () => {
    const now = Date.parse("2026-12-07T12:00:00Z");
    expect(ago("2026-12-07T11:59:50Z", now)).toBe("just now");
    expect(ago("2026-12-07T11:30:00Z", now)).toMatch(/30 minutes ago/);
    expect(ago(null, now)).toBe("never");
    expect(ago("not a date", now)).toBe("not a date");
  });

  it("states", () => {
    expect(stateTone("running")).toBe("ok");
    expect(stateTone("installing")).toBe("warn");
    expect(stateTone("crashed")).toBe("danger");
    expect(stateTone("stopped")).toBe("idle");
    expect(isUp("starting")).toBe(true);
    expect(isUp("stopping")).toBe(false);
    expect(gameLine({ game: "Minecraft", version: "1.21.4" })).toBe("Minecraft 1.21.4");
    expect(gameLine({ game: null, version: "" })).toBe("");
  });
});

describe("playerCount", () => {
  it("leaves out a maximum the game doesn't give", () => {
    expect(playerCount({ online: 3, max: 20 })).toBe("3/20");
    expect(playerCount({ online: 3, max: 0 })).toBe("3");
  });
});

describe("terminalText", () => {
  // Rows as xterm keeps them: fixed width, padded with spaces.
  const rows = [
    { text: "[12:00] Done   ", wrapped: false },
    { text: "a long line th", wrapped: false },
    { text: "at wraps once ", wrapped: true },
    { text: "and again     ", wrapped: true },
    { text: "              ", wrapped: false },
  ];
  const row = (i: number) => {
    const r = rows[i];
    return (
      r && {
        isWrapped: r.wrapped,
        translateToString: (trim?: boolean) => (trim ? r.text.trimEnd() : r.text),
      }
    );
  };

  it("joins wrapped rows into the line they came from", () => {
    expect(terminalText(rows.length, row)).toBe(
      "[12:00] Done\na long line that wraps once and again",
    );
  });
});
