// A host's version: "Update to 11.4.14" (a patch release, in place), "Move to 11.8" (a
// major move into a new volume, with its warning), how the latest update went step by
// step, and "Go back" while the old version's data is kept.
import type { DbHostUpdatesResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle, CircleAlert, CircleCheck, LoaderCircle, Undo2 } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { dateTime } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { type DbHost, engineInfo } from "./shared";

export function Version({ host: h }: { host: DbHost }) {
  const { raptr, q } = useMachine();
  const { confirm } = useConfirm();
  const updates = useQuery(q.dbUpdates(h.id));
  const name = engineInfo(h.engine).name;
  const update = useAction({
    run: (to: string | null) => raptr.call("db_host_update", { id: h.id, to, confirm: true }),
    done: (r) => (r.major ? `Moving to ${r.to}…` : `Updating to ${r.to}…`),
    failed: "Couldn't update it",
    refresh: [["db-hosts"]],
  });
  const goBack = useAction({
    run: () => raptr.call("db_host_go_back", { id: h.id, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't go back",
    refresh: [["db-hosts"], ["databases"]],
  });
  if (updates.isPending)
    return (
      <Section title="Version">
        <Loading />
      </Section>
    );
  if (updates.isError)
    return (
      <Section title="Version">
        <Failed error={updates.error} retry={() => void updates.refetch()} />
      </Section>
    );
  const u = updates.data;
  const p = u.progress;
  const running = p?.state === "running";
  const busy = running || update.isPending || goBack.isPending || h.state === "data_gone";
  return (
    <Section
      title="Version"
      description="Stop the servers using it before updating. Updates are backed up first and checked after; one that doesn't check clean is rolled back by itself."
    >
      <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
        <div className="flex flex-wrap items-center gap-3">
          <p className="min-w-0 flex-1 text-sm">
            <span className="font-medium">
              {name} {u.release}
            </span>
            {u.patch ? (
              <Badge variant="secondary" className="ml-2">
                Update available: {u.patch}
              </Badge>
            ) : (
              !running && <span className="text-muted-foreground"> · up to date</span>
            )}
          </p>
          {u.patch && (
            <Button
              size="sm"
              disabled={busy}
              onClick={async () => {
                if (
                  await confirm({
                    title: `Update to ${u.patch}?`,
                    description: `Stop every server using ${h.name} first: what they wrote during the update would be lost if it goes back to its backup. ${h.name} is backed up, then stops for a moment while ${name} ${u.patch} starts on its data. If it doesn't check clean, it goes back to ${u.release} by itself.`,
                    confirm: "Update",
                  })
                )
                  update.mutate(null);
              }}
            >
              <ArrowUpCircle data-icon="inline-start" /> Update to {u.patch}
            </Button>
          )}
        </div>
        {p && <Progress progress={p} />}
        {u.majors.map((line) => (
          <div key={line} className="flex flex-wrap items-center gap-3 border-t pt-3">
            <p className="min-w-0 flex-1 text-sm text-muted-foreground">
              {name} {line} is a newer version. Moving to it is a bigger step: its data is moved
              across, and the {u.version} data is kept for 7 days in case you want to go back.
            </p>
            <Button
              size="sm"
              variant="outline"
              disabled={busy || u.go_back != null}
              onClick={async () => {
                if (
                  await confirm({
                    title: `Move to ${name} ${line}?`,
                    description: `Stop every server using ${h.name} first. Its databases are backed up and put into ${name} ${line} on a new volume; plugins may need an update to work with it. The ${u.version} data is kept for 7 days: Go back returns to it, but anything written on ${line} meanwhile is then only in a backup.`,
                    confirm: `Move to ${line}`,
                  })
                )
                  update.mutate(line);
              }}
            >
              Move to {line}
            </Button>
          </div>
        ))}
        {u.go_back && (
          <div className="flex flex-wrap items-center gap-3 border-t pt-3">
            <p className="min-w-0 flex-1 text-sm text-muted-foreground">
              Its {name} {u.go_back.version} data is kept until {dateTime(u.go_back.until)}.
            </p>
            <Button
              size="sm"
              variant="outline"
              disabled={busy}
              onClick={async () => {
                if (
                  await confirm({
                    title: `Go back to ${name} ${u.go_back?.version}?`,
                    description: `Stop every server using ${h.name} first. It goes back to its data from before the move: anything written on ${u.version} since is lost (it's backed up first, so it's in that backup).`,
                    confirm: "Go back",
                    destructive: true,
                  })
                )
                  goBack.mutate();
              }}
            >
              <Undo2 data-icon="inline-start" /> Go back to {u.go_back.version}
            </Button>
          </div>
        )}
      </div>
    </Section>
  );
}

type UpdateProgress = NonNullable<DbHostUpdatesResult["progress"]>;

function Progress({ progress: p }: { progress: UpdateProgress }) {
  const running = p.state === "running";
  return (
    <div className="flex flex-col gap-2 border-t pt-3" aria-live="polite">
      <p className="flex items-center gap-2 text-sm font-medium">
        {running ? (
          <LoaderCircle className="size-4 animate-spin" />
        ) : p.state === "done" ? (
          <CircleCheck className="size-4 text-emerald-500" />
        ) : (
          <CircleAlert className="size-4 text-amber-500" />
        )}
        {running
          ? `${p.major ? "Moving" : "Updating"} from ${p.from} to ${p.to}…`
          : (p.message ?? `${p.from} → ${p.to}`)}
      </p>
      {p.steps.length > 0 && (
        <ol className="flex flex-col gap-0.5 pl-6 text-xs text-muted-foreground">
          {p.steps.map((s, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: steps only ever get added
            <li key={i}>{s}</li>
          ))}
          {running && p.detail && <li className="font-mono">{p.detail}</li>}
        </ol>
      )}
    </div>
  );
}
