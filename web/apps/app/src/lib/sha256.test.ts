import { createHash } from "node:crypto";
import { describe, expect, it } from "vitest";
import { Sha256 } from "./sha256";

describe("Sha256", () => {
  it("matches Node's for empty, small, block-sized and pieced input", () => {
    const sizes = [0, 1, 55, 56, 63, 64, 65, 1000, 100_003];
    for (const size of sizes) {
      const data = new Uint8Array(size).map((_, i) => (i * 31 + 7) & 0xff);
      const want = createHash("sha256").update(data).digest("hex");
      expect(new Sha256().update(data).hex()).toBe(want);
      // Fed in uneven pieces, as an upload's chunks would be.
      const pieced = new Sha256();
      for (let at = 0; at < size; at += 37) pieced.update(data.subarray(at, at + 37));
      expect(pieced.hex()).toBe(want);
    }
  });
});
