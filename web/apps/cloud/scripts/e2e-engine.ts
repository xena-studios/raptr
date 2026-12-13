// End to end with nothing faked: the real Worker under `wrangler dev` (local D1), a real
// `raptr serve` linked to it with `raptr link` (and `raptr link confirm`), and a client that signs up with a passkey,
// claims the code, opens a session through the relay, runs the E2E handshake and calls
// list_servers. Then `raptr unlink` takes the machine off the account.
//
// Slow (it starts wrangler), so it runs only with RAPTR_CLOUD_TESTS=1:
//   cargo build -p raptr-cli && RAPTR_CLOUD_TESTS=1 pnpm --filter @raptr/cloud e2e:engine
// RAPTR_BIN names the raptr binary (default: target/debug/raptr), RAPTR_CLOUD_PORT the port
// (default 5261).
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { clientFinish, generateP256, rawPublic } from "@raptr/protocol/link";
import { Passkey } from "../test/helpers/passkey.ts";
import vectors from "../test/vectors/e2e.json" with { type: "json" };

if (process.env.RAPTR_CLOUD_TESTS !== "1") {
  console.log("e2e:engine skipped (set RAPTR_CLOUD_TESTS=1 to run it)");
  process.exit(0);
}

const here = dirname(fileURLToPath(import.meta.url));
const cloudDir = resolve(here, "..");
const repo = resolve(cloudDir, "../../..");
const raptr = process.env.RAPTR_BIN ?? join(repo, "target/debug/raptr");
const port = Number(process.env.RAPTR_CLOUD_PORT ?? 5261);
const base = `http://127.0.0.1:${port}`;
const appOrigin = `http://localhost:${port + 1}`;
const tmp = mkdtempSync(join(tmpdir(), "raptr-cloud-e2e-"));
const children: ChildProcess[] = [];

function cleanup() {
  for (const child of children) {
    try {
      if (child.pid) process.kill(-child.pid, "SIGTERM");
    } catch {
      // already gone
    }
  }
  rmSync(tmp, { recursive: true, force: true });
}

function fail(why: string): never {
  console.error(`e2e:engine FAILED: ${why}`);
  cleanup();
  process.exit(1);
}

process.on("SIGINT", () => fail("interrupted"));
const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function until<T>(what: string, ms: number, check: () => Promise<T | undefined>) {
  const deadline = Date.now() + ms;
  for (;;) {
    const got = await check().catch(() => undefined);
    if (got !== undefined) return got;
    if (Date.now() > deadline) fail(`timed out waiting for ${what}`);
    await sleep(250);
  }
}

// --- The Worker ---------------------------------------------------------------------------

const wrangler = join(cloudDir, "node_modules/.bin/wrangler");
const state = join(tmp, "state");
const key = vectors.tokens.cloud_key;
const envFile = join(tmp, ".env");
writeFileSync(
  envFile,
  [
    `LINK_SIGNING_KEY='${JSON.stringify({ kty: "OKP", crv: "Ed25519", d: key.seed, x: key.public })}'`,
    `CLOUD_URL=${base}`,
    `APP_ORIGIN=${appOrigin}`,
    "RP_ID=localhost",
    "",
  ].join("\n"),
);
execFileSync(wrangler, ["d1", "migrations", "apply", "DB", "--local", "--persist-to", state], {
  cwd: cloudDir,
  env: { ...process.env, CI: "1" },
  stdio: "ignore",
});
const worker = spawn(
  wrangler,
  [
    "dev",
    "--local",
    "--ip",
    "127.0.0.1",
    "--port",
    String(port),
    "--inspector-port",
    String(port + 2),
    "--persist-to",
    state,
    "--env-file",
    envFile,
    "--show-interactive-dev-session=false",
    "--log-level",
    "warn",
  ],
  { cwd: cloudDir, detached: true, stdio: "inherit", env: { ...process.env, CI: "1" } },
);
children.push(worker);
await until("the Worker", 60_000, async () => {
  const res = await fetch(`${base}/health`);
  return res.ok ? true : undefined;
});
console.log(`Worker up on ${base}`);

// --- A client with a cookie jar --------------------------------------------------------------

