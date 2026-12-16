// The open file, beside the tree: its name and state, Show in the file manager, Open in
// your editor, Save, the editor (Monaco), and a status bar.
//
// One editor per file, made once: new text (dropping a draft, loading the server's
// version) goes into it, never by remaking it. What the server has is the baseline
// (`saved`); what's in the editor is `text`; unsaved text is kept as a draft on this
// computer (a moment after typing stops, for two weeks). Saving sends the version the
// file was opened at: if the server changed it since, a bar offers theirs or yours.
// Logs are read-only (the server writes them); images show as a preview; other binary
// files and ones too big to edit get a screen saying where they can be opened.
import { RpcError } from "@raptr/protocol";
import { useMutation, useQuery } from "@tanstack/react-query";
import { Download, ExternalLink, FileWarning, FolderOpen, Keyboard, Save, X } from "lucide-react";
import { Suspense, useCallback, useEffect, useRef, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import type { Cursor, EditorHandle } from "@/components/monaco";
import { EditorSkeleton } from "@/components/skeleton";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { usePerm } from "@/lib/caller";
import { MonacoEditor as Monaco } from "@/lib/chunks";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { bytes } from "@/lib/format";
import { languageOf } from "@/lib/languages";
import { useMachine } from "@/lib/machine";
import { openWith, useFileManagerName } from "@/lib/open";
import { exportFiles } from "./export";
import { FileIcon } from "./icons";
import { isImage, isLog, MAX_IMAGE_BYTES, MAX_TEXT_BYTES, nameOf, parentOf } from "./model";
import { useFileSettings } from "./settings";
import { ShortcutsDialog } from "./shortcuts";
import { downloadFile } from "./uploads";

// Drafts: kept on this computer, forgotten after two weeks. Each keeps the file's
// modified time it was based on, so a save after the file changed elsewhere is a conflict.
const DRAFT_DAYS = 14;
const draftKey = (id: string, path: string) => `raptr.draft:${id}:${path}`;
interface Draft {
  text: string;
  /** The file's modified time the text was based on (absent in older drafts). */
  base?: string | null;
}
function readDraft(id: string, path: string): Draft | null {
  try {
    const raw = localStorage.getItem(draftKey(id, path));
    if (!raw) return null;
    const d = JSON.parse(raw) as { text?: unknown; at?: unknown; base?: unknown };
    if (typeof d.text !== "string" || typeof d.at !== "number") return null;
    if (Date.now() - d.at > DRAFT_DAYS * 86_400_000) {
      localStorage.removeItem(draftKey(id, path));
      return null;
    }
    const base = typeof d.base === "string" || d.base === null ? d.base : undefined;
    return { text: d.text, base };
  } catch {
    return null;
  }
}
let warnedDraft = false;
function writeDraft(id: string, path: string, draft: Draft | null) {
  try {
    if (draft === null) localStorage.removeItem(draftKey(id, path));
    else localStorage.setItem(draftKey(id, path), JSON.stringify({ ...draft, at: Date.now() }));
  } catch (e) {
    // Private storage, or it's full: say so once, since closing now would lose the edits.
    if (draft !== null && !warnedDraft) {
      warnedDraft = true;
      toast.error("Unsaved changes aren't kept on this computer", message(e));
    }
  }
}

export default function EditorPane({
  id,
  path,
  onDirty,
  onClose,
}: {
  id: string;
  path: string;
  onDirty: (dirty: boolean) => void;
  onClose: () => void;
}) {
  const { q, queryClient } = useMachine();
  const fileManager = useFileManagerName();
  // What the folder's listing says about it, to skip reading what can't be shown.
  const entry = queryClient
    .getQueryData(q.files(id, parentOf(path)).queryKey)
    ?.find((f) => f.path === path);
  const image = isImage(path);
  const tooBig = entry ? entry.size > (image ? MAX_IMAGE_BYTES : MAX_TEXT_BYTES) : false;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      {image || tooBig ? (
        <>
          <Header id={id} path={path} status="" onClose={onClose} fileManager={fileManager} />
          {tooBig ? (
            <NotHere
              id={id}
              path={path}
              fileManager={fileManager}
              why={image ? "It's too big to preview here." : "It's too big to edit here."}
            />
          ) : (
            <ImagePreview id={id} path={path} fileManager={fileManager} />
          )}
        </>
      ) : (
        <TextFile
          id={id}
          path={path}
          onDirty={onDirty}
          onClose={onClose}
          fileManager={fileManager}
        />
      )}
    </div>
  );
}

