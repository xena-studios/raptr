// A server's files: browse, edit text files, make, rename, move, pack and unpack, drop
// files in from this computer, and the trash.
import type { ListFilesResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowLeft,
  ChevronRight,
  Copy,
  File,
  FileArchive,
  FilePlus,
  Folder,
  FolderPlus,
  MoreHorizontal,
  PackageOpen,
  Pencil,
  Save,
  SquareTerminal,
  Trash2,
  Upload,
  X,
} from "lucide-react";
import { lazy, Suspense, useEffect, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { ago, bytes } from "@/lib/format";
import { canPick, pickPath } from "@/lib/pick";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { TrashView } from "./trash";

const CodeEditor = lazy(() => import("@/components/code-editor"));

type FileEntry = ListFilesResult[number];

const ARCHIVE = /\.(zip|tar|tar\.gz|tgz)$/i;
const BINARY =
  /\.(jar|dat|dat_old|mca|mcr|png|jpg|jpeg|gif|webp|zip|gz|tgz|tar|db|sqlite|so|dll|exe|bin|class|nbt|lock)$/i;

const parent = (path: string) => path.split("/").slice(0, -1).join("/");

export default function FilesTab({ server }: { server: ServerDetails }) {
  const [dir, setDir] = useState("");
  const [editing, setEditing] = useState<string | null>(null);
  const [trash, setTrash] = useState(false);

  if (trash) return <TrashView id={server.id} onClose={() => setTrash(false)} />;
  if (editing) return <Editor id={server.id} path={editing} onClose={() => setEditing(null)} />;
  return (
    <Browser
      id={server.id}
      dir={dir}
      setDir={setDir}
      open={setEditing}
      showTrash={() => setTrash(true)}
    />
  );
}

function refresh(id: string) {
  void queryClient.invalidateQueries({ queryKey: ["files", id] });
  void queryClient.invalidateQueries({ queryKey: ["trash", id] });
}

function Browser({
  id,
  dir,
  setDir,
  open,
  showTrash,
}: {
  id: string;
  dir: string;
  setDir: (dir: string) => void;
  open: (path: string) => void;
  showTrash: () => void;
}) {
  const files = useQuery(q.files(id, dir));
  const { confirm, prompt } = useConfirm();
  const [dropping, setDropping] = useState(false);

  const importFiles = useAction({
    run: (sources: string[]) => raptr.call("files_import", { id, dir, sources }),
    done: (r) =>
      r.paths.length === 1 ? `Copied in ${r.paths[0]}` : `Copied in ${r.paths.length} items`,
    failed: "Couldn't copy them in",
    onDone: () => refresh(id),
  });

  // Files dropped on the window (desktop only: the web view hands over their paths).
  useEffect(() => {
    if (!inDesktop) return;
    let stop: (() => void) | undefined;
    let gone = false;
    void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
      const un = await getCurrentWebview().onDragDropEvent((e) => {
        if (e.payload.type === "enter" || e.payload.type === "over") setDropping(true);
        else if (e.payload.type === "leave") setDropping(false);
        else if (e.payload.type === "drop") {
          setDropping(false);
          if (e.payload.paths.length) importFiles.mutate(e.payload.paths);
        }
      });
      if (gone) un();
      else stop = un;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, [importFiles.mutate]);

  async function make(folder: boolean) {
    const name = await prompt({
      title: folder ? "New folder" : "New file",
      label: "Name",
      confirm: "Make it",
      maxLength: 255,
    });
    if (!name) return;
    try {
      const r = await raptr.call("file_create", { id, dir, name, folder });
      refresh(id);
      if (!folder) open(r.path);
    } catch (e) {
      toast.error("Couldn't make it", message(e));
    }
  }

  async function act(what: () => Promise<unknown>, done: string) {
    try {
      await what();
      toast.success(done);
      refresh(id);
    } catch (e) {
      toast.error("That didn't work", message(e));
    }
  }

  async function rename(f: FileEntry) {
    const name = await prompt({
      title: `Rename ${f.name}`,
      label: "New name",
      initial: f.name,
      confirm: "Rename",
    });
    if (name && name !== f.name)
      await act(() => raptr.call("file_rename", { id, path: f.path, name }), `Renamed to ${name}`);
  }

  async function remove(f: FileEntry) {
    const ok = await confirm({
      title: `Delete ${f.name}?`,
      description: "It goes to the server's trash, where you can restore it for 7 days.",
      confirm: "Delete",
      destructive: true,
    });
    if (ok)
      await act(
        () => raptr.call("delete_file", { id, path: f.path, confirm: true }),
        `${f.name} is in the trash`,
      );
  }

  async function upload() {
    const sources = await pickPath({ multiple: true, title: "Pick files to copy in" });
    if (sources.length) importFiles.mutate(sources);
  }

  const crumbs = dir ? dir.split("/") : [];
  return (
    <div className="relative flex h-full flex-col gap-3 p-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <nav aria-label="Folder" className="flex min-w-0 items-center gap-1 font-mono text-xs">
          <button
            type="button"
            className="rounded px-1.5 py-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            onClick={() => setDir("")}
          >
            files
          </button>
          {crumbs.map((c, i) => (
            <span key={crumbs.slice(0, i + 1).join("/")} className="flex items-center gap-1">
              <ChevronRight className="size-3 text-muted-foreground" />
              <button
                type="button"
                className="rounded px-1.5 py-1 hover:bg-muted"
                onClick={() => setDir(crumbs.slice(0, i + 1).join("/"))}
              >
                {c}
              </button>
            </span>
          ))}
        </nav>
        <div className="flex items-center gap-1.5">
          <Button variant="outline" size="sm" onClick={() => void make(false)}>
            <FilePlus data-icon="inline-start" /> File
          </Button>
          <Button variant="outline" size="sm" onClick={() => void make(true)}>
            <FolderPlus data-icon="inline-start" /> Folder
          </Button>
          {canPick && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => void upload()}
              disabled={importFiles.isPending}
            >
              <Upload data-icon="inline-start" /> Add files
            </Button>
          )}
          <DropdownMenu>
            <DropdownMenuTrigger
              render={<Button variant="outline" size="icon-sm" aria-label="More" />}
            >
              <MoreHorizontal />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              <DropdownMenuItem onClick={() => void openWith(id, dir, "editor")}>
                <Pencil /> Open the folder in your editor
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => void openWith(id, dir, "terminal")}>
                <SquareTerminal /> Open a terminal here
              </DropdownMenuItem>
              <DropdownMenuItem onClick={() => void openWith(id, dir, "reveal")}>
                <Folder /> Show in the file manager
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={showTrash}>
                <Trash2 /> Trash
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </div>

      {files.isPending && <Loading />}
      {files.isError && <Failed error={files.error} retry={() => void files.refetch()} />}
      {files.isSuccess && (
        <div className="min-h-0 flex-1 overflow-y-auto rounded-lg border bg-card">
          {dir && (
            <button
              type="button"
              onClick={() => setDir(parent(dir))}
              className="flex w-full items-center gap-3 border-b px-4 py-2 text-left text-sm text-muted-foreground hover:bg-muted"
            >
              <ArrowLeft className="size-4" /> Up
            </button>
          )}
          {files.data.length === 0 && (
            <Empty title="This folder is empty" className="m-4 border-0">
              {canPick ? "Drop files here to copy them in." : undefined}
            </Empty>
          )}
          <ul>
            {files.data.map((f) => (
              <li
                key={f.path}
                className="group flex items-center gap-3 border-b px-4 last:border-b-0 hover:bg-muted/60"
              >
                <button
                  type="button"
                  className="flex min-w-0 flex-1 items-center gap-3 py-2 text-left text-sm"
                  onClick={() => (f.is_dir ? setDir(f.path) : !BINARY.test(f.name) && open(f.path))}
                  title={!f.is_dir && BINARY.test(f.name) ? "Not a text file" : undefined}
                >
                  {f.is_dir ? (
                    <Folder className="size-4 shrink-0 text-brand" />
                  ) : ARCHIVE.test(f.name) ? (
                    <FileArchive className="size-4 shrink-0 text-muted-foreground" />
                  ) : (
                    <File className="size-4 shrink-0 text-muted-foreground" />
                  )}
                  <span className="truncate">{f.name}</span>
                </button>
                <span className="hidden w-20 text-right font-mono text-xs text-muted-foreground tabular-nums sm:block">
                  {f.is_dir ? "" : bytes(f.size)}
                </span>
                <span className="hidden w-28 text-right text-xs text-muted-foreground md:block">
                  {ago(f.modified)}
                </span>
                <DropdownMenu>
                  <DropdownMenuTrigger
                    render={
                      <Button
                        variant="ghost"
                        size="icon-xs"
                        aria-label={`Actions for ${f.name}`}
                        className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100 aria-expanded:opacity-100"
                      />
                    }
                  >
                    <MoreHorizontal />
                  </DropdownMenuTrigger>
                  <DropdownMenuContent align="end">
                    {!f.is_dir && !BINARY.test(f.name) && (
                      <DropdownMenuItem onClick={() => open(f.path)}>
                        <Pencil /> Edit
                      </DropdownMenuItem>
                    )}
                    <DropdownMenuItem onClick={() => void rename(f)}>
                      <Pencil /> Rename
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onClick={() =>
                        void act(
                          () => raptr.call("file_duplicate", { id, path: f.path }),
                          `Copied ${f.name}`,
                        )
                      }
                    >
                      <Copy /> Duplicate
                    </DropdownMenuItem>
                    <DropdownMenuItem
                      onClick={() =>
                        void act(
                          () => raptr.call("files_compress", { id, dir, names: [f.name] }),
                          `Packed ${f.name}`,
                        )
                      }
                    >
                      <FileArchive /> Pack as .zip
                    </DropdownMenuItem>
                    {ARCHIVE.test(f.name) && (
                      <DropdownMenuItem
                        onClick={() =>
                          void act(
                            () => raptr.call("file_extract", { id, path: f.path }),
                            `Unpacked ${f.name}`,
                          )
                        }
                      >
                        <PackageOpen /> Unpack here
                      </DropdownMenuItem>
                    )}
                    <DropdownMenuItem onClick={() => void openWith(id, f.path, "reveal")}>
                      <Folder /> Show in the file manager
                    </DropdownMenuItem>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem variant="destructive" onClick={() => void remove(f)}>
                      <Trash2 /> Delete
                    </DropdownMenuItem>
                  </DropdownMenuContent>
                </DropdownMenu>
              </li>
            ))}
          </ul>
        </div>
      )}
      {dropping && (
        <div className="pointer-events-none absolute inset-4 grid place-items-center rounded-xl border-2 border-dashed border-brand bg-brand-wash/80 font-medium text-brand">
          Drop to copy into {dir || "the server's folder"}
        </div>
      )}
    </div>
  );
}

