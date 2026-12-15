// Schedules: the week ahead at a glance, each schedule with when it runs next and how
// its last run went, ready-made ones to start from, and an editor that reads like a
// sentence (when, do this, only if).
import { useQuery } from "@tanstack/react-query";
import {
  CircleAlert,
  CircleCheck,
  Copy,
  Ellipsis,
  LoaderCircle,
  PencilLine,
  Play,
  Plus,
  Trash2,
} from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed } from "@/components/empty";
import { Section } from "@/components/page";
import { ListSkeleton } from "@/components/skeleton";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { ago } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Editor } from "./editor";
import {
  blank,
  CATEGORY,
  category,
  isEvent,
  type Kit,
  mainIcon,
  type Spec,
  STEPS,
  specOf,
  stepKey,
  until,
  type View,
  when,
} from "./model";
import { QuickStart } from "./quick-start";
import { Week } from "./week";

export default function SchedulesTab({ server }: { server: ServerDetails }) {
  const { raptr, q } = useMachine();
  const id = server.id;
  const schedules = useQuery(q.schedules(id));
  const kit = useQuery(q.scheduleTemplates(id));
  const [editing, setEditing] = useState<Spec | null>(null);
  const [picking, setPicking] = useState(false);
  const { confirm } = useConfirm();
  const refresh = [["schedules", id]];

  const toggle = useAction({
    run: (v: { schedule: string; enabled: boolean }) =>
      raptr.call("schedule_set_enabled", { id, ...v }),
    refresh,
  });
  const run = useAction({
    run: (schedule: string) => raptr.call("schedule_run", { id, schedule }),
    done: (r) => r.message,
    refresh,
  });
  const remove = useAction({
    run: (schedule: string) => raptr.call("schedule_delete", { id, schedule, confirm: true }),
    done: "Deleted the schedule",
    refresh,
  });

  const list = schedules.data ?? [];
  const names = list.map((s) => s.name);
  const pick = (s: Spec | null) => {
    setPicking(false);
    setEditing(s ?? blank());
  };

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-6 p-6">
      <Section
        title="Schedules"
        description="Restarts, backups, updates, messages: on a timetable or when something happens. Times are this computer's; Raptr has to be running (the menu bar is enough)."
        actions={
          list.length > 0 && (
            <Button onClick={() => setPicking(true)}>
              <Plus data-icon="inline-start" /> New schedule
            </Button>
          )
        }
      >
        {schedules.isPending && <ListSkeleton rows={3} />}
        {schedules.isError && (
          <Failed error={schedules.error} retry={() => void schedules.refetch()} />
        )}
        {schedules.isSuccess && list.length === 0 && (
          <div className="flex flex-col gap-3">
            <p className="text-sm">Nothing's scheduled yet. Pick one to start from:</p>
            {kit.data && <QuickStart kit={kit.data} onPick={pick} taken={names} />}
          </div>
        )}
        {list.length > 0 && (
          <>
            <Week schedules={list} />
            <ul className="flex flex-col gap-2">
              {list.map((s) => (
                <ScheduleRow
                  key={s.id}
                  s={s}
                  onEdit={() => setEditing(specOf(s))}
                  onDuplicate={() =>
                    setEditing({ ...specOf(s), id: null, name: `${s.name} (copy)`.slice(0, 60) })
                  }
                  onToggle={(enabled) => s.id && toggle.mutate({ schedule: s.id, enabled })}
                  onRun={() => s.id && run.mutate(s.id)}
                  onDelete={async () => {
                    const ok = await confirm({
                      title: `Delete ${s.name}?`,
                      confirm: "Delete",
                      destructive: true,
                    });
                    if (ok && s.id) remove.mutate(s.id);
                  }}
                />
              ))}
            </ul>
          </>
        )}
      </Section>
      {picking && kit.data && (
        <Picker kit={kit.data} taken={names} onPick={pick} onClose={() => setPicking(false)} />
      )}
      {editing && (
        <Editor server={id} initial={editing} kit={kit.data} onClose={() => setEditing(null)} />
      )}
    </div>
  );
}

function Picker({
  kit,
  taken,
  onPick,
  onClose,
}: {
  kit: Kit;
  taken: string[];
  onPick: (s: Spec | null) => void;
  onClose: () => void;
}) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-3xl">
        <DialogHeader>
          <DialogTitle>New schedule</DialogTitle>
          <DialogDescription>Start from one of these and change what you like.</DialogDescription>
        </DialogHeader>
        <QuickStart kit={kit} onPick={onPick} taken={taken} />
      </DialogContent>
    </Dialog>
  );
}

