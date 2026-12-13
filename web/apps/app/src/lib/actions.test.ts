import { RpcError } from "@raptr/protocol";
import { describe, expect, it } from "vitest";
import { askText, needsConfirm } from "./actions";

describe("asking before a start", () => {
  it("shows the engine's question without its note for AI tools", () => {
    const e = new RpcError(
      -32001,
      'This server came from a file. Starting it runs its programs on your computer. Ask the user, then call again with "confirm": true.',
    );
    expect(needsConfirm(e)).toBe(true);
    expect(askText(e)).toBe(
      "This server came from a file. Starting it runs its programs on your computer.",
    );
    expect(needsConfirm(new RpcError(-32000, "nope"))).toBe(false);
  });
});