function TextFile({
  id,
  path,
  onDirty,
  onClose,
  fileManager,
}: {
  id: string;
  path: string;
  onDirty: (dirty: boolean) => void;
  onClose: () => void;
  fileManager: string;
}) {
  const { raptr, q, queryClient } = useMachine();
  const settings = useFileSettings();
  const file = useQuery(q.file(id, path));
  // The version the editor is based on: taken when the file opens and moved on only by
  // saving or loading. A refetch (the file changed on disk) doesn't move it, so a save
  // after that is refused as a conflict instead of undoing the other change.
  const [base, setBase] = useState<{ content: string; modified: string | null } | null>(null);
  const saved = base?.content;
  const mayWrite = usePerm()("files.write", id);
  const readOnly = isLog(path) || !mayWrite;
  const editor = useRef<EditorHandle>(null);
  const [initial, setInitial] = useState<string | null>(null);
  const [text, setText] = useState<string | null>(null);
  const [restored, setRestored] = useState(false);
  const [conflict, setConflict] = useState(false);
  const [cursor, setCursor] = useState<Cursor>({ line: 1, column: 1 });
  const [shortcuts, setShortcuts] = useState(false);
  const dirty = text !== null && saved !== undefined && text !== saved;

  // Where the editor starts, once: last time's draft if there is one, else the file. A
  // draft keeps the version it was based on: if the file changed since, saving it is a
  // conflict, and the bar says so straight away.
  useEffect(() => {
    const data = file.data;
    if (!data || initial !== null || data.binary) return;
    const modified = data.modified ?? null;
    const draft = readOnly ? null : readDraft(id, path);
    const restoring = draft !== null && draft.text !== data.content;
    const start = restoring ? draft.text : data.content;
    const changed = restoring && draft.base !== modified;
    setBase({
      content: data.content,
      modified: restoring && draft.base !== undefined ? draft.base : modified,
    });
    setInitial(start);
    setText(start);
    setRestored(restoring);
    setConflict(changed);
  }, [file.data, initial, readOnly, id, path]);

  useEffect(() => onDirty(dirty), [dirty, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);

  // The draft follows the text, a moment after typing stops, and is written at once when
  // the file closes (so the last keys aren't lost).
  const baseModified = base?.modified ?? null;
  const pendingDraft = useRef<(() => void) | null>(null);
  useEffect(() => {
    if (readOnly || text === null) return;
    const write = () => {
      pendingDraft.current = null;
      writeDraft(id, path, dirty ? { text, base: baseModified } : null);
    };
    pendingDraft.current = write;
    const t = setTimeout(write, 600);
    return () => clearTimeout(t);
  }, [text, dirty, baseModified, readOnly, id, path]);
  useEffect(() => () => pendingDraft.current?.(), []);

  /** Puts a version in the editor and makes it the baseline. */
  const load = useCallback(
    (next: string, modified: string | null) => {
      editor.current?.setValue(next);
      // And where a not-yet-shown editor starts.
      setInitial(next);
      setBase({ content: next, modified });
      setText(next);
      pendingDraft.current = null;
      writeDraft(id, path, null);
      setRestored(false);
      setConflict(false);
    },
    [id, path],
  );

  /** Whether the save under way was automatic (no toast for those). */
  const auto = useRef(false);
  const save = useMutation({
    // Sent with the version it was opened at; "keep mine" sends without one.
    mutationFn: ({ content, force }: { content: string; force?: boolean }) =>
      raptr.call("write_file", {
        id,
        path,
        content,
        expected_modified: force ? null : (base?.modified ?? null),
      }),
    onSuccess: (r, { content }) => {
      setBase({ content, modified: r.modified });
      queryClient.setQueryData(q.file(id, path).queryKey, (old) =>
        old ? { ...old, content, modified: r.modified, size: r.bytes } : old,
      );
      writeDraft(id, path, null);
      setRestored(false);
      setConflict(false);
      if (!auto.current) toast.success(`Saved ${nameOf(path)}`);
      // Only its folder's listing (size and date) changed.
      void queryClient.invalidateQueries({ queryKey: q.files(id, parentOf(path)).queryKey });
    },
    onError: (e) => {
      if (e instanceof RpcError && e.isConflict) setConflict(true);
      else toast.error("Couldn't save it", message(e));
    },
  });

  const { mutate, isPending: pending } = save;
  const doSave = useCallback(
    (byHand: boolean) => {
      if (!dirty || readOnly || pending || text === null) return;
      auto.current = !byHand;
      mutate({ content: text });
    },
    [dirty, readOnly, pending, mutate, text],
  );

  // Saving as you type: a moment after the last key (not while a conflict waits, nor a
  // draft from last time that hasn't been looked at: typing in it or saving it says yes).
  const untouchedDraft = restored && text === initial;
  useEffect(() => {
    if (!settings.autoSave || !dirty || conflict || untouchedDraft) return;
    const t = setTimeout(() => doSave(false), 1500);
    return () => clearTimeout(t);
  }, [settings.autoSave, dirty, conflict, untouchedDraft, doSave]);

  const status = readOnly ? "Read-only" : save.isPending ? "Saving…" : dirty ? "Unsaved" : "Saved";

  return (
    <>
      <Header
        id={id}
        path={path}
        status={status}
        dirty={dirty}
        onClose={onClose}
        fileManager={fileManager}
      >
        {!readOnly && !file.data?.binary && (
          <Button
            size="sm"
            variant={dirty ? "default" : "outline"}
            onClick={() => doSave(true)}
            disabled={!dirty || save.isPending}
          >
            <Save data-icon="inline-start" /> Save
          </Button>
        )}
      </Header>

      {restored && (
        <Bar tone="warn">
          <span className="flex-1">Your unsaved changes from last time are back.</span>
          <Button
            size="xs"
            variant="ghost"
            onClick={() => {
              const data = file.data;
              if (data && !data.binary) load(data.content, data.modified ?? null);
            }}
          >
            Discard them
          </Button>
        </Bar>
      )}
      {conflict && (
        <Bar tone="danger">
          <span className="flex-1">
            {nameOf(path)} changed on disk since{" "}
            {restored ? "these changes were made" : "you opened it"} (the server may have written
            it, or it was renamed or moved).
          </span>
          <Button
            size="xs"
            variant="outline"
            onClick={() =>
              void file.refetch().then((r) => {
                setConflict(false);
                if (r.data && !r.data.binary) load(r.data.content, r.data.modified ?? null);
              })
            }
          >
            Load theirs
          </Button>
          <Button
            size="xs"
            variant="destructive"
            onClick={() => text !== null && save.mutate({ content: text, force: true })}
          >
            Keep mine
          </Button>
        </Bar>
      )}

      {/* The editor's own frame while the file or the editor is on its way, so nothing
          moves when it opens. */}
      {(file.isPending || (file.data && !file.data.binary && initial === null)) && (
        <div className="min-h-0 flex-1">
          <EditorSkeleton label="Loading the file" />
        </div>
      )}
      {file.isError && (
        <div className="p-6">
          <Failed error={file.error} retry={() => void file.refetch()} />
        </div>
      )}
      {file.data?.binary && (
        <NotHere
          id={id}
          path={path}
          fileManager={fileManager}
          why="It isn't a text file, so it can't be edited here."
        />
      )}
      {initial !== null && (
        <div className="min-h-0 flex-1">
          <Suspense fallback={<EditorSkeleton />}>
            <Monaco
              handle={editor}
              path={path}
              value={initial}
              onChange={setText}
              onSave={() => doSave(true)}
              onCursor={setCursor}
              readOnly={readOnly}
              wordWrap={settings.wordWrap}
            />
          </Suspense>
        </div>
      )}

      <div className="flex h-7 shrink-0 items-center gap-4 border-t px-3 font-mono text-[0.6875rem] text-muted-foreground">
        <span>{languageOf(path).label}</span>
        <span className="tabular-nums">
          Ln {cursor.line}, Col {cursor.column}
        </span>
        <span className="flex-1" />
        <button
          type="button"
          onClick={() => setShortcuts(true)}
          className="flex items-center gap-1 hover:text-foreground"
        >
          <Keyboard className="size-3" /> Shortcuts · F1 for commands
        </button>
      </div>
      <ShortcutsDialog open={shortcuts} onClose={() => setShortcuts(false)} />
    </>
  );
}

function Header({
  id,
  path,
  status,
  dirty,
  onClose,
  fileManager,
  children,
}: {
  id: string;
  path: string;
  status: string;
  dirty?: boolean;
  onClose: () => void;
  fileManager: string;
  children?: React.ReactNode;
}) {
  const machine = useMachine();
  return (
    <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
      <FileIcon name={path} dir={false} />
      <span className="truncate text-sm font-medium">{nameOf(path)}</span>
      {status && (
        <span
          className={cn(
            "rounded px-1.5 py-0.5 font-mono text-[0.6875rem] tracking-wider uppercase",
            dirty ? "bg-warn/15 text-warn-text" : "text-muted-foreground",
          )}
        >
          {status}
        </span>
      )}
      <span className="flex-1" />
      {machine.remote ? (
        <Tip label="Download">
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label="Download"
            onClick={() => void downloadFile(machine, id, path)}
          >
            <Download />
          </Button>
        </Tip>
      ) : (
        <>
          <Tip label={`Show in ${fileManager}`}>
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label={`Show in ${fileManager}`}
              onClick={() => void openWith(machine, id, path, "reveal")}
            >
              <FolderOpen />
            </Button>
          </Tip>
          <Tip label="Open in your editor">
            <Button
              size="icon-sm"
              variant="ghost"
              aria-label="Open in your editor"
              onClick={() => void openWith(machine, id, path, "editor")}
            >
              <ExternalLink />
            </Button>
          </Tip>
        </>
      )}
      {children}
      <Tip label="Close">
        <Button size="icon-sm" variant="ghost" aria-label="Close the file" onClick={onClose}>
          <X />
        </Button>
      </Tip>
    </div>
  );
}

function Bar({ tone, children }: { tone: "warn" | "danger"; children: React.ReactNode }) {
  return (
    <div
      className={cn(
        "flex shrink-0 items-center gap-3 border-b px-3 py-1.5 text-sm",
        tone === "warn" ? "bg-warn/10" : "bg-danger/10",
      )}
    >
      {children}
    </div>
  );
}

/** A file that can't be edited here: why, and where it can be opened. */
function NotHere({
  id,
  path,
  why,
  fileManager,
}: {
  id: string;
  path: string;
  why: string;
  fileManager: string;
}) {
  const machine = useMachine();
  return (
    <div className="grid min-h-0 flex-1 place-items-center p-8">
      <div className="max-w-sm text-center">
        <FileWarning className="mx-auto size-8 text-muted-foreground" />
        <p className="mt-3 font-medium">{nameOf(path)}</p>
        <p className="mt-1 text-sm text-muted-foreground">{why}</p>
        <div className="mt-5 flex flex-wrap justify-center gap-2">
          {machine.remote ? (
            <Button
              size="sm"
              variant="outline"
              onClick={() => void downloadFile(machine, id, path)}
            >
              <Download data-icon="inline-start" /> Download
            </Button>
          ) : (
            <>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void openWith(machine, id, path, "reveal")}
              >
                <FolderOpen data-icon="inline-start" /> Show in {fileManager}
              </Button>
              <Button
                size="sm"
                variant="outline"
                onClick={() => void exportFiles(machine, id, [path])}
              >
                <Download data-icon="inline-start" /> Save a copy…
              </Button>
            </>
          )}
        </div>
      </div>
    </div>
  );
}

