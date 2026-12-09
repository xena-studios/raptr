// The open file, beside the tree: its name and state, save, and the editor.
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, Save, X } from "lucide-react";
import { useEffect, useState } from "react";
import CodeEditor from "@/components/code-editor";
import { Failed, Loading } from "@/components/empty";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import { openWith } from "@/lib/open";
import { q, queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import { useAction } from "@/lib/use-action";
import { FileIcon } from "./icons";
import { isLog, nameOf, refreshFiles } from "./model";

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
  const file = useQuery(q.file(id, path));
  const [text, setText] = useState<string | null>(null);
  const dirty = text !== null && text !== file.data?.content;
  const readOnly = isLog(path);
  useEffect(() => onDirty(dirty), [dirty, onDirty]);
  useEffect(() => () => onDirty(false), [onDirty]);

  const save = useAction({
    run: (content: string) => raptr.call("write_file", { id, path, content }),
    done: `Saved ${nameOf(path)}`,
    failed: "Couldn't save it",
    onDone: (_, content) => {
      queryClient.setQueryData(q.file(id, path).queryKey, { path, content });
      setText((now) => (now === content ? null : now));
      refreshFiles(id);
    },
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex h-10 shrink-0 items-center gap-2 border-b px-3">
        <FileIcon name={path} dir={false} />
        <span className="truncate text-sm font-medium">{nameOf(path)}</span>
        <span className="text-xs text-muted-foreground">
          {readOnly ? "Read-only" : save.isPending ? "Saving…" : dirty ? "Unsaved" : "Saved"}
        </span>
        <span className="flex-1" />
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
          <Button
            size="sm"
            onClick={() => save.mutate(text ?? "")}
            disabled={!dirty || save.isPending}
          >
            <Save data-icon="inline-start" /> Save
          </Button>
        )}
        <Tip label="Close">
          <Button size="icon-sm" variant="ghost" aria-label="Close the file" onClick={onClose}>
            <X />
          </Button>
        </Tip>
      </div>
      {file.isPending && <Loading />}
      {file.isError && (
        <div className="p-6">
          <Failed error={file.error} retry={() => void file.refetch()} />
        </div>
      )}
      {file.isSuccess && (
        <div className="min-h-0 flex-1">
          <CodeEditor
            path={path}
            value={file.data.content}
            onChange={setText}
            onSave={() => dirty && save.mutate(text ?? "")}
            readOnly={readOnly}
          />
        </div>
      )}
    </div>
  );
}
