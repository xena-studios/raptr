// Who may do what on a machine (decision 0005, docs/link-protocol.md "Link tokens"): the
// caller `hello` names, and the one rule both the engine and the app use to read it. A
// method needing permission P on server S passes when P is machine-wide, or granted on S,
// or on S's sidebar group; `admin` (the app-level things) only machine-wide. The engine is
// the authority; the app uses the same rule to leave out what would fail.
import type { HelloResult, Permission } from "./gen/protocol";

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
