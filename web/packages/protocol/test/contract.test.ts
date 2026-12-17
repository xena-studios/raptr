// The generated client against the real engine: `raptr serve` on a scratch data folder,
// driven over its control socket. Runs when RAPTR_BIN points at a built `raptr`
// (CI builds it first); skipped otherwise.
import { type ChildProcess, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { connect, type Socket } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { ErrorCode, LineTransport, PROTOCOL_VERSION, RaptrClient, RpcError } from "../src";

const bin = process.env.RAPTR_BIN;
const unix = process.platform !== "win32";

describe.skipIf(!bin || !unix)("the real engine", () => {
  let home: string;
  let engine: ChildProcess;
  let socket: Socket;
  let raptr: RaptrClient;
  let transport: LineTransport;

  beforeAll(async () => {
    // Short: Unix socket paths are limited to about 100 bytes.
    if (!existsSync(bin as string)) {
      throw new Error(
        `RAPTR_BIN is ${bin}, which doesn't exist: build it with \`cargo build -p raptr-cli\``,
      );
    }
    home = mkdtempSync(join(unix ? "/tmp" : tmpdir(), "raptr-contract-"));
    // The engine's errors show up in the test output.
    engine = spawn(bin as string, ["serve"], {
      env: { ...process.env, RAPTR_HOME: home },
      stdio: ["ignore", "ignore", "inherit"],
    });
    const path = join(home, "control.sock");
    for (let i = 0; i < 200 && !existsSync(path); i++) await new Promise((r) => setTimeout(r, 50));
    socket = connect(path);
    transport = new LineTransport((line) => socket.write(line));
    let buffer = "";
    socket.on("data", (chunk) => {
      buffer += chunk.toString("utf8");
      let newline = buffer.indexOf("\n");
      while (newline >= 0) {
        transport.receive(buffer.slice(0, newline));
        buffer = buffer.slice(newline + 1);
        newline = buffer.indexOf("\n");
      }
    });
    socket.on("close", () => transport.close());
    raptr = new RaptrClient(transport);
  }, 20_000);

  afterAll(() => {
    socket?.destroy();
    engine?.kill("SIGTERM");
    rmSync(home, { recursive: true, force: true });
  });

  it("speaks this client's protocol", async () => {
    const hello = await raptr.call("hello");
    expect(hello.app).toBe("raptr");
    expect(hello.protocol).toBe(PROTOCOL_VERSION);
    expect(hello.window).toBe(false);
  });

  it("answers with the generated types' shapes", async () => {
    expect(await raptr.call("list_servers")).toEqual([]);
    const found = await raptr.call("eggs_search", { query: "paper", category: "minecraft" });
    const paper = found.entries[0];
    expect(paper?.egg).toBe("minecraft/paper");
    expect(paper?.runs).toContain("container");
    expect(Array.isArray(paper?.variables)).toBe(true);
    const exported = await raptr.call("egg_export", { egg: "steam/valheim", plain: true });
    expect(exported.format).toBe("PTDL_v2");
    expect(JSON.parse(exported.json).meta.version).toBe("PTDL_v2");
    const subscribed = await raptr.call("subscribe", { console: true, stats: true });
    expect(subscribed.subscribed).toBe(true);
  });

  it("unsubscribes", async () => {
    const stop = transport.subscribe({ console: false, stats: false }, () => {});
    stop();
    expect(await raptr.call("unsubscribe")).toEqual({ subscribed: false, method: "event" });
    // Still answering, and subscribing again works.
    expect(await raptr.call("subscribe", { console: false })).toMatchObject({ subscribed: true });
  });

  it("fails the way the client expects", async () => {
    const missing = await raptr.call("start", { id: "nope" }).catch((e) => e);
    expect(missing).toBeInstanceOf(RpcError);
    // An unknown server has its own code (the app shows "Nothing here").
    expect((missing as RpcError).code).toBe(ErrorCode.NotFound);
    expect((missing as RpcError).isNotFound).toBe(true);
    const typo = await raptr
      .call("list_files", { id: "nope", pathh: "x" } as never)
      .catch((e) => e);
    expect((typo as RpcError).code).toBe(ErrorCode.InvalidParams);
    expect((typo as RpcError).message).toContain("pathh");
  });
});
