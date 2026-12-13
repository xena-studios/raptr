// Reading and saving a server's config files from its pages: server.properties as keys
// and values, and the YAML files presets change. A save only lands if the file hasn't
// changed since it was read; changes made while the server runs wait for a restart,
// which the server's header offers (lib/restart-note.ts).
import { RpcError } from "@raptr/protocol";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { type Machine, useMachine } from "@/lib/machine";
import { parseProperties, setProperties } from "@/lib/properties";
import { noteRestart } from "@/lib/restart-note";
import type { ServerDetails } from "@/lib/types";

export const PROPERTIES = "server.properties";

export interface ConfigText {
  /** Null when the server hasn't made the file yet. */
  text: string | null;
  modified: string | null;
}

/** A config file's text, or null text when it isn't there. */
export const configFile = (machine: Machine, id: string, path: string) =>
  queryOptions({
    queryKey: ["config", id, path],
    queryFn: async (): Promise<ConfigText> => {
      const dir = path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : "";
      const listing = await machine.raptr.call("list_files", { id, path: dir }).catch(() => []);
      if (!listing.some((f) => f.path === path && !f.is_dir)) return { text: null, modified: null };
      const r = await machine.raptr.call("read_file", { id, path });
      return { text: r.content, modified: r.modified };
    },
  });

/** Writes a config file, only if it's still as it was read. */
export async function saveConfig(
  machine: Machine,
  server: ServerDetails,
  path: string,
  before: ConfigText,
  text: string,
): Promise<void> {
  await machine.raptr.call("write_file", {
    id: server.id,
    path,
    content: text,
    expected_modified: before.modified,
  });
  await machine.queryClient.invalidateQueries({ queryKey: ["config", server.id, path] });
  void machine.queryClient.invalidateQueries({ queryKey: ["files", server.id] });
  if (server.state === "running" || server.state === "starting") noteRestart(server.id);
}

/** Saving failed: say why, and reload the file if it changed underneath. */
export function saveFailed(machine: Machine, server: ServerDetails, path: string, e: unknown) {
  if (e instanceof RpcError && e.isConflict) {
    toast.error(
      `${path} changed`,
      "It was changed somewhere else; the newest is shown now. Make your change again.",
    );
    void machine.queryClient.invalidateQueries({ queryKey: ["config", server.id, path] });
  } else toast.error("Couldn't save it", message(e));
}

/** server.properties: its values, and a save for some of them. */
export function useServerProperties(server: ServerDetails) {
  const machine = useMachine();
  const { queryClient } = machine;
  const file = useQuery(configFile(machine, server.id, PROPERTIES));
  const [saving, setSaving] = useState(false);
  const values = file.data?.text != null ? parseProperties(file.data.text) : null;

  async function save(changes: Record<string, string>, done?: string): Promise<boolean> {
    const before = file.data;
    if (!before || !Object.keys(changes).length) return false;
    setSaving(true);
    try {
      await saveConfig(
        machine,
        server,
        PROPERTIES,
        before,
        setProperties(before.text ?? "", changes),
      );
      for (const key of [
        ["players", server.id],
        ["worlds", server.id],
        ["server-settings", server.id],
      ])
        void queryClient.invalidateQueries({ queryKey: key });
      const running = server.state === "running" || server.state === "starting";
      if (done)
        toast.success(done, running ? "It takes effect when the server restarts." : undefined);
      return true;
    } catch (e) {
      saveFailed(machine, server, PROPERTIES, e);
      return false;
    } finally {
      setSaving(false);
    }
  }

  return { file, values, save, saving };
}
