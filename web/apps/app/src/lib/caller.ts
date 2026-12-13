// What the person may do on the screen's machine (decision 0005): this computer and SSH
// machines are theirs (the owner can do everything); through Raptr Cloud, their role and
// grants in the machine's organisation, which the engine reports in `hello.caller`. The
// engine is the authority: this only leaves out what it would refuse.
import {
  allowed,
  type Caller,
  isCloudMachine,
  OWNER_CALLER,
  type Permission,
  readPerms,
} from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useMachine } from "./machine";

/** Until a Cloud machine's hello arrives: only what every member may (status, console). */
const UNKNOWN: Caller = {
  kind: "link",
  perms: readPerms(["status", "console.read"]),
  role: null,
  name: null,
};

/** Who the person is on the screen's machine. */
export function useCaller(): Caller {
  const { id, q, queryClient, remote } = useMachine();
  const hello = useQuery({ ...q.hello(), enabled: remote }, queryClient);
  if (!remote) return OWNER_CALLER;
  // An engine from before teams answers without a caller: it only knows its owner.
  if (hello.data) return hello.data.caller ?? OWNER_CALLER;
  return isCloudMachine(id) ? UNKNOWN : OWNER_CALLER;
}

export type Can = (perm: Permission, server?: string) => boolean;

/** `can(perm, serverId?)`: whether the person may do it here (on that server, or anywhere
 *  on the machine without one). `admin` (app-level things) is machine-wide only. */
export function usePerm(): Can {
  const caller = useCaller();
  const { q, queryClient } = useMachine();
  const scoped = caller.kind === "link";
  const servers = useQuery({ ...q.servers(), enabled: scoped }, queryClient).data;
  return (perm, server) => {
    if (caller.kind === "owner") return true;
    if (!server) return allowed(caller.perms, perm);
    const group = servers?.find((s) => s.id === server)?.group ?? null;
    return allowed(caller.perms, perm, { id: server, group });
  };
}

/** Whether the person may do a protected server's guarded things (force stop, delete,
 *  restore, version changes): owners and admins. */
export function useMayGuarded(): (server: { protected?: boolean }) => boolean {
  const caller = useCaller();
  return (server) => !server.protected || caller.perms.protected;
}

/** Whether a power action on this server needs a reason first (protected, through Cloud). */
export function useNeedsReason(): (server: { protected?: boolean } | undefined) => boolean {
  const caller = useCaller();
  return (server) => Boolean(server?.protected) && caller.kind === "link";
}
