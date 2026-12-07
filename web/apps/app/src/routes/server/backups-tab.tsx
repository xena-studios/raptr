import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { Archive, Plus, RotateCcw, Trash2 } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { ago, bytes, dateTime } from "@/lib/format";
import { q, refreshServer } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

export default function BackupsTab({ server }: { server: ServerDetails }) {
  const id = server.id;
  const backups = useQuery(q.backups(id));
  const settings = useQuery(q.serverSettings(id)).data;
  const navigate = useNavigate();
  const { confirm } = useConfirm();
  const running =
    server.state !== "stopped" && server.state !== "crashed" && server.state !== "install_failed";

  const create = useAction({
    run: () => raptr.call("backup_create", { id }),
    done: "Backed up",
    failed: "Couldn't back it up",
    refresh: [["backups", id]],
  });
  const restore = useAction({
    run: (name: string) => raptr.call("backup_restore", { id, name, confirm: true }),
    done: (r) => `Restored ${r.restored}`,
    failed: "Couldn't restore it",
    onDone: () => refreshServer(id),
  });
  const remove = useAction({
    run: (name: string) => raptr.call("backup_delete", { id, name, confirm: true }),
    done: "Deleted the backup",
    failed: "Couldn't delete it",
    refresh: [["backups", id]],
  });

  const total = backups.data?.reduce((n, b) => n + b.size, 0) ?? 0;
  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6 p-6">
      <Section
        title="Backups"
        description={
          settings?.backup_every_hours
            ? `Automatic every ${settings.backup_every_hours} hours, keeping ${settings.backups_keep}. Change it in Settings.`
            : "Automatic backups are off. Turn them on in Settings."
        }
        actions={
          <>
            <Button
              variant="ghost"
              size="sm"
              onClick={() =>
                void navigate({ to: "/servers/$id/$tab", params: { id, tab: "settings" } })
              }
            >
              Schedule
            </Button>
            <Button
              onClick={() => create.mutate()}
              disabled={create.isPending || server.busy != null}
            >
              <Plus data-icon="inline-start" /> {create.isPending ? "Backing up…" : "Back up now"}
            </Button>
          </>
        }
      >
        {backups.isPending && <Loading />}
        {backups.isError && <Failed error={backups.error} retry={() => void backups.refetch()} />}
        {backups.data?.length === 0 && (
          <Empty icon={Archive} title="No backups yet">
            A backup is a copy of the whole server (worlds, settings, add-ons) you can go back to.
          </Empty>
        )}
        {!!backups.data?.length && (
          <>
            <ul className="divide-y rounded-lg border bg-card">
              {backups.data.map((b) => (
                <li key={b.name} className="flex items-center gap-3 px-4 py-3">
                  <Archive className="size-4 shrink-0 text-muted-foreground" />
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-2 text-sm">
                      <span title={dateTime(b.created)}>{ago(b.created)}</span>
                      {b.automatic && <Badge variant="secondary">automatic</Badge>}
                    </span>
                    <span className="block font-mono text-xs text-muted-foreground">
                      {b.name} · {bytes(b.size)}
                    </span>
                  </span>
                  <Button
                    variant="outline"
                    size="sm"
                    disabled={running || restore.isPending}
                    title={running ? "Stop the server to restore" : undefined}
                    onClick={async () => {
                      const ok = await confirm({
                        title: "Restore this backup?",
                        description: `All of ${server.name}'s files are replaced with the backup from ${dateTime(b.created)}. The files it has now are backed up first.`,
                        confirm: "Restore",
                        destructive: true,
                      });
                      if (ok) restore.mutate(b.name);
                    }}
                  >
                    <RotateCcw data-icon="inline-start" /> Restore
                  </Button>
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Delete the backup ${b.name}`}
                    onClick={async () => {
                      const ok = await confirm({
                        title: "Delete this backup?",
                        description: `The backup from ${dateTime(b.created)} is deleted for good.`,
                        confirm: "Delete",
                        destructive: true,
                      });
                      if (ok) remove.mutate(b.name);
                    }}
                  >
                    <Trash2 />
                  </Button>
                </li>
              ))}
            </ul>
            <p className="text-xs text-muted-foreground">
              {backups.data.length} backups · {bytes(total)} (backups share unchanged files, so they
              take less than this on disk)
            </p>
          </>
        )}
      </Section>
    </div>
  );
}
