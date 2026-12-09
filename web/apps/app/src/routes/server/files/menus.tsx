// The file manager's menus, shared by the tree, the list's right-click and each row's
// ⋯ button: one for a file or folder, one for several, one for empty space.
import {
  Archive,
  ClipboardCopy,
  Copy,
  Download,
  ExternalLink,
  FilePlus,
  Folder,
  FolderInput,
  FolderPlus,
  PackageOpen,
  Pencil,
  RefreshCw,
  SquareTerminal,
  Trash2,
  Upload,
} from "lucide-react";
import {
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
} from "@/components/ui/dropdown-menu";
import { openWith, useFileManagerName } from "@/lib/open";
import { canPick } from "@/lib/pick";
import type { useFileActions } from "./actions";
import { exportFiles } from "./export";
import { type FileEntry, isArchive, parentOf } from "./model";

type Actions = ReturnType<typeof useFileActions>["actions"];

export function EntryMenu({
  id,
  entry,
  actions,
  open,
}: {
  id: string;
  entry: FileEntry;
  actions: Actions;
  open: (f: FileEntry) => void;
}) {
  const fileManager = useFileManagerName();
  return (
    <>
      <DropdownMenuItem onClick={() => open(entry)}>
        {entry.is_dir ? <Folder /> : <Pencil />} Open
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => void openWith(id, entry.path, "editor")}>
        <ExternalLink /> Open in your editor
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => void openWith(id, entry.path, "reveal")}>
        <Folder /> Show in {fileManager}
      </DropdownMenuItem>
      {entry.is_dir && (
        <>
          <DropdownMenuItem onClick={() => void openWith(id, entry.path, "terminal")}>
            <SquareTerminal /> Open a terminal here
          </DropdownMenuItem>
          <DropdownMenuSeparator />
          <DropdownMenuItem onClick={() => void actions.create(entry.path, false)}>
            <FilePlus /> New file inside
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void actions.create(entry.path, true)}>
            <FolderPlus /> New folder inside
          </DropdownMenuItem>
        </>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={() => void actions.rename(entry)}>
        <Pencil /> Rename…
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => void actions.duplicate(entry)}>
        <Copy /> Make a copy
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => actions.moveTo([entry])}>
        <FolderInput /> Move to…
      </DropdownMenuItem>
      {isArchive(entry.name) ? (
        <DropdownMenuItem onClick={() => void actions.extract(entry)}>
          <PackageOpen /> Extract here
        </DropdownMenuItem>
      ) : (
        <DropdownMenuItem onClick={() => actions.compress(parentOf(entry.path), [entry])}>
          <Archive /> Compress…
        </DropdownMenuItem>
      )}
      {canPick && (
        <DropdownMenuItem onClick={() => void exportFiles(id, [entry.path])}>
          <Download /> Save a copy…
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={() => actions.copyPath(entry.path)}>
        <ClipboardCopy /> Copy path
      </DropdownMenuItem>
      <DropdownMenuSeparator />
      <DropdownMenuItem variant="destructive" onClick={() => void actions.remove([entry])}>
        <Trash2 /> Move to trash
      </DropdownMenuItem>
    </>
  );
}

export function SelectionMenu({
  id,
  dir,
  items,
  actions,
}: {
  id: string;
  dir: string;
  items: FileEntry[];
  actions: Actions;
}) {
  return (
    <>
      <DropdownMenuLabel>{items.length} items</DropdownMenuLabel>
      <DropdownMenuItem onClick={() => actions.moveTo(items)}>
        <FolderInput /> Move to…
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => actions.compress(dir, items)}>
        <Archive /> Compress…
      </DropdownMenuItem>
      {canPick && (
        <DropdownMenuItem
          onClick={() =>
            void exportFiles(
              id,
              items.map((f) => f.path),
            )
          }
        >
          <Download /> Save copies…
        </DropdownMenuItem>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem variant="destructive" onClick={() => void actions.remove(items)}>
        <Trash2 /> Move to trash
      </DropdownMenuItem>
    </>
  );
}

export function FolderMenu({
  id,
  dir,
  actions,
  refresh,
}: {
  id: string;
  dir: string;
  actions: Actions;
  refresh: () => void;
}) {
  const fileManager = useFileManagerName();
  return (
    <>
      <DropdownMenuItem onClick={() => void actions.create(dir, false)}>
        <FilePlus /> New file
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => void actions.create(dir, true)}>
        <FolderPlus /> New folder
      </DropdownMenuItem>
      {canPick && (
        <DropdownMenuItem onClick={() => void actions.addFiles(dir)}>
          <Upload /> Add files from this computer…
        </DropdownMenuItem>
      )}
      <DropdownMenuSeparator />
      <DropdownMenuItem onClick={() => void openWith(id, dir, "reveal")}>
        <Folder /> Show in {fileManager}
      </DropdownMenuItem>
      <DropdownMenuItem onClick={() => actions.copyPath(dir)}>
        <ClipboardCopy /> Copy folder path
      </DropdownMenuItem>
      <DropdownMenuItem onClick={refresh}>
        <RefreshCw /> Refresh
      </DropdownMenuItem>
    </>
  );
}
