import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, RotateCcw, Trash2 } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Button } from "@/components/ui/button";
import { ago, bytes } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";

/** A server's trash: deleted files, kept for 7 days. */
export function TrashView({ id, onClose }: { id: string; onClose: () => void }) {
  const { raptr, q } = useMachine();
  const trash = useQuery(q.trash(id));
  const { confirm } = useConfirm();
  const refresh = [
    ["trash", id],
    ["files", id],
  ];
  const restore = useAction({
    run: (entry: string) => raptr.call("trash_restore", { id, entry }),
    done: (r) => `Restored ${r.path}`,
    refresh,
  });
  const purge = useAction({
    run: (entry: string) => raptr.call("trash_purge", { id, entry, confirm: true }),
    done: "Deleted for good",
    refresh,
  });
  const empty = useAction({
    run: () => raptr.call("trash_empty", { id, confirm: true }),
    done: "The trash is empty",
    refresh,
  });

  return (
    <div className="flex h-full flex-col gap-3 p-6">
      <div className="flex items-center justify-between">
        <Button variant="ghost" size="sm" onClick={onClose} className="-ml-2">
          <ArrowLeft data-icon="inline-start" /> Files
        </Button>
        <Button
          variant="destructive"
          size="sm"
          disabled={!trash.data?.length || empty.isPending}
          onClick={async () => {
            const ok = await confirm({
              title: "Empty the trash?",
              description: "Everything in it is deleted for good.",
              confirm: "Empty it",
              destructive: true,
            });
            if (ok) empty.mutate();
          }}
        >
          <Trash2 data-icon="inline-start" /> Empty the trash
        </Button>
      </div>
      {trash.isPending && <Loading />}
      {trash.isError && <Failed error={trash.error} retry={() => void trash.refetch()} />}
      {trash.data?.length === 0 && (
        <Empty icon={Trash2} title="The trash is empty">
          Deleted files wait here for 7 days before they're gone for good.
        </Empty>
      )}
      {!!trash.data?.length && (
        <ul className="divide-y rounded-lg border bg-card">
          {trash.data.map((t) => (
            <li key={t.entry} className="flex items-center gap-3 px-4 py-2.5 text-sm">
              <span className="min-w-0 flex-1">
                <span className="block truncate font-mono text-xs">{t.path}</span>
                <span className="block text-xs text-muted-foreground">
                  Deleted {ago(t.deleted)} · {t.expires}
                  {!t.is_dir && ` · ${bytes(t.size)}`}
                </span>
              </span>
              <Button variant="outline" size="sm" onClick={() => restore.mutate(t.entry)}>
                <RotateCcw data-icon="inline-start" /> Restore
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`Delete ${t.path} for good`}
                onClick={async () => {
                  const ok = await confirm({
                    title: "Delete it for good?",
                    description: t.path,
                    confirm: "Delete",
                    destructive: true,
                  });
                  if (ok) purge.mutate(t.entry);
                }}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
