// Made-up machines for the fake engine: "box", a Linux box with Raptr and two servers of
// its own, "pi", reachable over SSH but without Raptr until it's installed, and "vps", a
// rented box without Raptr that people reach as root (root@vps). They're
// added with the same methods as the real ones (machines_list, machine_add, …), on this
// computer's fake engine, and each has its own FakeEngine behind its transport.
import type { Event, SubscribeParams } from "../gen/protocol";
import { type ConnectionState, LOCAL, MachineStates, type Machines } from "../machines";
import { ErrorCode, RpcError, type Transport, type Unsubscribe } from "../transport";
import type { FakeCloud } from "./cloud";
import { FakeEngine } from "./index";

interface Ssh {
  host: string;
  user?: string | null;
  port?: number | null;
  identity?: string | null;
}

interface Added {
  id: string;
  name: string;
  ssh: Ssh;
}

/** A computer reachable over SSH, as the fake knows it. */
interface Host {
  installed: boolean;
  running: boolean;
  engine: FakeEngine | null;
  hostname: string;
  seed: "box" | "empty";
}

export interface FakeMachinesOptions {
  /** Start with "box" already added. */
  added?: boolean;
  speed?: number;
}

/** The Host entries the fake's ~/.ssh/config has. */
export const FAKE_SSH_HOSTS = ["box", "pi"];

export class FakeMachines implements Machines {
  private readonly hosts = new Map<string, Host>();
  private readonly added: Added[] = [];
  private readonly states = new MachineStates();
  private readonly offline = new Set<string>();
  private readonly speed: number;
  private readonly localTransport: Transport;
  /** The made-up Raptr Cloud, for "Link this computer" (link_start and friends). */
  cloud?: FakeCloud;
  private link: {
    machine_id: string | null;
    pending: { code: string; expires_at: number } | null;
    /** Claimed by this account, waiting for link_confirm. */
    claimed: { id: string; name: string; email: string | null } | null;
    linked: boolean;
  } = { machine_id: null, pending: null, claimed: null, linked: false };

  constructor(
    readonly local: FakeEngine,
    options: FakeMachinesOptions = {},
  ) {
    this.speed = options.speed ?? 1;
    this.hosts.set("box", {
      installed: true,
      running: true,
      engine: null,
      hostname: "box",
      seed: "box",
    });
    this.hosts.set("pi", {
      installed: false,
      running: false,
      engine: null,
      hostname: "raspberrypi",
      seed: "empty",
    });
    this.hosts.set("vps", {
      installed: false,
      running: false,
      engine: null,
      hostname: "vps",
      seed: "empty",
    });
    local.machines = this;
    this.localTransport = local;
    if (options.added) {
      this.added.push({ id: "box", name: "box", ssh: { host: "box" } });
      this.connect("box");
    }
  }

  // Machines ------------------------------------------------------------------------

  transport(machine: string): Transport {
    if (machine === LOCAL) return this.localTransport;
    return {
      call: async (method, params) => {
        const engine = this.usable(machine);
        return engine.call(method, params);
      },
      subscribe: (filter: SubscribeParams, onEvent: (event: Event) => void): Unsubscribe => {
        // Events flow while the machine is reachable.
        let stop: Unsubscribe | undefined;
        let stopped = false;
        const attach = () => {
          const engine = this.engineOf(machine);
          if (!engine || stopped || stop) return;
          stop = engine.subscribe(filter, (e) => {
            if (!this.offline.has(machine)) onEvent(e);
          });
        };
        attach();
        const unlisten = this.states.on(machine, attach);
        return () => {
          stopped = true;
          unlisten();
          stop?.();
        };
      },
    };
  }

  state(machine: string): ConnectionState {
    return this.states.get(machine);
  }

  onState(machine: string, listener: (state: ConnectionState) => void): Unsubscribe {
    return this.states.on(machine, listener);
  }

  async reconnect(machine: string): Promise<void> {
    this.offline.delete(machine);
    this.connect(machine);
  }

  forget(machine: string): void {
    this.states.delete(machine);
  }

  // For tests and dev mode ------------------------------------------------------------

  /** Takes a machine offline (or brings it back), as if its network dropped. */
  setOffline(machine: string, offline: boolean): void {
    if (offline) {
      this.offline.add(machine);
      this.states.set(machine, { state: "reconnecting", reason: "The connection dropped." });
    } else {
      this.offline.delete(machine);
      this.connect(machine);
    }
  }

  /** Makes a machine's Raptr an older version (the update banner). */
  setVersion(machine: string, version: string): void {
    const engine = this.engineOf(machine);
    if (engine) engine.version = version;
  }

  // The machines methods, on this computer's fake engine -------------------------------

  /** Whether `method` is one of the machines methods this handles. */
  handles(method: string): boolean {
    return method.startsWith("machine") || method.startsWith("link_") || method === "unlink";
  }

