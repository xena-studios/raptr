// The machines added to Raptr, as the sidebar, the New server picker and Settings show
// them: this computer's engine keeps the SSH ones (machines_list), Raptr Cloud the ones
// linked to the account. With none of either, nothing about machines shows anywhere.
import { type CloudMachine, compatible, LOCAL, type MachinesListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useCloudMachines } from "./cloud";
import { machineFor } from "./machine";
import { q, queryClient } from "./queries";

export type MachineView = MachinesListResult[number] & {
  /** How it's reached: this computer, over SSH, or through Raptr Cloud. */
  kind: "local" | "ssh" | "cloud";
  /** What Raptr Cloud knows about it (Cloud machines only). */
  cloud: CloudMachine | null;
};

/** This computer and the machines added to it, over SSH and through Raptr Cloud. */
export function useMachineList(): MachineView[] {
  // This computer's cache, even inside another machine's screens.
  const engine = useQuery(q.machines(), queryClient).data;
  const { list: cloud } = useCloudMachines();
  return useMemo(
    () => [
      ...(engine ?? []).map(
        (m): MachineView => ({ ...m, kind: m.local ? "local" : "ssh", cloud: null }),
      ),
      ...cloud.map(
        (c): MachineView => ({
          id: c.id,
          name: c.name,
          local: false,
          ssh: null,
          kind: "cloud",
          cloud: c,
        }),
      ),
    ],
    [engine, cloud],
  );
}

/** The machines added (not this computer). */
export function useRemoteMachines(): MachineView[] {
  return useMachineList().filter((m) => !m.local);
}

/** A machine's name: "This Mac" for this computer unless told otherwise. */
export function useMachineName(id: string): string {
  const list = useMachineList();
  return list.find((m) => m.id === id)?.name ?? (id === LOCAL ? thisComputer() : id);
}

/** What this computer is called. */
export function thisComputer(): string {
  const platform =
    typeof navigator === "undefined"
      ? ""
      : ((navigator as { userAgentData?: { platform?: string } }).userAgentData?.platform ??
        navigator.platform ??
        "");
  return /mac/i.test(platform) ? "This Mac" : "This PC";
}

/** How a machine's Raptr and this app's go together: `ok`, or which needs updating. */
export function useCompat(id: string) {
  const app = useQuery(q.hello(), queryClient).data?.version;
  const engine = useQuery(
    { ...machineFor(id).q.hello(), enabled: id !== LOCAL },
    machineFor(id).queryClient,
  ).data?.version;
  if (id === LOCAL || !app || !engine) return { compat: "ok" as const, version: engine ?? null };
  return { compat: compatible(app, engine), version: engine };
}
