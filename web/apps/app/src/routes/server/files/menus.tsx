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
import { usePerm } from "@/lib/caller";
import { useCan, useMachine } from "@/lib/machine";
import { openWith, useFileManagerName } from "@/lib/open";
import { canPick } from "@/lib/pick";
import type { useFileActions } from "./actions";
import { exportFiles } from "./export";
import { type FileEntry, isArchive, parentOf } from "./model";
import { downloadFile } from "./uploads";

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
  const machine = useMachine();
  const local = useCan()("open_path");
  const write = usePerm()("files.write", id);
  const fileManager = useFileManagerName();
  return (
    <>
      <DropdownMenuItem onClick={() => open(entry)}>
        {entry.is_dir ? <Folder /> : <Pencil />} Open
      </DropdownMenuItem>
      {local && (
        <>
          <DropdownMenuItem onClick={() => void openWith(machine, id, entry.path, "editor")}>
            <ExternalLink /> Open in your editor
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void openWith(machine, id, entry.path, "reveal")}>
            <Folder /> Show in {fileManager}
          </DropdownMenuItem>
        </>
      )}
      {entry.is_dir && (
        <>
          {local && (
            <DropdownMenuItem onClick={() => void openWith(machine, id, entry.path, "terminal")}>
              <SquareTerminal /> Open a terminal here
            </DropdownMenuItem>
          )}
          {write && (
            <>
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={() => void actions.create(entry.path, false)}>
                <FilePlus /> New file inside
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => void actions.create(entry.path, true)}>
                <FolderPlus /> New folder inside
              </DropdownMenuItem>
            </>
          )}
        </>
      )}
      {write && (
        <>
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
        </>
      )}
      {machine.remote
        ? !entry.is_dir && (
            <DropdownMenuItem onClick={() => void downloadFile(machine, id, entry.path)}>
              <Download /> Download
            </DropdownMenuItem>
          )
        : canPick && (
            <DropdownMenuItem onClick={() => void exportFiles(machine, id, [entry.path])}>
              <Download /> Save a copy…
            </DropdownMenuItem>
          )}
      <DropdownMenuItem onClick={() => actions.copyPath(entry.path)}>
        <ClipboardCopy /> Copy path
      </DropdownMenuItem>
      {write && (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem variant="destructive" onClick={() => void actions.remove([entry])}>
            <Trash2 /> Move to trash
          </DropdownMenuItem>
        </>
      )}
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
  const machine = useMachine();
  const write = usePerm()("files.write", id);
  return (
    <>
      <DropdownMenuLabel>{items.length} items</DropdownMenuLabel>
      {write && (
        <>
          <DropdownMenuItem onClick={() => actions.moveTo(items)}>
            <FolderInput /> Move to…
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => actions.compress(dir, items)}>
            <Archive /> Compress…
          </DropdownMenuItem>
        </>
      )}
      {canPick && !machine.remote && (
        <DropdownMenuItem
          onClick={() =>
            void exportFiles(
              machine,
              id,
              items.map((f) => f.path),
            )
          }
        >
          <Download /> Save copies…
        </DropdownMenuItem>
      )}
      {write && (
        <>
          <DropdownMenuSeparator />
          <DropdownMenuItem variant="destructive" onClick={() => void actions.remove(items)}>
            <Trash2 /> Move to trash
          </DropdownMenuItem>
        </>
      )}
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
  const machine = useMachine();
  const can = useCan();
  const write = usePerm()("files.write", id);
  const fileManager = useFileManagerName();
  return (
    <>
      {write && (
        <>
          <DropdownMenuItem onClick={() => void actions.create(dir, false)}>
            <FilePlus /> New file
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => void actions.create(dir, true)}>
            <FolderPlus /> New folder
          </DropdownMenuItem>
          {(canPick || machine.remote) && (
            <DropdownMenuItem onClick={() => void actions.addFiles(dir)}>
              <Upload /> {machine.remote ? "Upload files…" : "Add files from this computer…"}
            </DropdownMenuItem>
          )}
          <DropdownMenuSeparator />
        </>
      )}
      {can("open_path") && (
        <DropdownMenuItem onClick={() => void openWith(machine, id, dir, "reveal")}>
          <Folder /> Show in {fileManager}
        </DropdownMenuItem>
      )}
      <DropdownMenuItem onClick={() => actions.copyPath(dir)}>
        <ClipboardCopy /> Copy folder path
      </DropdownMenuItem>
      <DropdownMenuItem onClick={refresh}>
        <RefreshCw /> Refresh
      </DropdownMenuItem>
    </>
  );
}
