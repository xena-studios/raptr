// What the file manager knows about paths and file kinds, and how it refreshes.
import type { ListFilesResult } from "@raptr/protocol";
import type { Machine } from "@/lib/machine";

export type FileEntry = ListFilesResult[number];

/** The folder a path is in ("" for the server's folder). */
export const parentOf = (path: string) => path.split("/").slice(0, -1).join("/");
export const nameOf = (path: string) => path.split("/").at(-1) ?? path;
export const join = (dir: string, name: string) => (dir ? `${dir}/${name}` : name);
/** Every folder on the way to a path, outermost first. */
export const ancestors = (path: string) =>
  path
    .split("/")
    .filter(Boolean)
    .map((_, i, parts) => parts.slice(0, i + 1).join("/"));

/** What the engine opens as text, and as an image preview (crates: storage/files). */
export const MAX_TEXT_BYTES = 4 * 1024 * 1024;
export const MAX_IMAGE_BYTES = 8 * 1024 * 1024;

export const isArchive = (name: string) => /\.(zip|tar|tar\.gz|tgz)$/i.test(name);
export const isImage = (name: string) => /\.(png|jpe?g|gif|webp|bmp|ico|svg)$/i.test(name);
/** Logs are shown read-only: the server writes them. */
export const isLog = (name: string) => /\.log(\.\d+)?$|\.log\.gz$/i.test(name);
/** Folders first, then names as people read them (2 before 10, any case). */
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
export const sortEntries = (list: FileEntry[]) =>
  [...list].sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || collator.compare(a.name, b.name));

/** After a change: every listing of the server, and its trash. */
/** Does `work` to each item, all of them even when some fail; then throws, saying how
 *  many failed and why the first did, if any did. */
export async function eachOf<T>(items: T[], work: (item: T) => Promise<unknown>): Promise<void> {
  const results = await Promise.allSettled(items.map(work));
  const failed = results.filter((r): r is PromiseRejectedResult => r.status === "rejected");
  if (failed.length === 0) return;
  const first = failed[0]?.reason;
  const why = first instanceof Error ? first.message : String(first);
  if (items.length === 1 || failed.length === items.length) throw first;
  throw new Error(`${failed.length} of ${items.length} weren't done: ${why}`);
}

export function refreshFiles(machine: Machine, id: string) {
  void machine.queryClient.invalidateQueries({ queryKey: ["files", id] });
  void machine.queryClient.invalidateQueries({ queryKey: ["trash", id] });
}