export async function openWith(id: string, path: string, w: "editor" | "terminal" | "reveal") {
  try {
    const r = await raptr.call("open_path", { id, path, with: w });
    toast.success(`Opened in ${r.opened}`);
  } catch (e) {
    toast.error("Couldn't open it", message(e));
  }
}

function Editor({ id, path, onClose }: { id: string; path: string; onClose: () => void }) {
  const file = useQuery(q.file(id, path));
  const [text, setText] = useState<string | null>(null);
  const dirty = text !== null && text !== file.data?.content;
  const { confirm } = useConfirm();

  const save = useAction({
    run: (content: string) => raptr.call("write_file", { id, path, content }),
    done: `Saved ${path.split("/").at(-1)}`,
    failed: "Couldn't save it",
    // What was saved, not what's in the editor now: typing during the save stays unsaved.
    onDone: (_, content) => {
      queryClient.setQueryData(q.file(id, path).queryKey, { path, content });
      setText((now) => (now === content ? null : now));
      refresh(id);
    },
  });

  async function close() {
    if (dirty) {
      const ok = await confirm({
        title: "Close without saving?",
        description: "Your changes to this file are lost.",
        confirm: "Close",
        destructive: true,
      });
      if (!ok) return;
    }
    onClose();
  }

  return (
    <div className="flex h-full flex-col gap-3 p-6">
      <div className="flex items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <Button variant="ghost" size="icon-sm" onClick={() => void close()} aria-label="Close">
            <X />
          </Button>
          <span className="truncate font-mono text-sm">{path}</span>
          {dirty && <span className="size-2 rounded-full bg-warn" title="Not saved" />}
        </div>
        <div className="flex items-center gap-1.5">
          <Button variant="outline" size="sm" onClick={() => void openWith(id, path, "editor")}>
            <Pencil data-icon="inline-start" /> Open in your editor
          </Button>
          <Button
            size="sm"
            onClick={() => save.mutate(text ?? "")}
            disabled={!dirty || save.isPending}
          >
            <Save data-icon="inline-start" /> Save
          </Button>
        </div>
      </div>
      {file.isPending && <Loading />}
      {file.isError && <Failed error={file.error} retry={() => void file.refetch()} />}
      {file.isSuccess && (
        <div
          className={cn(
            "min-h-0 flex-1 overflow-hidden rounded-lg border",
            dirty && "border-warn/50",
          )}
        >
          <Suspense fallback={<Loading label="Opening" />}>
            <CodeEditor
              path={path}
              value={file.data.content}
              onChange={setText}
              onSave={() => dirty && save.mutate(text ?? "")}
            />
          </Suspense>
        </div>
      )}
    </div>
  );
}
