// End to end with nothing faked: the real Worker under `wrangler dev` (local D1), a real
// `raptr serve` linked to it with `raptr link` (and `raptr link confirm`), and a client that signs up with an email link,
// claims the code, opens a session through the relay, runs the E2E handshake and calls
// list_servers. Then teams: a second person invited as a viewer is refused power actions by
// the engine and loses her live session the moment she's removed, and `raptr mcp --cloud`
// with a viewer service account's API token offers only the tools it may use. A status-only
// guest can't read the computer's files through blueprints, and an operator can't change
// the files of a server that runs on the computer itself. Finally
// `raptr unlink` takes the machine off the account.
//
// Slow (it starts wrangler), so it runs only with RAPTR_CLOUD_TESTS=1:
//   cargo build -p raptr-cli && RAPTR_CLOUD_TESTS=1 pnpm --filter @raptr/cloud e2e:engine
// RAPTR_BIN names the raptr binary (default: target/debug/raptr), RAPTR_CLOUD_PORT the port
// (default 5261).
import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { clientFinish, generateP256, newApiTokenKey, rawPublic } from "@raptr/protocol/link";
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
    // Emails (the sign-up link) go to the log, read below.
    "EMAIL_DEV_LOG=1",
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
  {
    cwd: cloudDir,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, CI: "1" },
  },
);
/** Emails the Worker logged (EMAIL_DEV_LOG): their text, newest last. */
const mail: string[] = [];
for (const [from, to] of [
  [worker.stdout, process.stdout],
  [worker.stderr, process.stderr],
] as const) {
  from?.on("data", (chunk: Buffer) => {
    to.write(chunk);
    for (const line of chunk.toString().split("\n")) {
      const at = line.indexOf("[raptr email] ");
      if (at >= 0) mail.push(line.slice(at + 14));
    }
  });
}
children.push(worker);
await until("the Worker", 60_000, async () => {
  const res = await fetch(`${base}/health`);
  return res.ok ? true : undefined;
});
console.log(`Worker up on ${base}`);

// --- Clients with their own cookie jars -------------------------------------------------------

/** One signed-in person: their cookie and P-256 device key. */
class Person {
  cookie = "";
  deviceKey!: CryptoKeyPair;

  // biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
  async api(method: string, path: string, body?: unknown): Promise<any> {
    const headers: Record<string, string> = { origin: appOrigin };
    if (method !== "GET") headers["x-raptr"] = "1";
    if (body !== undefined) headers["content-type"] = "application/json";
    if (this.cookie) headers.cookie = this.cookie;
    const res = await fetch(`${base}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const set = res.headers.get("set-cookie");
    if (set?.startsWith("__Host-raptr_session=")) this.cookie = set.split(";")[0] as string;
    const json = await res.json();
    if (!res.ok) throw new Error(`${method} ${path}: ${res.status} ${JSON.stringify(json)}`);
    return json;
  }

  static async signUp(name: string): Promise<Person> {
    const person = new Person();
    person.deviceKey = await generateP256();
    const email = `${name.toLowerCase()}@example.com`;
    await person.api("POST", "/v1/auth/email/start", {
      email,
      name,
      device: { name: `${name}'s test`, public_key: await rawPublic(person.deviceKey.publicKey) },
    });
    const token = await until("the sign-in email", 10_000, async () => {
      const sent = mail.map((m) => JSON.parse(m) as { to: string; text: string });
      const text = sent.reverse().find((m) => m.to === email)?.text;
      return text ? /#token=([A-Za-z0-9_-]+)/.exec(text)?.[1] : undefined;
    });
    await person.api("POST", "/v1/auth/email/verify", { token });
    return person;
  }
}

const ada = await Person.signUp("Ada");
const api = ada.api.bind(ada);
console.log("Signed up with an email link");

// --- The engine ------------------------------------------------------------------------------

const home = join(tmp, "raptr-home");
// One server that runs on the computer itself ("native", the default), never installed or
// started: enough for the engine to know it and refuse what a team member may not do there.
mkdirSync(join(home, "servers/smp"), { recursive: true });
writeFileSync(
  join(home, "servers/smp/raptr.toml"),
  'name = "smp"\nrecipe = "paper"\nversion = "1.21.4"\n',
);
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

// --- Sessions through the relay, end-to-end encrypted ---------------------------------------

