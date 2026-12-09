// What the file manager knows about paths and file kinds, and how it refreshes.
import type { ListFilesResult } from "@raptr/protocol";
import { queryClient } from "@/lib/queries";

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

export const isArchive = (name: string) => /\.(zip|tar|tar\.gz|tgz)$/i.test(name);
export const isImage = (name: string) => /\.(png|jpe?g|gif|webp|bmp|ico|svg)$/i.test(name);
/** Logs are shown read-only: the server writes them. */
export const isLog = (name: string) => /\.log(\.\d+)?$|\.log\.gz$/i.test(name);
/** Files that are never text, so they don't try to open in the editor. */
export const isBinary = (name: string) =>
  /\.(jar|dat|dat_old|mca|mcr|zip|gz|tgz|tar|db|sqlite|so|dylib|dll|exe|bin|class|nbt|lock|ogg|mp3|wav)$/i.test(
    name,
  );

/** Folders first, then names as people read them (2 before 10, any case). */
const collator = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });
export const sortEntries = (list: FileEntry[]) =>
  [...list].sort((a, b) => Number(b.is_dir) - Number(a.is_dir) || collator.compare(a.name, b.name));

/** After a change: every listing of the server, and its trash. */
export function refreshFiles(id: string) {
  void queryClient.invalidateQueries({ queryKey: ["files", id] });
  void queryClient.invalidateQueries({ queryKey: ["trash", id] });
}
