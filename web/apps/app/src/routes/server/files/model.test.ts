import { describe, expect, it } from "vitest";
import { eachOf } from "./model";

describe("eachOf", () => {
  it("does every item even when some fail, and says how many failed", async () => {
    const done: number[] = [];
    const work = async (n: number) => {
      if (n % 2 === 0) throw new Error(`${n} is locked`);
      done.push(n);
    };
    await expect(eachOf([1, 2, 3, 4, 5], work)).rejects.toThrow("2 of 5 weren't done: 2 is locked");
    expect(done).toEqual([1, 3, 5]);
  });

  it("passes one failure on as it is, and is quiet when all went well", async () => {
    const locked = new Error("it's locked");
    await expect(eachOf([1], () => Promise.reject(locked))).rejects.toBe(locked);
    await expect(eachOf([1, 2], () => Promise.reject(locked))).rejects.toBe(locked);
    await expect(eachOf([1, 2], () => Promise.resolve())).resolves.toBeUndefined();
  });
});
