// A server's files: a folder tree on the left; on the right the folder's contents, the
// open file in the editor, or the trash. A toolbar with where you are, New and Add,
// a filter, the settings and full screen; files dropped from Finder go into the folder
// under the pointer.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useSearch } from "@tanstack/react-router";
import {
  ChevronRight,
  FilePlus,
  FolderPlus,
  Link2,
  Maximize2,
  Minimize2,
  PanelLeft,
  Plus,
  RefreshCw,
  Search,
  Server,
  Settings2,
  Upload,
  X,
} from "lucide-react";
import { type DragEvent, Suspense, useEffect, useMemo, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed } from "@/components/empty";
import { NativeNotice } from "@/components/native-notice";
import { EditorPaneSkeleton, FolderSkeleton } from "@/components/skeleton";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { Switch } from "@/components/ui/switch";
import { useNativeLocked, usePerm } from "@/lib/caller";
import { usePhone } from "@/lib/chrome";
import { EditorPane, preloadEditor } from "@/lib/chunks";
import { cn } from "@/lib/cn";
import { useNavigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { useFileManagerName } from "@/lib/open";
import { canPick } from "@/lib/pick";
import { inDesktop } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { TrashView } from "../trash";
import { useFileActions } from "./actions";
import { FileList } from "./list";
import {
  ancestors,
  type FileEntry,
  join,
  nameOf,
  parentOf,
  refreshFiles,
  sortEntries,
} from "./model";
import { type FileSettings, setFileSettings, useFileSettings } from "./settings";
import { LinkDialog, SftpDialog, TransfersStrip } from "./transfers";
import { Tree } from "./tree";
import { UploadsStrip } from "./uploads";

export default function FilesTab({ server }: { server: ServerDetails }) {
  const machine = useMachine();
  const { q } = machine;
  const id = server.id;
  const saved = useFileSettings();
  // A phone has no room for the folders beside the list: they start hidden there (the
  // button in the toolbar brings them), whatever the desktop remembers.
  const phone = usePhone();
  const [phoneTree, setPhoneTree] = useState(false);
  const settings = phone ? { ...saved, treeOpen: phoneTree } : saved;
  const showTree = (open: boolean) =>
    phone ? setPhoneTree(open) : setFileSettings({ treeOpen: open });
  const fileManager = useFileManagerName();
  const { confirm } = useConfirm();
  const write = usePerm()("files.write", id);
  const locked = useNativeLocked()(id);
  // Opened from a link (the Config tab's files): that file, or that folder.
  const search = useSearch({ strict: false }) as { file?: string; dir?: string };
  const navigate = useNavigate();
  const [dir, setDir] = useState(search.file ? parentOf(search.file) : (search.dir ?? ""));
  const [file, setFile] = useState<string | null>(search.file ?? null);
  const [trash, setTrash] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState("");
  const [full, setFull] = useState(false);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [dropping, setDropping] = useState<string | null>(null);
  const [bring, setBring] = useState<"link" | "sftp" | null>(null);

  // Moving to another folder keeps this one's list until the next arrives (dimmed), so the
  // list never blanks for a quick load.
  const listing = useQuery({ ...q.files(id, dir), placeholderData: keepPreviousData });
  // The editor, ahead of the first file opened here.
  useEffect(() => void preloadEditor(), []);
  const trashCount = useQuery(q.trash(id)).data?.length ?? 0;
  const { actions, dialogs } = useFileActions(id, (path) => openPath(path));

  const entries = useMemo(() => {
    const needle = filter.trim().toLowerCase();
    return sortEntries(listing.data ?? []).filter(
      (f) =>
        (settings.showHidden || !f.name.startsWith(".")) &&
        (!needle || f.name.toLowerCase().includes(needle)),
    );
  }, [listing.data, filter, settings.showHidden]);

  // What's selected, from the whole folder (a filter doesn't hide it from the bar's
  // actions); anything that's gone (moved, renamed, trashed) drops out.
  const chosen = useMemo(
    () => (listing.data ?? []).filter((f) => selected.has(f.path)),
    [listing.data, selected],
  );
  useEffect(() => {
    if (chosen.length !== selected.size) setSelected(new Set(chosen.map((f) => f.path)));
  }, [chosen, selected.size]);

  // The way to the current folder or file stays open in the tree.
  useEffect(() => {
    const way = ancestors(file ? parentOf(file) : dir);
    if (way.length) setExpanded((e) => (way.every((p) => e.has(p)) ? e : new Set([...e, ...way])));
  }, [dir, file]);

  useEffect(() => {
    if (!full) return;
    // Escape leaves full screen only when nothing else takes it (a menu, a dialog, a
    // field, the editor).
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || e.defaultPrevented || file) return;
      const t = e.target as HTMLElement | null;
      if (t?.closest("input, textarea, [role=menu], [role=dialog], .monaco-editor")) return;
      if (document.querySelector("[role=menu], [role=dialog]")) return;
      setFull(false);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [full, file]);

  // A link followed while the tab is open; then it's taken off the address.
  // biome-ignore lint/correctness/useExhaustiveDependencies: only when the link changes
  useEffect(() => {
    if (!search.file && search.dir === undefined) return;
    if (search.file) void openPath(search.file);
    else if (search.dir !== undefined && search.dir !== dir) void goTo(search.dir);
    void navigate({ to: ".", search: {}, replace: true });
  }, [search.file, search.dir]);

  /** Leaving an edited file asks first. */
  async function leave(): Promise<boolean> {
    if (!dirty) return true;
    return confirm({
      title: "Leave without saving?",
      description: "Your changes stay as a draft: open the file again to get them back.",
      confirm: "Leave",
    });
  }

  async function goTo(next: string) {
    if (!(await leave())) return;
    setFile(null);
    setTrash(false);
    setDir(next);
    setSelected(new Set());
    setFilter("");
  }

  async function openPath(path: string) {
    if (path === file || !(await leave())) return;
    setTrash(false);
    setDir(parentOf(path));
    setFile(path);
    setSelected(new Set());
    setFilter("");
  }

  function open(f: FileEntry) {
    if (f.is_dir) void goTo(f.path);
    else void openPath(f.path);
  }

  function dropInto(e: DragEvent, to: string) {
    const raw = e.dataTransfer.getData("application/x-raptr-paths");
    if (!raw) return;
    e.preventDefault();
    const paths: string[] = JSON.parse(raw);
    const items = paths.map((p) => ({
      name: nameOf(p),
      path: p,
      is_dir: false,
      size: 0,
      modified: null,
    }));
    void actions.move(items, to);
    setSelected(new Set());
  }

  // Files dropped from Finder (the desktop app hands over their paths) go into the
  // folder under the pointer, or the one shown.
  useEffect(() => {
    if (!inDesktop || machine.remote) return;
    let stop: (() => void) | undefined;
    let gone = false;
    const target = (x: number, y: number) => {
      const r = window.devicePixelRatio || 1;
      const el = document.elementFromPoint(x / r, y / r)?.closest<HTMLElement>("[data-drop-dir]");
      return el?.dataset.dropDir ?? dir;
    };
    void import("@tauri-apps/api/webview").then(async ({ getCurrentWebview }) => {
      const un = await getCurrentWebview().onDragDropEvent((e) => {
        const p = e.payload;
        if (p.type === "enter" || p.type === "over")
          setDropping(target(p.position.x, p.position.y));
        else if (p.type === "leave") setDropping(null);
        else if (p.type === "drop") {
          setDropping(null);
          if (p.paths.length) void actions.importPaths(target(p.position.x, p.position.y), p.paths);
        }
      });
      if (gone) un();
      else stop = un;
    });
    return () => {
      gone = true;
      stop?.();
    };
  }, [dir, actions.importPaths, machine.remote]);

  const crumbs = ancestors(file ?? dir);
  const tool =
    "grid size-7 place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-muted hover:text-foreground coarse:size-9";

  return (
    <div className={cn("flex h-full flex-col p-4", full && "fixed inset-0 z-40 bg-background p-3")}>
      {locked && <NativeNotice className="mb-3" />}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border bg-card">
        <div className="flex h-11 shrink-0 items-center gap-1.5 border-b px-2">
          {!settings.treeOpen && (
            <Tip label="Show the folders">
              <button
                type="button"
                className={tool}
                aria-label="Show the folders"
                onClick={() => showTree(true)}
              >
                <PanelLeft className="size-4" />
              </button>
            </Tip>
          )}
          <nav
            aria-label="Where you are"
            className="flex min-w-0 flex-1 items-center gap-0.5 text-sm"
          >
            <button
              type="button"
              onClick={() => void goTo("")}
              className="shrink-0 rounded-md px-2 py-1 text-muted-foreground hover:bg-muted hover:text-foreground"
            >
              Files
            </button>
            {crumbs.map((c, i) => {
              const last = i === crumbs.length - 1;
              const isFile = last && file !== null;
              return (
                <span
                  key={c}
                  className={cn("flex items-center gap-0.5", last ? "shrink-0" : "min-w-0")}
                >
                  <ChevronRight className="size-3.5 shrink-0 text-muted-foreground/60" />
                  <button
                    type="button"
                    disabled={isFile}
                    onClick={() => void goTo(c)}
                    className={cn(
                      "truncate rounded-md px-2 py-1 hover:bg-muted",
                      last
                        ? "font-medium text-foreground disabled:hover:bg-transparent"
                        : "text-muted-foreground",
                    )}
                  >
                    {nameOf(c)}
                  </button>
                </span>
              );
            })}
            {trash && (
              <span className="flex items-center gap-0.5">
                <ChevronRight className="size-3.5 text-muted-foreground/60" />
                <span className="px-2 py-1 font-medium">Trash</span>
              </span>
            )}
          </nav>

          {!file && !trash && (
            <label className="hidden h-7 w-44 items-center gap-1.5 rounded-md border px-2 text-sm focus-within:border-brand/60 sm:flex">
              <Search className="size-3.5 shrink-0 text-muted-foreground" />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                onKeyDown={(e) => e.key === "Escape" && setFilter("")}
                placeholder="Filter this folder"
                aria-label="Filter this folder"
                className="min-w-0 flex-1 bg-transparent text-xs outline-none placeholder:text-muted-foreground"
              />
              {filter && (
                <button type="button" aria-label="Clear the filter" onClick={() => setFilter("")}>
                  <X className="size-3 text-muted-foreground" />
                </button>
              )}
            </label>
          )}
          {write && (
            <DropdownMenu>
              <DropdownMenuTrigger render={<Button size="sm" variant="outline" />}>
                <Plus data-icon="inline-start" /> New
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end" className="min-w-48">
                <DropdownMenuItem onClick={() => void actions.create(dir, false)}>
                  <FilePlus /> File
                </DropdownMenuItem>
                <DropdownMenuItem onClick={() => void actions.create(dir, true)}>
                  <FolderPlus /> Folder
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                {(canPick || machine.remote) && (
                  <DropdownMenuItem onClick={() => void actions.addFiles(dir)}>
                    <Upload /> {machine.remote ? "Upload files…" : "Add files from this computer…"}
                  </DropdownMenuItem>
                )}
                <DropdownMenuItem onClick={() => setBring("link")}>
                  <Link2 /> Download from a link…
                </DropdownMenuItem>
                <DropdownMenuItem onClick={() => setBring("sftp")}>
                  <Server /> Copy from another server (SFTP)…
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>
          )}
          <Tip label="Refresh">
            <button
              type="button"
              className={tool}
              aria-label="Refresh"
              onClick={() => refreshFiles(machine, id)}
            >
              <RefreshCw className={cn("size-4", listing.isFetching && "animate-spin")} />
            </button>
          </Tip>
          <SettingsPopover settings={settings} tool={tool} />
          <Tip label={full ? "Leave full screen" : "Full screen"}>
            <button
              type="button"
              className={tool}
              aria-label={full ? "Leave full screen" : "Full screen"}
              onClick={() => setFull(!full)}
            >
              {full ? <Minimize2 className="size-4" /> : <Maximize2 className="size-4" />}
            </button>
          </Tip>
        </div>

        <div className="flex min-h-0 flex-1">
          {settings.treeOpen && (
            <Tree
              id={id}
              dir={dir}
              file={file}
              expanded={expanded}
              toggle={(path, open) =>
                setExpanded((e) => {
                  const next = new Set(e);
                  if (open ?? !e.has(path)) next.add(path);
                  else next.delete(path);
                  return next;
                })
              }
              open={open}
              goTo={(d) => void goTo(d)}
              actions={actions}
              showHidden={settings.showHidden}
              trashCount={trashCount}
              trashOpen={trash}
              showTrash={() =>
                void leave().then((ok) => {
                  if (!ok) return;
                  setFile(null);
                  setTrash(true);
                })
              }
              hide={() => showTree(false)}
              refresh={() => refreshFiles(machine, id)}
              dropInto={dropInto}
            />
          )}
          <div className="relative flex min-w-0 flex-1 flex-col" data-drop-dir={dir}>
            <TransfersStrip id={id} />
            <UploadsStrip machine={machine} id={id} />
            {trash ? (
              <div className="min-h-0 flex-1 overflow-y-auto">
                <TrashView id={id} onClose={() => setTrash(false)} />
              </div>
            ) : file ? (
              <Suspense fallback={<EditorPaneSkeleton name={nameOf(file)} />}>
                <EditorPane
                  key={file}
                  id={id}
                  path={file}
                  onDirty={setDirty}
                  onClose={() => void leave().then((ok) => ok && setFile(null))}
                />
              </Suspense>
            ) : (
              <>
                {write && selected.size > 0 && (
                  <SelectionBar
                    count={chosen.length}
                    onMove={() => actions.moveTo(chosen)}
                    onCompress={() => actions.compress(dir, chosen)}
                    onDelete={() =>
                      void actions.remove(chosen).then((done) => done && setSelected(new Set()))
                    }
                    onClear={() => setSelected(new Set())}
                  />
                )}
                {listing.isPending && <FolderSkeleton />}
                {listing.isError && (
                  <div className="p-6">
                    <Failed error={listing.error} retry={() => void listing.refetch()} />
                  </div>
                )}
                {listing.isSuccess && (
                  <div
                    aria-busy={listing.isPlaceholderData || undefined}
                    className={cn(
                      "flex min-h-0 flex-1 flex-col transition-opacity duration-150",
                      listing.isPlaceholderData && "opacity-60 delay-150",
                    )}
                  >
                    <FileList
                      id={id}
                      dir={dir}
                      entries={entries}
                      selected={selected}
                      setSelected={setSelected}
                      open={open}
                      actions={actions}
                      singleClick={settings.singleClick}
                      refresh={() => refreshFiles(machine, id)}
                      dropInto={dropInto}
                      empty={
                        <p className="px-6 py-12 text-center text-sm text-muted-foreground">
                          {filter
                            ? `Nothing here matches “${filter.trim()}”.`
                            : canPick && !machine.remote
                              ? `This folder is empty. Drop files here from ${fileManager} to copy them in.`
                              : "This folder is empty."}
                        </p>
                      }
                    />
                  </div>
                )}
              </>
            )}
            {dropping !== null && (
              <div className="pointer-events-none absolute inset-3 grid place-items-center rounded-lg border-2 border-dashed border-brand bg-brand-wash/80 text-sm font-medium text-brand">
                Drop to copy into {dropping ? join("", dropping) : "the server's folder"}
              </div>
            )}
          </div>
        </div>
      </div>
      {dialogs}
      <LinkDialog id={id} dir={dir} open={bring === "link"} onClose={() => setBring(null)} />
      <SftpDialog id={id} dir={dir} open={bring === "sftp"} onClose={() => setBring(null)} />
    </div>
  );
}

function SelectionBar({
  count,
  onMove,
  onCompress,
  onDelete,
  onClear,
}: {
  count: number;
  onMove: () => void;
  onCompress: () => void;
  onDelete: () => void;
  onClear: () => void;
}) {
  return (
    <div className="flex h-10 shrink-0 items-center gap-1.5 border-b bg-brand-wash/40 px-3 text-sm">
      <span className="font-medium tabular-nums">{count} selected</span>
      <span className="flex-1" />
      <Button size="xs" variant="outline" onClick={onMove}>
        Move to…
      </Button>
      <Button size="xs" variant="outline" onClick={onCompress}>
        Compress…
      </Button>
      <Button size="xs" variant="destructive" onClick={onDelete}>
        Move to trash
      </Button>
      <Button size="xs" variant="ghost" onClick={onClear}>
        Clear
      </Button>
    </div>
  );
}

const OPTIONS: { key: keyof FileSettings; label: string; hint: string }[] = [
  {
    key: "singleClick",
    label: "Open with one click",
    hint: "Else double-click; one click selects.",
  },
  { key: "showHidden", label: "Show hidden files", hint: "Names that start with a dot." },
  { key: "wordWrap", label: "Wrap long lines", hint: "In the editor." },
  { key: "autoSave", label: "Save as you type", hint: "A moment after you stop." },
];

function SettingsPopover({ settings, tool }: { settings: FileSettings; tool: string }) {
  return (
    <Popover>
      <Tip label="File settings">
        <PopoverTrigger className={tool} aria-label="File settings">
          <Settings2 className="size-4" />
        </PopoverTrigger>
      </Tip>
      <PopoverContent align="end" className="w-72 p-1">
        {OPTIONS.map((o) => (
          // biome-ignore lint/a11y/noLabelWithoutControl: the switch inside is the control
          <label
            key={o.key}
            className="flex cursor-pointer items-start gap-3 rounded-md px-3 py-2 hover:bg-muted"
          >
            <span className="min-w-0 flex-1">
              <span className="block text-sm">{o.label}</span>
              <span className="block text-xs text-muted-foreground">{o.hint}</span>
            </span>
            <Switch
              checked={Boolean(settings[o.key])}
              onCheckedChange={(on) => setFileSettings({ [o.key]: on })}
              className="mt-0.5"
            />
          </label>
        ))}
      </PopoverContent>
    </Popover>
  );
}
