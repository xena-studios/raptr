// Opening a server's folder or file with the tools on this computer: the preferred
// editor, a terminal there, or the file manager.
import { useQuery } from "@tanstack/react-query";
import { toast } from "@/components/ui/toast";
import { type Machine, useMachine } from "@/lib/machine";
import { message } from "./errors";

/** This computer's file manager, by name: "Finder", "Explorer", "Files". */
export function useFileManagerName(): string {
  const { q, remote } = useMachine();
  return useQuery({ ...q.tools(), enabled: !remote }).data?.file_manager ?? "Finder";
}

export async function openWith(
  machine: Machine,
  id: string,
  path: string,
  w: "editor" | "terminal" | "reveal",
) {
  try {
    const r = await machine.raptr.call("open_path", { id, path, with: w });
    toast.success(`Opened in ${r.opened}`);
  } catch (e) {
    toast.error("Couldn't open it", message(e));
  }
}
