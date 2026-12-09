// "Save a copy…": copies files or folders out of a server's folder to one picked on
// this computer (never replacing what's there).
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { pickPath } from "@/lib/pick";
import { raptr } from "@/lib/raptr";

export async function exportFiles(id: string, paths: string[]) {
  const [to] = await pickPath({ folder: true, title: "Save a copy where?" });
  if (!to) return;
  try {
    const r = await raptr.call("files_export", { id, paths, to });
    toast.success(
      r.paths.length === 1 ? "Saved a copy" : `Saved ${r.paths.length} copies`,
      r.paths.length === 1 ? r.paths[0] : to,
    );
  } catch (e) {
    toast.error("Couldn't save a copy", message(e));
  }
}