function ScheduleRow({
  s,
  onEdit,
  onDuplicate,
  onToggle,
  onRun,
  onDelete,
}: {
  s: View;
  onEdit: () => void;
  onDuplicate: () => void;
  onToggle: (on: boolean) => void;
  onRun: () => void;
  onDelete: () => void;
}) {
  const Icon = mainIcon(s.steps);
  const event = isEvent(s.when);
  const [sentence] = s.status.split(" · ");
  return (
    <li
      className={cn(
        "flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border bg-card px-4 py-3",
        !s.enabled && "bg-card/50",
      )}
    >
      <span
        className={cn(
          "grid size-9 shrink-0 place-items-center rounded-lg",
          s.enabled ? CATEGORY[category(s.steps)].tile : "bg-muted text-muted-foreground",
        )}
      >
        <Icon className="size-4" />
      </span>
      <button type="button" className="min-w-0 flex-1 text-left" onClick={onEdit}>
        <span
          className={cn(
            "flex items-center gap-2 text-sm font-medium",
            !s.enabled && "text-muted-foreground",
          )}
        >
          {s.name}
          {s.running && (
            <span className="inline-flex items-center gap-1 font-mono text-[0.65rem] text-warn-text uppercase">
              <LoaderCircle className="size-3 animate-spin" /> running
            </span>
          )}
        </span>
        <span className="block truncate text-xs text-muted-foreground">
          {sentence}
          {s.players === "none" && " · if nobody's on"}
          {s.players === "some" && " · if someone's on"}
        </span>
        <span className="mt-1.5 flex flex-wrap items-center gap-1">
          {s.steps.map((step, i) => {
            const info = STEPS[stepKey(step)];
            return (
              <span
                // biome-ignore lint/suspicious/noArrayIndexKey: steps have no ids
                key={i}
                className="inline-flex items-center gap-1 rounded-md bg-muted px-1.5 py-0.5 text-[0.7rem] text-muted-foreground"
              >
                <info.icon className="size-3" />
                {chip(step)}
              </span>
            );
          })}
        </span>
      </button>
      <div className="flex w-36 shrink-0 flex-col items-end gap-0.5 text-right text-xs">
        <span className={s.enabled ? "text-foreground" : "text-muted-foreground"}>
          {!s.enabled
            ? "Off"
            : s.next_run
              ? until(s.next_run)
              : event
                ? "Waiting for it"
                : "Not again"}
        </span>
        {s.enabled && s.next_run && (
          <span className="text-muted-foreground">{when(s.next_run)}</span>
        )}
        {s.last_run && (
          <span
            className={cn(
              "inline-flex items-center gap-1",
              s.last_ok === false ? "text-danger-text" : "text-muted-foreground",
            )}
            title={s.last_message ?? undefined}
          >
            {s.last_ok === false ? (
              <CircleAlert className="size-3" />
            ) : (
              s.last_ok && <CircleCheck className="size-3 text-ok-text" />
            )}
            {s.last_ok === false ? "Failed" : "Ran"} {ago(s.last_run)}
          </span>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <Switch checked={s.enabled} onCheckedChange={onToggle} aria-label={`${s.name} on`} />
        <Button variant="outline" size="sm" onClick={onRun} disabled={s.running}>
          <Play data-icon="inline-start" /> Run now
        </Button>
        <DropdownMenu>
          <DropdownMenuTrigger
            render={<Button variant="ghost" size="icon-sm" aria-label={`More for ${s.name}`} />}
          >
            <Ellipsis />
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onClick={onEdit}>
              <PencilLine /> Change
            </DropdownMenuItem>
            <DropdownMenuItem onClick={onDuplicate}>
              <Copy /> Duplicate
            </DropdownMenuItem>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onClick={onDelete}>
              <Trash2 /> Delete
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
      {s.last_ok === false && s.last_message && (
        <p className="basis-full rounded-md bg-danger-wash px-2.5 py-1.5 text-xs text-danger-text">
          {s.last_message}
        </p>
      )}
    </li>
  );
}

/** A step in a few words, for the row. */
function chip(step: View["steps"][number]): string {
  switch (step.type) {
    case "command":
      return step.text;
    case "say":
      return `"${step.text}"`;
    case "wait":
      return step.seconds % 60 === 0 ? `Wait ${step.seconds / 60} min` : `Wait ${step.seconds} s`;
    case "warn":
      return `Warn ${step.minutes} min before`;
    case "wait_for_empty":
      return "Until nobody's on";
    default:
      return STEPS[step.type].label;
  }
}
