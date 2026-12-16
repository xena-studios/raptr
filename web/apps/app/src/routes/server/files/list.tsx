// The folder's contents: name, size and date, with selection (click the box, ⌘-click,
// ⇧-click, ⌘A), the keyboard (arrows, ↵ open, space select, ⌫ trash, F2 rename),
// right-click menus that leave the selection alone, and dragging onto a folder to move.
import { MoreHorizontal } from "lucide-react";
import { type DragEvent, type KeyboardEvent, type MouseEvent, memo, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu";
import { cn } from "@/lib/cn";
import { bytes } from "@/lib/format";
import type { useFileActions } from "./actions";
import { FileIcon } from "./icons";
import { EntryMenu, FolderMenu, SelectionMenu } from "./menus";
import type { FileEntry } from "./model";

type Actions = ReturnType<typeof useFileActions>["actions"];

const when = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

export function FileList({
  id,
  dir,
  entries,
  selected,
  setSelected,
  open,
  actions,
  singleClick,
  refresh,
  dropInto,
  empty,
}: {
  id: string;
  dir: string;
  entries: FileEntry[];
  selected: Set<string>;
  setSelected: (s: Set<string>) => void;
  open: (f: FileEntry) => void;
  actions: Actions;
  singleClick: boolean;
  refresh: () => void;
  dropInto: (e: DragEvent, dir: string) => void;
  empty: React.ReactNode;
}) {
  const [cursor, setCursor] = useState(0);
  const [menuFor, setMenuFor] = useState<string | null>(null);
  const [showAll, setShowAll] = useState(false);
  const anchor = useRef<string | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const chosen = entries.filter((f) => selected.has(f.path));

  // A new folder starts at the top.
  const [shown, setShown] = useState(dir);
  if (shown !== dir) {
    setShown(dir);
    setCursor(0);
    setShowAll(false);
    anchor.current = null;
  }

  function click(e: MouseEvent, f: FileEntry, i: number) {
    setCursor(i);
    if (e.shiftKey && anchor.current) {
      const a = entries.findIndex((x) => x.path === anchor.current);
      const [from, to] = a < i ? [a, i] : [i, a];
      setSelected(new Set(entries.slice(from, to + 1).map((x) => x.path)));
      return;
    }
    if (e.metaKey || e.ctrlKey) {
      toggle(f);
      return;
    }
    if (singleClick || e.detail >= 2) open(f);
    else {
      anchor.current = f.path;
      setSelected(new Set([f.path]));
    }
  }

  function toggle(f: FileEntry) {
    const next = new Set(selected);
    if (next.has(f.path)) next.delete(f.path);
    else next.add(f.path);
    anchor.current = f.path;
    setSelected(next);
  }

  function key(e: KeyboardEvent) {
    const f = entries[cursor];
    const mod = e.metaKey || e.ctrlKey;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = Math.max(
        0,
        Math.min(entries.length - 1, cursor + (e.key === "ArrowDown" ? 1 : -1)),
      );
      setCursor(next);
      body.current?.querySelector(`[data-row="${next}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && f) {
      e.preventDefault();
      open(f);
    } else if (e.key === " " && f) {
      e.preventDefault();
      toggle(f);
    } else if ((e.key === "Delete" || (e.key === "Backspace" && mod)) && (chosen.length || f)) {
      e.preventDefault();
      void actions
        .remove(chosen.length ? chosen : f ? [f] : [])
        .then((done) => done && setSelected(new Set()));
    } else if ((e.key === "ContextMenu" || (e.key === "F10" && e.shiftKey)) && f) {
      e.preventDefault();
      const row = body.current?.querySelector(`[data-row="${cursor}"]`);
      if (row) menuAt(row);
    } else if (e.key === "F2" && f) {
      e.preventDefault();
      void actions.rename(f);
    } else if (mod && e.key === "a") {
      e.preventDefault();
      setSelected(new Set(entries.map((x) => x.path)));
    } else if (e.key === "Escape" && selected.size) {
      e.preventDefault();
      setSelected(new Set());
    }
  }

  const all = entries.length > 0 && chosen.length === entries.length;
  const visible = showAll ? entries : entries.slice(0, LIMIT);
  const target = menuFor ? entries.find((f) => f.path === menuFor) : undefined;

  // What the rows call, kept current without re-rendering every row.
  const handlers = useRef<RowHandlers>(null as unknown as RowHandlers);
  handlers.current = {
    click,
    toggle,
    dropInto,
    dragPaths: (f) => (selected.has(f.path) ? chosen.map((x) => x.path) : [f.path]),
  };

  return (
    <ContextMenu onOpenChange={(o) => !o && setMenuFor(null)}>
      <ContextMenuTrigger
        render={
          <div
            ref={body}
            // Which row was right-clicked (or its ⋯ pressed) decides the menu.
            onContextMenuCapture={(e) =>
              setMenuFor(
                (e.target as HTMLElement).closest<HTMLElement>("[data-path]")?.dataset.path ?? "",
              )
            }
            className="min-h-0 flex-1 overflow-y-auto"
          />
        }
      >
        <table
          // biome-ignore lint/a11y/noNoninteractiveElementToInteractiveRole: an ARIA grid table; the keyboard moves through its rows.
          role="grid"
          tabIndex={0}
          onKeyDown={key}
          aria-label="Files in this folder"
          aria-multiselectable
          aria-activedescendant={visible[cursor] ? `file-row-${cursor}` : undefined}
          className="w-full table-fixed border-separate border-spacing-0 text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
        >
          <thead className="sticky top-0 z-10 bg-card">
            <tr className="text-left font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
              <th className="w-10 border-b py-2 pl-3 font-normal">
                <Checkbox
                  aria-label="Select everything here"
                  checked={all}
                  indeterminate={chosen.length > 0 && !all}
                  onCheckedChange={(on) =>
                    setSelected(new Set(on ? entries.map((f) => f.path) : []))
                  }
                />
              </th>
              <th className="border-b py-2 font-normal">Name</th>
              <th className="w-24 border-b py-2 pr-4 text-right font-normal">Size</th>
              <th className="hidden w-44 border-b py-2 font-normal lg:table-cell">Modified</th>
              <th className="w-10 border-b" aria-label="Actions" />
            </tr>
          </thead>
          <tbody>
            {visible.map((f, i) => (
              <Row
                key={f.path}
                f={f}
                i={i}
                selected={selected.has(f.path)}
                cursor={i === cursor}
                menu={menuFor === f.path}
                handlers={handlers}
              />
            ))}
          </tbody>
        </table>
        {entries.length > visible.length && (
          <div className="flex items-center justify-center gap-3 p-4 text-sm text-muted-foreground">
            Showing {visible.length} of {entries.length}.
            <Button size="xs" variant="outline" onClick={() => setShowAll(true)}>
              Show all
            </Button>
          </div>
        )}
        {entries.length === 0 && empty}
      </ContextMenuTrigger>
      <ContextMenuContent className="min-w-52">
        {!target ? (
          <FolderMenu id={id} dir={dir} actions={actions} refresh={refresh} />
        ) : selected.has(target.path) && chosen.length > 1 ? (
          <SelectionMenu id={id} dir={dir} items={chosen} actions={actions} />
        ) : (
          <EntryMenu id={id} entry={target} actions={actions} open={open} />
        )}
      </ContextMenuContent>
    </ContextMenu>
  );
}

/** Very big folders (a world's region files) draw this many until asked for all. */
const LIMIT = 1000;

interface RowHandlers {
  click: (e: MouseEvent, f: FileEntry, i: number) => void;
  toggle: (f: FileEntry) => void;
  dropInto: (e: DragEvent, dir: string) => void;
  dragPaths: (f: FileEntry) => string[];
}

/** Opens the list's menu for a row, as a right-click there would (the ⋯ button, the
 *  menu key). */
export function menuAt(el: Element) {
  const r = el.getBoundingClientRect();
  el.dispatchEvent(
    new globalThis.MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: r.left + r.width / 2,
      clientY: r.bottom,
    }),
  );
}

const Row = memo(function Row({
  f,
  i,
  selected,
  cursor,
  menu,
  handlers,
}: {
  f: FileEntry;
  i: number;
  selected: boolean;
  cursor: boolean;
  menu: boolean;
  handlers: { current: RowHandlers };
}) {
  return (
    <tr
      id={`file-row-${i}`}
      data-row={i}
      data-path={f.path}
      data-drop-dir={f.is_dir ? f.path : undefined}
      aria-selected={selected}
      draggable
      onDragStart={(e) => {
        e.dataTransfer.setData(
          "application/x-raptr-paths",
          JSON.stringify(handlers.current.dragPaths(f)),
        );
        e.dataTransfer.effectAllowed = "move";
      }}
      onDragOver={(e) => {
        if (f.is_dir && !selected && e.dataTransfer.types.includes("application/x-raptr-paths")) {
          e.preventDefault();
          e.currentTarget.dataset.over = "";
        }
      }}
      onDragLeave={(e) => delete e.currentTarget.dataset.over}
      onDrop={(e) => {
        delete e.currentTarget.dataset.over;
        if (f.is_dir) handlers.current.dropInto(e, f.path);
      }}
      onClick={(e) => {
        // The box and the ⋯ button do their own thing.
        if ((e.target as HTMLElement).closest("button, [role=checkbox]")) return;
        handlers.current.click(e, f, i);
      }}
      className={cn(
        "group cursor-default transition-colors hover:bg-muted/60 data-over:bg-brand-wash",
        selected && "bg-brand-wash/60 hover:bg-brand-wash",
        menu && "outline-2 -outline-offset-2 outline-brand/60",
        cursor && "in-focus-visible:shadow-[inset_2px_0_0_var(--color-brand)]",
      )}
    >
      <td className="border-b py-1.5 pl-3">
        <Checkbox
          aria-label={`Select ${f.name}`}
          checked={selected}
          onCheckedChange={() => handlers.current.toggle(f)}
        />
      </td>
      <td className="border-b py-1.5">
        <span className="flex min-w-0 items-center gap-2.5">
          <FileIcon name={f.name} dir={f.is_dir} />
          <span className={cn("truncate", f.name.startsWith(".") && "text-muted-foreground")}>
            {f.name}
          </span>
        </span>
      </td>
      <td className="border-b py-1.5 pr-4 text-right font-mono text-xs text-muted-foreground tabular-nums">
        {f.is_dir ? "—" : bytes(f.size)}
      </td>
      <td className="hidden border-b py-1.5 text-xs text-muted-foreground tabular-nums lg:table-cell">
        {f.modified ? when.format(new Date(f.modified)) : ""}
      </td>
      <td className="border-b py-1 pr-2 text-right">
        <button
          type="button"
          aria-label={`More for ${f.name}`}
          aria-haspopup="menu"
          onClick={(e) => menuAt(e.currentTarget)}
          className={cn(
            "grid size-7 place-items-center rounded-md text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100 hover:bg-muted hover:text-foreground focus-visible:opacity-100",
            menu && "opacity-100",
          )}
        >
          <MoreHorizontal className="size-4" />
        </button>
      </td>
    </tr>
  );
});