  private linkStatus() {
    const { linked, pending, claimed } = this.link;
    return {
      state: linked ? "linked" : claimed ? "confirm" : pending ? "pairing" : "not_linked",
      code: !claimed ? (pending?.code ?? null) : null,
      url: pending && !claimed ? `https://cloud.raptr.dev/pair?code=${pending.code}` : null,
      expires_at: pending?.expires_at ?? null,
      cloud_url: linked || pending ? "https://cloud.raptr.dev" : null,
      machine_id: this.link.machine_id,
      connection: linked ? "connected" : null,
      sessions: 0,
      error: null,
      account: linked || claimed ? (claimed ?? null) : null,
    };
  }

  private linkChanged(): void {
    this.local.linkMachineId = this.link.linked ? this.link.machine_id : null;
    this.local.emitEvent({ type: "link_changed" });
  }

  async handle(method: string, params: Record<string, unknown>): Promise<unknown> {
    switch (method) {
      case "link_status":
        return this.linkStatus();
      case "link_start": {
        if (!this.cloud) throw new RpcError(ErrorCode.Failed, "Raptr Cloud isn't available here.");
        if (this.link.linked)
          throw new RpcError(ErrorCode.Failed, "This computer is already linked.");
        const code = this.cloud.offerLink(this.local, "studio", (id, account) => {
          this.link = { ...this.link, machine_id: id, claimed: account };
          this.linkChanged();
        });
        this.link.pending = { code, expires_at: Math.floor(Date.now() / 1000) + 600 };
        this.linkChanged();
        return this.linkStatus();
      }
      case "link_confirm": {
        if (!this.link.claimed)
          throw new RpcError(ErrorCode.Failed, "nobody has claimed this machine's code");
        if (params.accept === true) this.link = { ...this.link, pending: null, linked: true };
        else {
          if (this.link.machine_id) this.cloud?.dropLink(this.link.machine_id);
          this.link = { machine_id: null, pending: null, claimed: null, linked: false };
        }
        this.linkChanged();
        return this.linkStatus();
      }
      case "link_cancel":
        this.link.pending = null;
        this.linkChanged();
        return this.linkStatus();
      case "unlink":
        if (this.link.machine_id) this.cloud?.dropLink(this.link.machine_id);
        this.link = { machine_id: null, pending: null, claimed: null, linked: false };
        this.linkChanged();
        return this.linkStatus();
      case "machines_list":
        return [
          { id: LOCAL, name: "This Mac", local: true, ssh: null },
          ...this.added.map((m) => ({ ...m, local: false })),
        ];
      case "machine_ssh_hosts":
        return [...FAKE_SSH_HOSTS];
      case "machine_add": {
        const ssh = sshOf(params);
        const host = this.reach(ssh.host);
        const name = String(params.name ?? "").trim() || ssh.host;
        let id = slug(name);
        for (let n = 2; id === LOCAL || this.added.some((m) => m.id === id); n++)
          id = `${slug(name)}-${n}`;
        const machine = { id, name, ssh };
        this.added.push(machine);
        this.changed();
        this.connect(id);
        return {
          machine: { ...machine, local: false },
          ...this.status(host),
        };
      }
      case "machine_rename": {
        const machine = this.find(String(params.id));
        machine.name = String(params.name ?? "").trim() || machine.name;
        this.changed();
        return { ...machine, local: false };
      }
      case "machine_remove": {
        const i = this.added.findIndex((m) => m.id === params.id);
        if (i >= 0) this.added.splice(i, 1);
        this.changed();
        return { removed: i >= 0 };
      }
      case "machine_install": {
        const machine = this.find(String(params.id));
        const host = this.reach(machine.ssh.host);
        const user = typeof params.user === "string" ? params.user.trim() : "";
        // install.sh asks for a normal user when it's run as root (exit 20).
        if (machine.ssh.user === "root" && !user) {
          const refused =
            "raptr install: you're signed in as root, and Raptr runs game servers as a normal user.";
          this.local.emitEvent({ type: "machine_output", machine: machine.id, line: refused });
          return {
            ok: false,
            code: 20,
            error: refused,
            output: [refused],
            root: true,
            warning: null,
          };
        }
        if (user) {
          machine.ssh = { ...machine.ssh, user };
          this.changed();
        }
        const lines = [
          "Downloading Raptr for Linux (aarch64)…",
          "Checking the download's signature… ok",
          "Installed raptr to ~/.local/bin/raptr",
          "Set up the raptr service (systemd, for your user)",
          "Raptr is running.",
        ];
        for (const line of lines) {
          await this.wait(250);
          this.local.emitEvent({
            type: "machine_output",
            machine: machine.id,
            line,
          });
        }
        host.installed = true;
        host.running = true;
        this.connect(machine.id);
        return { ok: true, code: 0, error: null, output: lines, root: false, warning: null };
      }
      case "machine_start": {
        const machine = this.find(String(params.id));
        const host = this.reach(machine.ssh.host);
        if (!host.installed) throw new RpcError(ErrorCode.Failed, "Raptr isn't installed there.");
        host.running = true;
        this.connect(machine.id);
        return {
          ok: true,
          code: 0,
          error: null,
          output: ["Raptr is running."],
          root: false,
          warning: null,
        };
      }
      case "machine_update": {
        const machine = this.find(String(params.id));
        const engine = this.engineOf(machine.id);
        const lines = ["Downloading the newest Raptr…", "Restarting the raptr service…", "Done."];
        for (const line of lines) {
          await this.wait(250);
          this.local.emitEvent({
            type: "machine_output",
            machine: machine.id,
            line,
          });
        }
        if (engine) engine.version = this.local.version;
        this.connect(machine.id);
        return { ok: true, code: 0, error: null, output: lines, root: false, warning: null };
      }
      default:
        throw new RpcError(ErrorCode.NoMethod, `no method "${method}"`);
    }
  }