let cookie = "";
// biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
async function api(method: string, path: string, body?: unknown): Promise<any> {
  const headers: Record<string, string> = { origin: appOrigin };
  if (method !== "GET") headers["x-raptr"] = "1";
  if (body !== undefined) headers["content-type"] = "application/json";
  if (cookie) headers.cookie = cookie;
  const res = await fetch(`${base}${path}`, {
    method,
    headers,
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  const set = res.headers.get("set-cookie");
  if (set?.startsWith("__Host-raptr_session=")) cookie = set.split(";")[0] as string;
  const json = await res.json();
  if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${JSON.stringify(json)}`);
  return json;
}

const passkey = await Passkey.create(appOrigin);
const deviceKey = await generateP256();
const options = await api("POST", "/v1/auth/register/options", { name: "Ada" });
await api("POST", "/v1/auth/register/verify", {
  flow_id: options.flow_id,
  response: await passkey.register(options.options),
  device: { name: "Ada's test", public_key: await rawPublic(deviceKey.publicKey) },
});
console.log("Signed up with a passkey");

// --- The engine ------------------------------------------------------------------------------

const home = join(tmp, "raptr-home");
const engineEnv = { ...process.env, RAPTR_HOME: home, RUST_LOG: "raptr_core=info" };
const serve = spawn(raptr, ["serve"], { detached: true, stdio: "inherit", env: engineEnv });
children.push(serve);
const run = (...args: string[]) =>
  execFileSync(raptr, args, {
    env: engineEnv,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "pipe"],
  }).trim();
// `raptr link` needs the running engine: retry until `raptr serve` answers.
const started = await until("raptr serve", 30_000, async () =>
  JSON.parse(run("link", "--cloud", base, "--json")),
);
if (started.state !== "pairing" || !/^[A-Z2-9]{4}-[A-Z2-9]{4}$/.test(started.code)) {
  fail(`raptr link said ${JSON.stringify(started)}`);
}
console.log(`raptr link: code ${started.code}`);
await api("POST", "/v1/pair/claim", { code: started.code });
// Nothing links until the machine's owner confirms the account that claimed the code.
const claimed = await until("the claim to reach the engine", 30_000, async () => {
  const status = JSON.parse(run("link", "status", "--json"));
  return status.state === "confirm" ? status : undefined;
});
if (claimed.account?.name !== "Ada") fail(`the engine heard ${JSON.stringify(claimed)}`);
run("link", "confirm");
console.log(`Confirmed the claim by ${claimed.account.name}`);
const linked = await until("the engine to connect", 30_000, async () => {
  const status = JSON.parse(run("link", "status", "--json"));
  return status.connection === "connected" ? status : undefined;
});
const machines = await api("GET", "/v1/machines");
const machine = machines.find((m: { id: string }) => m.id === linked.machine_id);
if (!machine?.online) fail(`the machine isn't online: ${JSON.stringify(machines)}`);
console.log(`Linked and connected as ${machine.id}`);

// --- A session through the relay, end-to-end encrypted ---------------------------------------

const { token } = await api("POST", `/v1/machines/${machine.id}/token`);
const { ticket } = await api("POST", `/v1/machines/${machine.id}/ticket`);
const ws = new WebSocket(
  `ws://127.0.0.1:${port}/v1/machines/${machine.id}/session?ticket=${encodeURIComponent(ticket)}`,
);
// biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
const inbox: any[] = [];
let waiter: (() => void) | undefined;
ws.addEventListener("message", (e) => {
  inbox.push(JSON.parse(String(e.data)));
  waiter?.();
});
ws.addEventListener("close", (e) => {
  inbox.push({ t: "socket_closed", code: e.code, reason: e.reason });
  waiter?.();
});
// biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
async function next(t: string): Promise<any> {
  const deadline = Date.now() + 15_000;
  for (;;) {
    const i = inbox.findIndex((f) => f.t === t || f.t === "socket_closed" || f.t === "refused");
    if (i >= 0) {
      const [frame] = inbox.splice(i, 1);
      if (frame.t !== t) fail(`wanted ${t}, got ${JSON.stringify(frame)}`);
      return frame;
    }
    if (Date.now() > deadline) fail(`timed out waiting for ${t}`);
    await new Promise<void>((r) => {
      waiter = r;
      setTimeout(r, 500);
    });
  }
}
await new Promise<void>((r, j) => {
  ws.addEventListener("open", () => r());
  ws.addEventListener("error", () => j(new Error("the session socket failed")));
});
ws.send(JSON.stringify({ t: "open", token }));
const { session } = await next("opened");
const ephemeral = await generateP256();
ws.send(
  JSON.stringify({
    t: "data",
    body: JSON.stringify({ e2e: 1, epk: await rawPublic(ephemeral.publicKey) }),
  }),
);
const hello = await next("data");
const channel = await clientFinish({
  reply: JSON.parse(hello.body),
  ephemeral,
  devicePrivate: deviceKey.privateKey,
  machineId: machine.id,
  machinePublicKey: machine.public_key,
  session,
});
console.log("E2E handshake done (the engine's hello is signed by its machine key)");

// biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
async function call(id: number, method: string): Promise<any> {
  ws.send(
    JSON.stringify({
      t: "data",
      body: await channel.seal(JSON.stringify({ jsonrpc: "2.0", id, method, params: {} })),
    }),
  );
  for (;;) {
    const reply = JSON.parse(await channel.open((await next("data")).body));
    if (reply.id === id) return reply;
  }
}
const servers = await call(1, "list_servers");
if (!Array.isArray(servers.result)) fail(`list_servers said ${JSON.stringify(servers)}`);
const who = await call(2, "hello");
if (who.result?.app !== "raptr") fail(`hello said ${JSON.stringify(who)}`);
const refused = await call(3, "machines_list");
if (refused.error?.code !== -32004)
  fail(`machines_list wasn't refused: ${JSON.stringify(refused)}`);
console.log(`list_servers through Raptr Cloud: ${JSON.stringify(servers.result)}`);
ws.close();

// --- Unlinking from the machine takes it off the account ------------------------------------

run("unlink");
await until("the machine to leave the account", 15_000, async () => {
  const list = await api("GET", "/v1/machines");
  return list.length === 0 ? true : undefined;
});
console.log("raptr unlink: the machine left the account");
console.log("e2e:engine passed");
cleanup();
process.exit(0);
