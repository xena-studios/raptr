// The folder tree on the left: folders load as they open, the way to the current folder
// or file is open, folders take drops (moving files there), and right-click has the
// same menu as the list.
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, Loader2, PanelLeftClose, Trash2 } from "lucide-react";
import { type DragEvent, useState } from "react";
import { Tip } from "@/components/tip";
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { useFileActions } from "./actions";
import { FileIcon } from "./icons";
import { EntryMenu, FolderMenu } from "./menus";
import { type FileEntry, sortEntries } from "./model";

type Actions = ReturnType<typeof useFileActions>["actions"];

export interface TreeProps {
  id: string;
  /** The folder the list shows. */
  dir: string;
  /** The open file, if any. */
  file: string | null;
  expanded: Set<string>;
  toggle: (path: string, open?: boolean) => void;
  open: (f: FileEntry) => void;
  goTo: (dir: string) => void;
  actions: Actions;
  showHidden: boolean;
  trashCount: number;
  trashOpen: boolean;
  showTrash: () => void;
  hide: () => void;
  refresh: () => void;
  /** Drop paths dragged from the list onto a folder. */
  dropInto: (e: DragEvent, dir: string) => void;
}

export function Tree(props: TreeProps) {
  const { id, dir, file, actions, trashCount, trashOpen } = props;
  const [menuFor, setMenuFor] = useState<FileEntry | null>(null);
  return (
    <div className="flex w-60 shrink-0 flex-col border-r bg-sunken/40">
      <div className="flex h-9 items-center justify-between border-b pr-1.5 pl-3">
        <span className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
          Folders
        </span>
        <Tip label="Hide the folders">
          <button
            type="button"
            onClick={props.hide}
            aria-label="Hide the folders"
            className="grid size-6 place-items-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
          >
            <PanelLeftClose className="size-3.5" />
          </button>
        </Tip>
      </div>
      <ContextMenu onOpenChange={(o) => !o && setMenuFor(null)}>
        <ContextMenuTrigger
          className="min-h-0 flex-1 overflow-y-auto py-1"
          render={
            <div
              role="tree"
              aria-label="Folders"
              onKeyDown={(e) => treeKeys(e, props)}
              // The row right-clicked decides the menu (one menu for the whole tree).
              onContextMenuCapture={(e) => {
                const row = (e.target as HTMLElement).closest<HTMLElement>("[data-tree-path]");
                const path = row?.dataset.treePath ?? "";
                setMenuFor(
                  path
                    ? {
                        name: path.split("/").at(-1) ?? path,
                        path,
                        is_dir: row?.dataset.treeDir === "1",
                        size: 0,
                        modified: null,
                      }
                    : null,
                );
              }}
            />
          }
        >
          <Row
            {...props}
            menuFor={menuFor?.path ?? null}
            entry={{ name: "Files", path: "", is_dir: true, size: 0, modified: null }}
            depth={0}
            active={dir === "" && !file && !trashOpen}
          />
        </ContextMenuTrigger>
        <ContextMenuContent className="min-w-52">
          {menuFor ? (
            <EntryMenu id={id} entry={menuFor} actions={actions} open={props.open} />
          ) : (
            <FolderMenu id={id} dir="" actions={actions} refresh={props.refresh} />
          )}
        </ContextMenuContent>
      </ContextMenu>
      <button
        type="button"
        onClick={props.showTrash}
        className={cn(
          "flex h-9 items-center gap-2 border-t px-3 text-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground",
          trashOpen && "bg-muted text-foreground",
        )}
      >
        <Trash2 className="size-4" /> Trash
        {trashCount > 0 && (
          <span className="ml-auto font-mono text-xs tabular-nums">{trashCount}</span>
        )}
      </button>
    </div>
  );
}

