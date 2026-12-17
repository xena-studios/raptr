// Who may do what on a machine (decision 0005, docs/link-protocol.md "Link tokens"): the
// caller `hello` names, and the one rule both the engine and the app use to read it. A
// method needing permission P on server S passes when P is machine-wide, or granted on S,
// or on S's sidebar group; `admin` (the app-level things) only machine-wide. The engine is
// the authority; the app uses the same rule to leave out what would fail.
import { type HelloResult, type MethodName, PERMISSIONS, type Permission } from "./gen/protocol";

/** Who's calling (`hello.caller`): the owner, or someone through Raptr Cloud. */
export type Caller = HelloResult["caller"];
export type CallerPerms = Caller["perms"];

/** The fine permissions a grant can give (never `admin`). */
export const FINE_PERMISSIONS = [
  "status",
  "console.read",
  "console.send",
  "power",
  "kill",
  "files.read",
  "files.write",
  "backups",
  "backups.restore",
  "addons",
  "settings",
  "delete",
] as const satisfies readonly Permission[];

export type FinePermission = (typeof FINE_PERMISSIONS)[number];

/** Every permission, `admin` included. */
export const ALL_PERMISSIONS: readonly Permission[] = [...FINE_PERMISSIONS, "admin"];

/** The machine's owner: this computer, or over SSH. */
export const OWNER_CALLER: Caller = {
  kind: "owner",
  perms: { machine: [...ALL_PERMISSIONS], servers: {}, groups: {}, protected: true },
  role: null,
  name: null,
};

/** A server as the rule needs it: its id and sidebar group. */
export interface ServerRef {
  id: string;
  group?: string | null;
}

/**
 * Whether `perms` allow `perm` on `server`; without a server, whether it's held anywhere
 * (machine-wide, or on any server or group), as for methods that name no server.
 */
export function allowed(perms: CallerPerms, perm: Permission, server?: ServerRef | null): boolean {
  if (perms.machine.includes(perm)) return true;
  if (perm === "admin") return false;
  if (!server)
    return (
      Object.values(perms.servers).some((p) => p?.includes(perm)) ||
      Object.values(perms.groups).some((p) => p?.includes(perm))
    );
  if (perms.servers[server.id]?.includes(perm)) return true;
  return Boolean(server.group && perms.groups[server.group]?.includes(perm));
}

const known = new Set<string>(ALL_PERMISSIONS);
const fine = new Set<string>(FINE_PERMISSIONS);

function names(list: unknown, allowAdmin: boolean): Permission[] {
  if (!Array.isArray(list)) return [];
  if (allowAdmin && list.includes("*")) return [...ALL_PERMISSIONS];
  return [
    ...new Set(
      list.filter(
        (p): p is Permission => typeof p === "string" && (allowAdmin ? known : fine).has(p),
      ),
    ),
  ];
}

function scoped(map: unknown): Record<string, Permission[]> {
  const out: Record<string, Permission[]> = {};
  if (!map || typeof map !== "object") return out;
  for (const [key, list] of Object.entries(map)) {
    const perms = names(list, false);
    if (perms.length) out[key] = perms;
  }
  return out;
}

/**
 * A link token's `perms` claim, read as the engine does: `["*"]` is everything and
 * protected; another array is those permissions machine-wide; the object form names them
 * machine-wide, per server and per group. Unknown names are dropped.
 */
export function readPerms(claim: unknown): CallerPerms {
  if (Array.isArray(claim)) {
    const machine = names(claim, true);
    return { machine, servers: {}, groups: {}, protected: claim.includes("*") };
  }
  const c = (claim ?? {}) as Record<string, unknown>;
  return {
    machine: names(c.machine, true),
    servers: scoped(c.servers),
    groups: scoped(c.groups),
    protected: c.protected === true,
  };
}

/** Whether perms give nothing anywhere (such a token is refused). */
export function grantsNothing(perms: CallerPerms): boolean {
  return (
    perms.machine.length === 0 &&
    Object.keys(perms.servers).length === 0 &&
    Object.keys(perms.groups).length === 0
  );
}

// --- Servers that run on the computer itself --------------------------------------------

/** What the engine answers (FORBIDDEN), and the app shows, when someone through Raptr
 *  Cloud without machine-wide `admin` would change what runs on a native server. */
export const NATIVE_REFUSAL =
  "This server runs directly on its owner's computer, so changing its files, add-ons or settings could run programs there. Only the owner or an admin of the whole machine can. Ask them to make the change, or to set the server up again in a container, which teammates can manage safely.";

/** Permissions not held on a native server by Link callers without machine-wide `admin`. */
export const NATIVE_LOCKED: ReadonlySet<Permission> = new Set<Permission>([
  "files.write",
  "addons",
]);

/** `settings` methods that change what runs (refused there the same way; the engine's list,
 *  crates/raptr-core/src/integrations/control/mod.rs). */
const NATIVE_LOCKED_METHODS = new Set<string>([
  "change_version",
  "reinstall",
  "update_server",
  "blueprint_link",
  "blueprint_sync",
  "apply_fix",
]);

/** `server_settings_set` fields that change what runs: the game's values and Java. */
export const NATIVE_LOCKED_SETTINGS = ["values", "java"] as const;

/** Whether this caller is kept from changing what runs on this server: through Raptr
 *  Cloud, without machine-wide `admin`, on a server that runs on the computer itself. */
export function nativeLocked(caller: Caller, server: { native?: boolean } | null | undefined) {
  return (
    caller.kind === "link" && server?.native === true && !caller.perms.machine.includes("admin")
  );
}

/** Whether a call changes what runs on its server (files, add-ons, the settings above). */
export function changesWhatRuns(method: string, params: object): boolean {
  const perm = PERMISSIONS[method as MethodName];
  if (!perm) return false;
  if (NATIVE_LOCKED.has(perm) || NATIVE_LOCKED_METHODS.has(method)) return true;
  if (method !== "server_settings_set") return false;
  const p = params as Record<string, unknown>;
  return NATIVE_LOCKED_SETTINGS.some((k) => p[k] !== undefined && p[k] !== null);
}
