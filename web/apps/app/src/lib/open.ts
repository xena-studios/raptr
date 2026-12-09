// Opening a server's folder or file with the tools on this computer: the preferred
// editor, a terminal there, or the file manager.
import { toast } from "@/components/ui/toast";
import { message } from "./errors";
import { raptr } from "./raptr";

export async function openWith(id: string, path: string, w: "editor" | "terminal" | "reveal") {
  try {
    const r = await raptr.call("open_path", { id, path, with: w });
    toast.success(`Opened in ${r.opened}`);
  } catch (e) {
    toast.error("Couldn't open it", message(e));
  }
}