function Row(
  props: TreeProps & { entry: FileEntry; depth: number; active: boolean; menuFor: string | null },
) {
  const { q } = useMachine();
  const { id, entry, depth, expanded, toggle, dir, file, showHidden, trashOpen } = props;
  const root = depth === 0;
  // The server's folder itself is always open.
  const isOpen = entry.is_dir && (root || expanded.has(entry.path));
  const children = useQuery({ ...q.files(id, entry.path), enabled: isOpen });
  const kids = sortEntries(children.data ?? []).filter(
    (f) => showHidden || !f.name.startsWith("."),
  );

  const row = (
    <div
      role="treeitem"
      data-tree-path={root ? undefined : entry.path}
      data-tree-dir={entry.is_dir ? "1" : "0"}
      aria-expanded={entry.is_dir ? isOpen : undefined}
      aria-selected={props.active}
      tabIndex={root ? 0 : -1}
      draggable={!root}
      onDragStart={(e) => {
        e.dataTransfer.setData("application/x-raptr-paths", JSON.stringify([entry.path]));
        e.dataTransfer.effectAllowed = "move";
      }}
      onDragOver={(e) => {
        if (entry.is_dir && e.dataTransfer.types.includes("application/x-raptr-paths")) {
          e.preventDefault();
          e.currentTarget.dataset.over = "";
        }
      }}
      onDragLeave={(e) => delete e.currentTarget.dataset.over}
      onDrop={(e) => {
        delete e.currentTarget.dataset.over;
        if (entry.is_dir) props.dropInto(e, entry.path);
      }}
      onClick={() => {
        if (entry.is_dir) {
          props.goTo(entry.path);
          if (!root) toggle(entry.path, true);
        } else props.open(entry);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.click();
      }}
      style={{ paddingLeft: depth * 12 + 6 }}
      className={cn(
        "group flex h-7 cursor-default items-center gap-1.5 rounded-md pr-2 text-sm transition-colors hover:bg-muted data-over:bg-brand-wash data-over:ring-1 data-over:ring-brand/50",
        props.active && "bg-muted font-medium",
        props.menuFor === entry.path && !root && "ring-1 ring-brand/50",
      )}
    >
      {entry.is_dir && !root ? (
        <button
          type="button"
          tabIndex={root ? 0 : -1}
          aria-label={isOpen ? `Close ${entry.name}` : `Open ${entry.name}`}
          onClick={(e) => {
            e.stopPropagation();
            toggle(entry.path);
          }}
          className="grid size-4 place-items-center rounded text-muted-foreground hover:text-foreground"
        >
          {isOpen && children.isPending ? (
            <Loader2 className="size-3 animate-spin" />
          ) : (
            <ChevronRight className={cn("size-3 transition-transform", isOpen && "rotate-90")} />
          )}
        </button>
      ) : (
        <span className="size-4 shrink-0" />
      )}
      <FileIcon name={entry.name} dir={entry.is_dir} open={isOpen} />
      <span className="truncate">{entry.name}</span>
    </div>
  );

  return (
    <>
      {row}
      {isOpen &&
        kids.map((k) => (
          <Row
            key={k.path}
            {...props}
            entry={k}
            depth={depth + 1}
            active={!trashOpen && (k.is_dir ? dir === k.path && !file : file === k.path)}
          />
        ))}
      {isOpen && children.isError && (
        <p style={{ paddingLeft: (depth + 1) * 12 + 26 }} className="py-1 text-xs text-danger-text">
          Couldn't list this folder
        </p>
      )}
    </>
  );
}

/** The keyboard in the tree: ↑↓ move, → opens a folder (or steps in), ← closes it
 *  (or steps out), ↵ opens what's focused. */
function treeKeys(e: React.KeyboardEvent<HTMLElement>, props: TreeProps) {
  const items = [...e.currentTarget.querySelectorAll<HTMLElement>("[role=treeitem]")];
  const at = items.indexOf(document.activeElement as HTMLElement);
  if (at < 0) return;
  const item = items[at];
  const path = item?.dataset.treePath;
  const isDir = item?.dataset.treeDir === "1";
  const open = item?.getAttribute("aria-expanded") === "true";
  const focus = (i: number) => items[Math.max(0, Math.min(items.length - 1, i))]?.focus();
  if (e.key === "ArrowDown") focus(at + 1);
  else if (e.key === "ArrowUp") focus(at - 1);
  else if (e.key === "ArrowRight" && isDir && path) {
    if (!open) props.toggle(path, true);
    else focus(at + 1);
  } else if (e.key === "ArrowLeft") {
    if (isDir && open && path) props.toggle(path, false);
    else {
      // Out to the folder it's in.
      const parent = path?.split("/").slice(0, -1).join("/");
      const i = parent
        ? items.findIndex((x) => x.dataset.treePath === parent)
        : items.findIndex((x) => x.dataset.treePath === undefined);
      if (i >= 0) focus(i);
    }
  } else return;
  e.preventDefault();
}