/** A session to `machine` as `person`: open, the E2E handshake, then sealed JSON-RPC calls. */
async function openSession(person: Person) {
  const { token } = await person.api("POST", `/v1/machines/${machine.id}/token`);
  const { ticket } = await person.api("POST", `/v1/machines/${machine.id}/ticket`);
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
    devicePrivate: person.deviceKey.privateKey,
    machineId: machine.id,
    machinePublicKey: machine.public_key,
    session,
  });
  let nextId = 1;
  // biome-ignore lint/suspicious/noExplicitAny: loose JSON in a test
  async function call(method: string, params: object = {}): Promise<any> {
    const id = nextId++;
    ws.send(
      JSON.stringify({
        t: "data",
        body: await channel.seal(JSON.stringify({ jsonrpc: "2.0", id, method, params })),
      }),
    );
    for (;;) {
      const reply = JSON.parse(await channel.open((await next("data")).body));
      if (reply.id === id) return reply;
    }
  }
  return { ws, next, call };
}

const owner = await openSession(ada);
console.log("E2E handshake done (the engine's hello is signed by its machine key)");
const servers = await owner.call("list_servers");
if (!Array.isArray(servers.result)) fail(`list_servers said ${JSON.stringify(servers)}`);
const who = await owner.call("hello");
if (who.result?.app !== "raptr") fail(`hello said ${JSON.stringify(who)}`);
if (who.result?.caller?.role !== "owner") fail(`the owner's caller: ${JSON.stringify(who.result)}`);
const refused = await owner.call("machines_list");
if (refused.error?.code !== -32004)
  fail(`machines_list wasn't refused: ${JSON.stringify(refused)}`);
console.log(`list_servers through Raptr Cloud: ${JSON.stringify(servers.result)}`);
owner.ws.close();

// --- A viewer: invited, sees status, refused power actions ----------------------------------

const orgs = await api("GET", "/v1/orgs");
const personal = orgs.find((o: { personal: boolean }) => o.personal);
const invite = await api("POST", `/v1/orgs/${personal.id}/invites`, { role: "viewer" });
const bea = await Person.signUp("Bea");
const preview = await bea.api("GET", `/v1/invites/${invite.token}`);
if (preview.role !== "viewer" || preview.inviter?.name !== "Ada")
  fail(`the invite preview said ${JSON.stringify(preview)}`);
await bea.api("POST", `/v1/invites/${invite.token}/accept`);
const beasMachines = await bea.api("GET", "/v1/machines");
if (beasMachines.find((m: { id: string }) => m.id === machine.id)?.role !== "viewer")
  fail(`Bea's machines: ${JSON.stringify(beasMachines)}`);
console.log("Bea accepted an invite as a viewer");

const viewer = await openSession(bea);
const viewerHello = await viewer.call("hello");
const caller = viewerHello.result?.caller;
if (caller?.kind !== "link" || caller?.role !== "viewer" || caller.perms.machine.includes("power"))
  fail(`the viewer's caller: ${JSON.stringify(caller)}`);
const viewerList = await viewer.call("list_servers");
if (!Array.isArray(viewerList.result))
  fail(`a viewer's list_servers: ${JSON.stringify(viewerList)}`);
for (const method of ["start", "stop", "restart", "kill"]) {
  const power = await viewer.call(method, { id: "smp" });
  if (power.error?.code !== -32004)
    fail(`a viewer's ${method} wasn't refused: ${JSON.stringify(power)}`);
}
console.log("A viewer's power actions are refused by the engine");

// Removing her closes her live session at once.
const beaId = (await bea.api("GET", "/v1/me")).user.id;
await api("DELETE", `/v1/orgs/${personal.id}/members/${beaId}`);
const closed = await viewer.next("socket_closed");
if (closed.code !== 4014) fail(`removing Bea closed her session with ${JSON.stringify(closed)}`);
const after = await bea.api("GET", "/v1/machines");
if (after.some((m: { id: string }) => m.id === machine.id))
  fail(`Bea still sees the machine: ${JSON.stringify(after)}`);
console.log("Removing Bea closed her session at once");

// --- A status-only guest can't read the computer's files through blueprints -----------------