  // Helpers --------------------------------------------------------------------------

  private find(id: string): Added {
    const machine = this.added.find((m) => m.id === id);
    if (!machine) throw new RpcError(ErrorCode.Failed, `no machine "${id}"; see machines_list`);
    return machine;
  }

  /** The fake computer at `host`, or the error ssh would give. */
  private reach(host: string): Host {
    const known = this.hosts.get(host.replace(/^.*@/, ""));
    if (!known)
      throw new RpcError(
        ErrorCode.Failed,
        `Couldn't reach ${host}: no such host. Check the name, or that ssh ${host} works in a terminal.`,
      );
    return known;
  }

  private status(host: Host) {
    if (!host.installed)
      return { status: "not_installed", version: null, info: null, compat: null };
    if (!host.running) return { status: "not_running", version: null, info: null, compat: null };
    const engine = this.engineFor(host);
    return {
      status: "ready",
      version: engine.version,
      info: { name: host.hostname, os: "linux", arch: "aarch64" },
      compat: "ok",
    };
  }

  private engineFor(host: Host): FakeEngine {
    host.engine ??= new FakeEngine({
      speed: this.speed,
      seed: host.seed,
      hostname: host.hostname,
      version: this.local.version,
    });
    return host.engine;
  }

  private engineOf(machine: string): FakeEngine | null {
    const added = this.added.find((m) => m.id === machine);
    const host = added && this.hosts.get(added.ssh.host.replace(/^.*@/, ""));
    return host?.installed && host.running ? this.engineFor(host) : null;
  }

  /** The machine's engine, or the error its connection is in. */
  private usable(machine: string): FakeEngine {
    if (this.offline.has(machine))
      throw new RpcError(ErrorCode.Failed, `Can't reach ${machine} right now; reconnecting.`);
    const added = this.added.find((m) => m.id === machine);
    if (!added) throw new RpcError(ErrorCode.Failed, `no machine "${machine}"`);
    const host = this.reach(added.ssh.host);
    if (!host.installed) throw new RpcError(ErrorCode.Failed, "Raptr isn't installed there yet.");
    if (!host.running) throw new RpcError(ErrorCode.Failed, "Raptr isn't running there.");
    return this.engineFor(host);
  }

  /** Connects to the machine: connecting, then its state a moment later. */
  private connect(machine: string): void {
    this.states.set(machine, { state: "connecting" });
    setTimeout(() => {
      if (this.offline.has(machine)) return;
      const added = this.added.find((m) => m.id === machine);
      const host = added && this.hosts.get(added.ssh.host.replace(/^.*@/, ""));
      if (!added) return;
      if (!host)
        this.states.set(machine, { state: "offline", reason: `Couldn't reach ${added.ssh.host}.` });
      else if (!host.installed) this.states.set(machine, { state: "not_installed" });
      else if (!host.running) this.states.set(machine, { state: "not_running" });
      else this.states.set(machine, { state: "connected" });
    }, 300 * this.speed);
  }

  private changed(): void {
    this.local.emitEvent({ type: "machines_changed" });
  }

  private wait(ms: number): Promise<void> {
    return new Promise((resolve) => setTimeout(resolve, ms * this.speed));
  }
}

function sshOf(params: Record<string, unknown>): Ssh {
  const raw = String(params.host ?? "").trim();
  if (!raw) throw new RpcError(ErrorCode.InvalidParams, "Give the machine's SSH host.");
  const [user, host] = raw.includes("@") ? raw.split("@", 2) : [null, raw];
  return {
    host: host ?? raw,
    ...(params.user || user ? { user: String(params.user ?? user) } : {}),
    ...(typeof params.port === "number" ? { port: params.port } : {}),
    ...(params.identity ? { identity: String(params.identity) } : {}),
  };
}

function slug(name: string): string {
  return (
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "")
      .slice(0, 32) || "machine"
  );
}
