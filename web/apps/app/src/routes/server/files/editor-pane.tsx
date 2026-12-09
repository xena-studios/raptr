// The open file, beside the tree: its name and state, Open in your editor, Save, the
// editor (Monaco), and a status bar. Unsaved text is kept as a draft on this computer, so
// leaving and coming back offers it again; logs are read-only (the server writes them).
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, FolderOpen, Keyboard, Save, X } from "lucide-react";
import { lazy, Suspense, useCallback, useEffect, useRef, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import type { Cursor } from "@/components/monaco";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";
import { openWith } from "@/lib/open";
import { q, queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import { useAction } from "@/lib/use-action";
import { FileIcon } from "./icons";
import { isLog, nameOf, refreshFiles } from "./model";
import { useFileSettings } from "./settings";
import { ShortcutsDialog } from "./shortcuts";

const Monaco = lazy(() => import("@/components/monaco"));

const draftKey = (id: string, path: string) => `raptr.draft:${id}:${path}`;
function readDraft(id: string, path: string): string | null {
  try {
    return localStorage.getItem(draftKey(id, path));
  } catch {
    return null;
  }
}
function writeDraft(id: string, path: string, text: string | null) {
  try {
    if (text === null) localStorage.removeItem(draftKey(id, path));
    else localStorage.setItem(draftKey(id, path), text);
  } catch {
    // Not kept.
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
  const settings = useFileSettings();
  const file = useQuery(q.file(id, path));
  const saved = file.data?.content;
  const [text, setText] = useState<string | null>(null);
  const [restored, setRestored] = useState(false);
  const [cursor, setCursor] = useState<Cursor>({ line: 1, column: 1 });
  const [shortcuts, setShortcuts] = useState(false);
  const readOnly = isLog(path);
  const dirty = text !== null && saved !== undefined && text !== saved;

  // A draft from last time starts the editor, with a banner to drop it.
  const [start, setStart] = useState<string | null>(null);
  useEffect(() => {
    if (saved === undefined || start !== null) return;
    const draft = readOnly ? null : readDraft(id, path);
    if (draft !== null && draft !== saved) {
      setStart(draft);
      setText(draft);
      setRestored(true);
    } else setStart(saved);
  }, [saved, start, id, path, readOnly]);

  useEffect(() => onDirty(dirty), [dirty, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);
  useEffect(() => {
    if (!readOnly && text !== null) writeDraft(id, path, dirty ? text : null);
  }, [text, dirty, id, path, readOnly]);

  const save = useAction({
    run: (content: string) => raptr.call("write_file", { id, path, content }),
    done: (_r, _c) => (auto.current ? undefined : `Saved ${nameOf(path)}`),
    failed: "Couldn't save it",
    onDone: (_, content) => {
      queryClient.setQueryData(q.file(id, path).queryKey, { path, content });
      writeDraft(id, path, null);
      setRestored(false);
      refreshFiles(id);
    },
  });
  const auto = useRef(false);
  const doSave = useCallback(
    (byHand: boolean) => {
      if (!dirty || readOnly || save.isPending || text === null) return;
      auto.current = !byHand;
      save.mutate(text);
    },
    [dirty, readOnly, save, text],
  );

  // Saving as you type: a moment after the last key.
  useEffect(() => {
    if (!settings.autoSave || !dirty) return;
    const t = setTimeout(() => doSave(false), 1500);
    return () => clearTimeout(t);
  }, [settings.autoSave, dirty, doSave]);

  const status = readOnly ? "Read-only" : save.isPending ? "Saving…" : dirty ? "Unsaved" : "Saved";

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <FileIcon name={path} dir={false} />
        <span className="truncate text-sm font-medium">{nameOf(path)}</span>
        <span
          className={cn(
            "rounded px-1.5 py-0.5 font-mono text-[0.6rem] tracking-wider uppercase",
            dirty ? "bg-warn/15 text-warn-text" : "text-muted-foreground",
          )}
        >
          {status}
        </span>
        <span className="flex-1" />
        <Tip label="Show in Finder">
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label="Show in Finder"
            onClick={() => void openWith(id, path, "reveal")}
          >
            <FolderOpen />
          </Button>
        </Tip>
        <Tip label="Open in your editor">
          <Button
            size="icon-sm"
            variant="ghost"
            aria-label="Open in your editor"
            onClick={() => void openWith(id, path, "editor")}
          >
            <ExternalLink />
          </Button>
        </Tip>
        {!readOnly && (
          <Button size="sm" onClick={() => doSave(true)} disabled={!dirty || save.isPending}>
            <Save data-icon="inline-start" /> Save
          </Button>
        )}
        <Tip label="Close">
          <Button size="icon-sm" variant="ghost" aria-label="Close the file" onClick={onClose}>
            <X />
          </Button>
        </Tip>
      </div>

      {restored && (
        <div className="flex shrink-0 items-center gap-3 border-b bg-warn/10 px-3 py-1.5 text-sm">
          <span className="flex-1">Your unsaved changes from last time are back.</span>
          <Button
            size="xs"
            variant="ghost"
            onClick={() => {
              writeDraft(id, path, null);
              setRestored(false);
              setText(null);
              setStart(null);
            }}
          >
            Discard them
          </Button>
        </div>
      )}

      {file.isPending && <Loading />}
      {file.isError && (
        <div className="p-6">
          <Failed error={file.error} retry={() => void file.refetch()} />
        </div>
      )}
      {file.isSuccess && start !== null && (
        <div className="min-h-0 flex-1">
          <Suspense fallback={<Loading label="Opening the editor" />}>
            <Monaco
              key={start === saved ? "saved" : "draft"}
              path={path}
              value={start}
              onChange={setText}
              onSave={() => doSave(true)}
              onCursor={setCursor}
              readOnly={readOnly}
              wordWrap={settings.wordWrap}
            />
          </Suspense>
        </div>
      )}

      <div className="flex h-7 shrink-0 items-center gap-4 border-t px-3 font-mono text-[0.65rem] text-muted-foreground">
        <LanguageName path={path} />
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
    </div>
  );
}

/** The file's language, once the editor (which knows them) has loaded. */
function LanguageName({ path }: { path: string }) {
  const [label, setLabel] = useState("");
  useEffect(() => {
    let gone = false;
    void import("@/components/monaco").then((m) => !gone && setLabel(m.languageOf(path).label));
    return () => {
      gone = true;
    };
  }, [path]);
  return <span>{label}</span>;
}
