import { RaptrClient, type Transport } from "@raptr/protocol";
import { FakeEngine } from "@raptr/protocol/fake";
import { describe, expect, it } from "vitest";
import { onMachine } from "./link";
import { download, upload } from "./transfer";

/** The fake engine, with the reply to one call lost (or the call itself) along the way. */
function flaky(engine: FakeEngine, failAt: number, deliver: boolean): Transport {
  let chunks = 0;
  return {
    async call(method, params) {
      if (method === "file_upload_chunk" && (params as { data: string }).data) {
        chunks++;
        if (chunks === failAt) {
          if (deliver) await engine.call(method, params);
          throw new Error("the connection dropped");
        }
      }
      return engine.call(method, params);
    },
    subscribe: (filter, on) => engine.subscribe(filter, on),
  };
}

const text = "a line of a file that's longer than one piece\n".repeat(60_000);
const file = new Blob([text]);

async function readBack(raptr: RaptrClient, path: string): Promise<string> {
  let out = "";
  await download(raptr, "smp", path, async (data) => {
    out += atob(data);
  });
  return out;
}

describe("chunked transfer", () => {
  it("uploads in pieces and reads back the same", async () => {
    const engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const seen: number[] = [];
    const path = await upload(
      raptr,
      file,
      () => raptr.call("file_upload_begin", { id: "smp", path: "big.txt", size: file.size }),
      (done) => seen.push(done),
    );
    expect(path).toBe("big.txt");
    expect(seen.length).toBeGreaterThan(2);
    expect(seen.at(-1)).toBe(file.size);
    expect(await readBack(raptr, "big.txt")).toBe(text);
    engine.dispose();
  });

  it("carries on after a dropped connection, whether the piece arrived or not", async () => {
    for (const deliver of [true, false]) {
      const engine = new FakeEngine({ speed: 0 });
      const raptr = new RaptrClient(flaky(engine, 2, deliver));
      await upload(raptr, file, () =>
        raptr.call("file_upload_begin", { id: "smp", path: "resumed.txt", size: file.size }),
      );
      expect(await readBack(raptr, "resumed.txt")).toBe(text);
      engine.dispose();
    }
  });

  it("an upload that's stopped is thrown away", async () => {
    const engine = new FakeEngine({ speed: 0 });
    const raptr = new RaptrClient(engine);
    const stop = new AbortController();
    const going = upload(
      raptr,
      file,
      () => raptr.call("file_upload_begin", { id: "smp", path: "stopped.txt", size: file.size }),
      () => stop.abort(),
      stop.signal,
    );
    await expect(going).rejects.toThrow("Stopped");
    await expect(readBack(raptr, "stopped.txt")).rejects.toThrow();
    engine.dispose();
  });
});

describe("links on another machine", () => {
  it("a server's address gets the machine; others and this computer's stay", () => {
    expect(
      onMachine({ to: "/servers/$id/$tab", params: { id: "smp", tab: "files" } }, "box"),
    ).toEqual({
      to: "/m/$machine/servers/$id/$tab",
      params: { id: "smp", tab: "files", machine: "box" },
    });
    expect(onMachine({ to: "/servers/$id", params: { id: "smp" } }, "local")).toEqual({
      to: "/servers/$id",
      params: { id: "smp" },
    });
    expect(onMachine({ to: "/" }, "box")).toEqual({ to: "/" });
    expect(onMachine({ to: "/databases/$host", params: { host: "mariadb" } }, "box")).toEqual({
      to: "/m/$machine/databases/$host",
      params: { host: "mariadb", machine: "box" },
    });
    expect(onMachine({ to: "/databases" }, "box").to).toBe("/m/$machine/databases");
    // Only whole parts of the address: /databasesx isn't /databases.
    expect(onMachine({ to: "/databasesx" }, "box").to).toBe("/databasesx");
  });
});