/** An image, as it is, on a checkerboard (for transparency). */
function ImagePreview({
  id,
  path,
  fileManager,
}: {
  id: string;
  path: string;
  fileManager: string;
}) {
  const { raptr } = useMachine();
  const image = useQuery({
    queryKey: ["file-image", id, path],
    queryFn: () => raptr.call("read_file", { id, path, as_base64: true }),
    gcTime: 0,
    retry: false,
  });
  if (image.isError)
    return <NotHere id={id} path={path} fileManager={fileManager} why={message(image.error)} />;
  if (!image.data) return <Loading />;
  const ext = path.split(".").at(-1)?.toLowerCase() ?? "png";
  const type = ext === "svg" ? "svg+xml" : ext === "jpg" ? "jpeg" : ext;
  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-3 overflow-auto bg-[conic-gradient(var(--color-muted)_25%,transparent_0_50%,var(--color-muted)_0_75%,transparent_0)] bg-size-[16px_16px] p-8">
      <img
        src={`data:image/${type};base64,${image.data.content}`}
        alt={nameOf(path)}
        className="max-h-full max-w-full rounded border bg-card object-contain shadow-sm [image-rendering:pixelated]"
      />
      <span className="rounded bg-card px-2 py-0.5 font-mono text-xs text-muted-foreground">
        {bytes(image.data.size)}
      </span>
    </div>
  );
}
