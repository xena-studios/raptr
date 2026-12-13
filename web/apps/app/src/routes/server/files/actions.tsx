// What can be done to files, in one place: the right-click menus, the ⋯ menus, the
// selection bar and the keyboard all call these. Compress and Move to have dialogs of
// their own (rendered by `dialogs`).
import { useQuery } from "@tanstack/react-query";
import { ChevronRight, Folder } from "lucide-react";
import { useEffect, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { useMachine } from "@/lib/machine";
import { pickPath } from "@/lib/pick";
import { eachOf, type FileEntry, nameOf, parentOf, refreshFiles, sortEntries } from "./model";
import { setFileSettings, useFileSettings } from "./settings";
import { useUploadPicker } from "./uploads";

type Dialogs =
  | { kind: "compress"; dir: string; items: FileEntry[] }
  | { kind: "move"; items: FileEntry[] }
  | null;

export function useFileActions(id: string, onOpened?: (path: string) => void) {
  const machine = useMachine();
  const { raptr } = machine;
  const { confirm, prompt } = useConfirm();
  const [dialog, setDialog] = useState<Dialogs>(null);
  // Another machine can't read a path here: its files are uploaded instead.
  const picker = useUploadPicker(machine, id);

  async function run<T>(work: () => Promise<T>, done?: string | ((r: T) => string)) {
    try {
      const r = await work();
      if (done) toast.success(typeof done === "string" ? done : done(r));
      return r;
    } catch (e) {
      toast.error("That didn't work", message(e));
      return undefined;
    } finally {
      // Even after a failure: a move or delete may have done part of it.
      refreshFiles(machine, id);
    }
  }

  const actions = {
    async create(dir: string, folder: boolean) {
      const name = await prompt({
        title: folder ? "New folder" : "New file",
        description: `In ${dir || "the server's folder"}.`,
        label: "Name",
        confirm: "Make it",
        maxLength: 255,
      });
      if (!name) return;
      const r = await run(() => raptr.call("file_create", { id, dir, name, folder }));
      if (r && !folder) onOpened?.(r.path);
    },
    async rename(f: FileEntry) {
      const name = await prompt({
        title: `Rename ${f.name}`,
        label: "New name",
        initial: f.name,
        selectStem: !f.is_dir,
        confirm: "Rename",
        maxLength: 255,
      });
      if (name && name !== f.name)
        await run(
          () => raptr.call("file_rename", { id, path: f.path, name }),
          `Renamed to ${name}`,
        );
    },
    duplicate: (f: FileEntry) =>
      run(
        () => raptr.call("file_duplicate", { id, path: f.path }),
        (r) => `Made ${nameOf(r.path)}`,
      ),
    extract: (f: FileEntry) =>
      run(
        () => raptr.call("file_extract", { id, path: f.path }),
        (r) => `Unpacked ${r.count} ${r.count === 1 ? "item" : "items"}`,
      ),
    compress: (dir: string, items: FileEntry[]) => setDialog({ kind: "compress", dir, items }),
    moveTo: (items: FileEntry[]) => setDialog({ kind: "move", items }),
    move: (items: FileEntry[], to: string) => {
      // Not where they already are, and a folder never into itself or its own folders.
      const paths = items
        .map((f) => f.path)
        .filter((p) => parentOf(p) !== to && p !== to && !to.startsWith(`${p}/`));
      if (!paths.length) return;
      return run(
        () => raptr.call("files_move", { id, paths, to }),
        `Moved ${paths.length === 1 ? nameOf(paths[0] ?? "") : `${paths.length} items`} to ${to || "the server's folder"}`,
      );
    },
    async remove(items: FileEntry[]) {
      if (!items.length) return false;
      const one = items.length === 1 ? items[0] : undefined;
      const ok = await confirm({
        title: one ? `Delete ${one.name}?` : `Delete ${items.length} items?`,
        description:
          "They go to the server's trash, where you can restore them for 7 days. Until then they still use disk space.",
        confirm: "Move to trash",
        destructive: true,
      });
      if (!ok) return false;
      // Each on its own, so one that fails doesn't stop or hide what the others did.
      const done = await run(
        async () => {
          await eachOf(items, (f) =>
            raptr.call("delete_file", { id, path: f.path, confirm: true }),
          );
          return true;
        },
        one ? `${one.name} is in the trash` : `${items.length} items are in the trash`,
      );
      return done !== undefined;
    },
    copyPath: (path: string) =>
      void copyText(path || ".", "Path copied", path || "the server's folder"),
    async addFiles(dir: string) {
      if (machine.remote) return picker.pick(dir);
      const sources = await pickPath({ multiple: true, title: "Pick files to copy in" });
      if (sources.length) await actions.importPaths(dir, sources);
    },
    importPaths: (dir: string, sources: string[]) =>
      run(
        () => raptr.call("files_import", { id, dir, sources }),
        (r) =>
          r.paths.length === 1
            ? `Copied in ${nameOf(r.paths[0] ?? "")}`
            : `Copied in ${r.paths.length} items`,
      ),
  };

  const dialogs = (
    <>
      {picker.element}
      <CompressDialog
        state={dialog?.kind === "compress" ? dialog : null}
        onClose={() => setDialog(null)}
        onDone={(dir, names, name, format) =>
          run(
            () => raptr.call("files_compress", { id, dir, names, name, format }),
            (r) => `Made ${nameOf(r.path)}`,
          )
        }
      />
      <MoveDialog
        id={id}
        state={dialog?.kind === "move" ? dialog : null}
        onClose={() => setDialog(null)}
        onMove={(items, to) => actions.move(items, to)}
      />
    </>
  );

  return { actions, dialogs };
}

function stamp() {
  const d = new Date();
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}_${p(d.getHours())}-${p(d.getMinutes())}`;
}

const FORMATS = [
  { id: "zip", label: ".zip", hint: "Opens anywhere, on any computer." },
  { id: "tar_gz", label: ".tar.gz", hint: "Smaller for many small files; usual on Linux." },
] as const;

function CompressDialog({
  state,
  onClose,
  onDone,
}: {
  state: { dir: string; items: FileEntry[] } | null;
  onClose: () => void;
  onDone: (dir: string, names: string[], name: string, format: "zip" | "tar_gz") => unknown;
}) {
  const settings = useFileSettings();
  const [name, setName] = useState("");
  const [format, setFormat] = useState(settings.archive);
  // Each time it opens: no name typed yet, the last format used.
  useEffect(() => {
    if (!state) return;
    setName("");
    setFormat(settings.archive);
  }, [state, settings.archive]);
  const suggested =
    state?.items.length === 1
      ? (state.items[0]?.name.replace(/\.[^.]+$/, "") ?? "")
      : `archive-${stamp()}`;
  return (
    <Dialog open={state !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (!state) return;
            setFileSettings({ archive: format });
            void onDone(
              state.dir,
              state.items.map((f) => f.name),
              name.trim() || suggested,
              format,
            );
            onClose();
          }}
        >
          <DialogHeader>
            <DialogTitle>
              Compress{" "}
              {state?.items.length === 1 ? state.items[0]?.name : `${state?.items.length} items`}
            </DialogTitle>
            <DialogDescription>
              The archive is made beside them; they stay as they are.
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="archive-name">Name</Label>
            <Input
              id="archive-name"
              autoFocus
              placeholder={suggested}
              value={name}
              onChange={(e) => setName(e.target.value)}
            />
          </div>
          <fieldset className="grid grid-cols-2 gap-2">
            <legend className="sr-only">Format</legend>
            {FORMATS.map((f) => (
              <label
                key={f.id}
                className={cn(
                  "cursor-pointer rounded-lg border p-3 transition-colors hover:border-brand/50 has-focus-visible:ring-2 has-focus-visible:ring-ring",
                  format === f.id && "border-brand bg-brand-wash",
                )}
              >
                <input
                  type="radio"
                  name="archive-format"
                  value={f.id}
                  checked={format === f.id}
                  onChange={() => setFormat(f.id)}
                  className="sr-only"
                />
                <span className="block font-mono text-sm font-medium">{f.label}</span>
                <span className="mt-0.5 block text-xs text-muted-foreground">{f.hint}</span>
              </label>
            ))}
          </fieldset>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit">Compress</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

/** Pick a folder of the server to move things into. */
function MoveDialog({
  id,
  state,
  onClose,
  onMove,
}: {
  id: string;
  state: { items: FileEntry[] } | null;
  onClose: () => void;
  onMove: (items: FileEntry[], to: string) => unknown;
}) {
  const { q } = useMachine();
  const [at, setAt] = useState("");
  // Each time it opens: in the folder the items are in.
  useEffect(() => {
    if (state) setAt(parentOf(state.items[0]?.path ?? ""));
  }, [state]);
  const list = useQuery({ ...q.files(id, at), enabled: state !== null });
  const moving = new Set(state?.items.map((f) => f.path));
  const folders = sortEntries(list.data ?? []).filter((f) => f.is_dir && !moving.has(f.path));
  const parts = at ? at.split("/") : [];
  return (
    <Dialog open={state !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>
            Move {state?.items.length === 1 ? state.items[0]?.name : `${state?.items.length} items`}
          </DialogTitle>
          <DialogDescription>Pick the folder to move into.</DialogDescription>
        </DialogHeader>
        <nav aria-label="Folder" className="flex flex-wrap items-center gap-0.5 font-mono text-xs">
          <button
            type="button"
            className="rounded px-1.5 py-1 hover:bg-muted"
            onClick={() => setAt("")}
          >
            Files
          </button>
          {parts.map((part, i) => {
            const to = parts.slice(0, i + 1).join("/");
            return (
              <span key={to} className="flex items-center gap-0.5">
                <ChevronRight className="size-3 text-muted-foreground" />
                <button
                  type="button"
                  className="rounded px-1.5 py-1 hover:bg-muted"
                  onClick={() => setAt(to)}
                >
                  {part}
                </button>
              </span>
            );
          })}
        </nav>
        <ul className="h-56 overflow-y-auto rounded-lg border p-1">
          {folders.map((f) => (
            <li key={f.path}>
              <button
                type="button"
                onClick={() => setAt(f.path)}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-muted"
              >
                <Folder className="size-4 text-brand" /> <span className="truncate">{f.name}</span>
              </button>
            </li>
          ))}
          {list.isSuccess && folders.length === 0 && (
            <li className="px-2 py-6 text-center text-xs text-muted-foreground">
              No folders in here.
            </li>
          )}
        </ul>
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            onClick={() => {
              if (state) void onMove(state.items, at);
              onClose();
            }}
          >
            Move to {at ? nameOf(at) : "Files"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