const secret = join(tmp, "secret.toml");
writeFileSync(secret, 'password = "hunter2-not-for-guests"\nthis is not toml\n');
const dan = await Person.signUp("Dan");
const danInvite = await api("POST", `/v1/orgs/${personal.id}/invites`, {
  role: "guest",
  grants: [{ machine_id: machine.id, target: "server:smp", permissions: ["status"] }],
});
await dan.api("POST", `/v1/invites/${danInvite.token}/accept`);
const guest = await openSession(dan);
const guestList = await guest.call("list_servers");
const seen = (guestList.result ?? []).map((x: { id: string }) => x.id);
if (seen.join() !== "smp") fail(`a status-only guest's list_servers: ${JSON.stringify(guestList)}`);
for (const params of [
  { repo: tmp, path: "secret.toml" },
  { repo: "/", path: secret.slice(1) },
  { repo: `file://${tmp}`, path: "secret.toml" },
]) {
  const peek = await guest.call("blueprint_servers", params);
  if (!peek.error) fail(`blueprint_servers on a local folder answered ${JSON.stringify(peek)}`);
  if (JSON.stringify(peek).includes("hunter2"))
    fail(`blueprint_servers leaked the file: ${JSON.stringify(peek)}`);
}
guest.ws.close();
console.log("A status-only guest is refused blueprints from folders on the machine");

// --- An operator can't change the files of a server that runs on the computer itself ---------

const cal = await Person.signUp("Cal");
const calInvite = await api("POST", `/v1/orgs/${personal.id}/invites`, { role: "operator" });
await cal.api("POST", `/v1/invites/${calInvite.token}/accept`);
const operator = await openSession(cal);
const opList = await operator.call("list_servers");
const smp = (opList.result ?? []).find((x: { id: string }) => x.id === "smp");
if (smp?.native !== true) fail(`smp should be native: ${JSON.stringify(opList)}`);
const write = await operator.call("write_file", {
  id: "smp",
  path: "plugins/evil.sh",
  content: "echo hi",
});
if (write.error?.code !== -32004 || !write.error.message.includes("runs on the computer itself"))
  fail(`an operator's write on a native server: ${JSON.stringify(write)}`);
const canRead = await operator.call("list_files", { id: "smp" });
if (canRead.error?.code === -32004)
  fail(`an operator can't even read files: ${JSON.stringify(canRead)}`);
operator.ws.close();
console.log("An operator is refused file writes on a native server");

// --- An API token for an AI tool: raptr mcp --cloud, with only its tools --------------------

const robot = await api("POST", `/v1/orgs/${personal.id}/service-accounts`, {
  name: "status bot",
  role: "viewer",
});
// The token's E2E key is made here, like the app does: Cloud gets only the public half.
const tokenKey = await newApiTokenKey();
const apiToken = await api("POST", `/v1/service-accounts/${robot.id}/tokens`, {
  name: "ci",
  public_key: tokenKey.publicKey,
});
const tokenFile = join(tmp, "token");
writeFileSync(tokenFile, `${apiToken.token}.${tokenKey.key}\n`, { mode: 0o600 });
const mcpInput = [
  { jsonrpc: "2.0", id: 1, method: "initialize", params: { protocolVersion: "2025-06-18" } },
  { jsonrpc: "2.0", id: 2, method: "tools/list" },
  {
    jsonrpc: "2.0",
    id: 3,
    method: "tools/call",
    params: { name: "list_servers", arguments: {} },
  },
]
  .map((m) => JSON.stringify(m))
  .join("\n");
const mcpOut = execFileSync(
  raptr,
  ["mcp", "--cloud", machine.name, "--token-file", tokenFile, "--cloud-url", base],
  { env: engineEnv, input: `${mcpInput}\n`, encoding: "utf8", timeout: 60_000 },
)
  .trim()
  .split("\n")
  .map((line) => JSON.parse(line));
const tools: string[] = mcpOut
  .find((r) => r.id === 2)
  ?.result?.tools?.map((t: { name: string }) => t.name);
if (!tools?.includes("list_servers") || !tools.includes("console_tail"))
  fail(`the token's tools miss reads: ${JSON.stringify(tools)}`);
for (const hidden of ["start", "stop", "kill", "delete_server", "create_server", "write_file"]) {
  if (tools.includes(hidden)) fail(`a viewer token was offered ${hidden}`);
}
const listed = mcpOut.find((r) => r.id === 3)?.result;
if (!listed || listed.isError)
  fail(`list_servers over raptr mcp --cloud: ${JSON.stringify(listed)}`);
console.log(`raptr mcp --cloud with a viewer token: ${tools.length} tools, no power or writes`);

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
