import { describe, expect, it } from "vitest";
import { parseMotd, plainMotd } from "./motd";

describe("motd", () => {
  it("reads colours, styles, resets and lines", () => {
    const lines = parseMotd("§aGreen §lbold§r plain\\n§7second");
    expect(lines).toHaveLength(2);
    expect(lines[0]?.[0]).toMatchObject({ text: "Green ", color: "#55FF55", bold: false });
    expect(lines[0]?.[1]).toMatchObject({ text: "bold", color: "#55FF55", bold: true });
    expect(lines[0]?.[2]).toMatchObject({ text: " plain", color: null, bold: false });
    expect(lines[1]?.[0]).toMatchObject({ text: "second", color: "#AAAAAA" });
  });

  it("reads the escaped form server.properties uses", () => {
    expect(plainMotd("\\u00A7cHi\\nthere")).toBe("Hi\nthere");
  });

  it("a colour clears the styles before it, like the game", () => {
    const [line] = parseMotd("§lA§cB");
    expect(line?.[1]).toMatchObject({ text: "B", bold: false, color: "#FF5555" });
  });
});
