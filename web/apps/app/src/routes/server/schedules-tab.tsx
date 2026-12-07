// Schedules: steps (say something, wait, back up, restart, update…) run at a time of day
// or every so often.
import type { ScheduleSaveParams, SchedulesListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowDown,
  ArrowUp,
  CalendarClock,
  ChevronDown,
  Play,
  Plus,
  Trash2,
  X,
} from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field, Select, SwitchRow } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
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
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { ago } from "@/lib/format";
import { q } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Spec = ScheduleSaveParams["schedule"];
type Step = Spec["steps"][number];
type Day = "mon" | "tue" | "wed" | "thu" | "fri" | "sat" | "sun";
type View = SchedulesListResult[number];

const DAYS: Day[] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
const STEP_LABEL: Record<Step["type"], string> = {
  command: "Type a command",
  wait: "Wait",
  backup: "Back up",
  restart: "Restart",
  stop: "Stop",
  start: "Start",
  update_server: "Update (safely)",
};

/** Only what schedule_save takes: the list's rows also carry status, next run and the like. */
const specOf = (s: View): Spec => ({
  id: s.id ?? null,
  name: s.name,
  enabled: s.enabled,
  only_when_running: s.only_when_running,
  when: s.when,
  steps: s.steps,
});

const blank = (): Spec => ({
  name: "",
  enabled: true,
  only_when_running: true,
  when: { type: "daily", time: "04:00", days: [...DAYS] },
  steps: [{ type: "restart" }],
});

export default function SchedulesTab({ server }: { server: ServerDetails }) {
  const id = server.id;
  const schedules = useQuery(q.schedules(id));
  const templates = useQuery(q.scheduleTemplates(id));
  const [editing, setEditing] = useState<Spec | null>(null);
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

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-6 p-6">
      <Section
        title="Schedules"
        description="Times are this computer's. Raptr has to be running (in the menu bar is enough)."
        actions={
          <DropdownMenu>
            <DropdownMenuTrigger render={<Button />}>
              <Plus data-icon="inline-start" /> New schedule <ChevronDown data-icon="inline-end" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {templates.data?.map((t) => (
                <DropdownMenuItem key={t.name} onClick={() => setEditing({ ...t, id: undefined })}>
                  {t.name}
                </DropdownMenuItem>
              ))}
              <DropdownMenuSeparator />
              <DropdownMenuItem onClick={() => setEditing(blank())}>From scratch</DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        }
      >
        {schedules.isPending && <Loading />}
        {schedules.isError && (
          <Failed error={schedules.error} retry={() => void schedules.refetch()} />
        )}
        {schedules.data?.length === 0 && (
          <Empty icon={CalendarClock} title="No schedules">
            Restart every night with a warning to players, back up every few hours, or install
            updates while everyone's asleep.
          </Empty>
        )}
        {!!schedules.data?.length && (
          <ul className="divide-y rounded-lg border bg-card">
            {schedules.data.map((s) => (
              <ScheduleRow
                key={s.id}
                s={s}
                onEdit={() => setEditing(specOf(s))}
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
        )}
      </Section>
      {editing && <Editor id={id} initial={editing} onClose={() => setEditing(null)} />}
    </div>
  );
}

function ScheduleRow({
  s,
  onEdit,
  onToggle,
  onRun,
  onDelete,
}: {
  s: View;
  onEdit: () => void;
  onToggle: (on: boolean) => void;
  onRun: () => void;
  onDelete: () => void;
}) {
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <Switch checked={s.enabled} onCheckedChange={onToggle} aria-label={`${s.name} on`} />
      <button type="button" className="min-w-0 flex-1 text-left" onClick={onEdit}>
        <span className={cn("block text-sm font-medium", !s.enabled && "text-muted-foreground")}>
          {s.name}{" "}
          {s.running && (
            <span className="ml-1 font-mono text-[0.65rem] text-warn uppercase">running</span>
          )}
        </span>
        <span className="block truncate text-xs text-muted-foreground">{s.status}</span>
        <span className="block truncate font-mono text-xs text-muted-foreground">{s.summary}</span>
      </button>
      {s.last_run && (
        <span className="hidden text-xs text-muted-foreground md:block">
          last {ago(s.last_run)}
        </span>
      )}
      <Button variant="outline" size="sm" onClick={onRun} disabled={s.running}>
        <Play data-icon="inline-start" /> Run now
      </Button>
      <Button variant="ghost" size="icon-sm" aria-label={`Delete ${s.name}`} onClick={onDelete}>
        <Trash2 />
      </Button>
    </li>
  );
}

function Editor({ id, initial, onClose }: { id: string; initial: Spec; onClose: () => void }) {
  const [spec, setSpec] = useState<Spec>(() =>
    structuredClone({ ...initial, id: initial.id ?? undefined }),
  );
  const save = useAction({
    run: () => raptr.call("schedule_save", { id, schedule: { ...spec, id: spec.id ?? null } }),
    done: (r) => `Saved ${r.name}`,
    failed: "Couldn't save it",
    refresh: [["schedules", id]],
    onDone: onClose,
  });

  function submit(e: FormEvent) {
    e.preventDefault();
    save.mutate();
  }
  const setStep = (i: number, step: Step) =>
    setSpec({ ...spec, steps: spec.steps.map((s, j) => (j === i ? step : s)) });
  const move = (i: number, by: number) => {
    const steps = [...spec.steps];
    const [s] = steps.splice(i, 1);
    if (s) steps.splice(i + by, 0, s);
    setSpec({ ...spec, steps });
  };
  const add = (type: Step["type"]) => {
    const step: Step =
      type === "command"
        ? { type, text: "say " }
        : type === "wait"
          ? { type, seconds: 60 }
          : ({ type } as Step);
    setSpec({ ...spec, steps: [...spec.steps, step] });
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-xl">
        <form onSubmit={submit} className="flex flex-col gap-5">
          <DialogHeader>
            <DialogTitle>{initial.id ? `Change ${initial.name}` : "New schedule"}</DialogTitle>
          </DialogHeader>
          <Field label="Name" htmlFor="s-name">
            <Input
              id="s-name"
              value={spec.name}
              onChange={(e) => setSpec({ ...spec, name: e.target.value })}
              maxLength={60}
              required
            />
          </Field>

          <Field label="When">
            <div className="flex flex-col gap-3">
              <Select
                aria-label="How often"
                value={spec.when.type}
                onChange={(e) =>
                  setSpec({
                    ...spec,
                    when:
                      e.target.value === "every"
                        ? { type: "every", minutes: 360 }
                        : { type: "daily", time: "04:00", days: [...DAYS] },
                  })
                }
              >
                <option value="daily">At a time of day</option>
                <option value="every">Every so often</option>
              </Select>
              {spec.when.type === "daily" ? (
                <>
                  <Input
                    type="time"
                    aria-label="Time"
                    value={spec.when.time}
                    onChange={(e) =>
                      spec.when.type === "daily" &&
                      setSpec({ ...spec, when: { ...spec.when, time: e.target.value } })
                    }
                    className="w-36"
                  />
                  <div className="flex flex-wrap gap-1">
                    {DAYS.map((d) => {
                      const on = spec.when.type === "daily" && spec.when.days.includes(d);
                      return (
                        <button
                          key={d}
                          type="button"
                          aria-pressed={on}
                          onClick={() =>
                            spec.when.type === "daily" &&
                            setSpec({
                              ...spec,
                              when: {
                                ...spec.when,
                                days: on
                                  ? spec.when.days.filter((x) => x !== d)
                                  : DAYS.filter(
                                      (x) =>
                                        x === d ||
                                        (spec.when.type === "daily" && spec.when.days.includes(x)),
                                    ),
                              },
                            })
                          }
                          className={cn(
                            "h-8 w-11 rounded-md border font-mono text-[0.7rem] uppercase",
                            on
                              ? "border-brand/60 bg-brand-wash text-brand"
                              : "text-muted-foreground",
                          )}
                        >
                          {d}
                        </button>
                      );
                    })}
                  </div>
                </>
              ) : (
                <Select
                  aria-label="Every"
                  value={spec.when.minutes}
                  onChange={(e) =>
                    setSpec({ ...spec, when: { type: "every", minutes: Number(e.target.value) } })
                  }
                >
                  {[5, 10, 15, 30, 60, 120, 180, 240, 360, 480, 720, 1440].map((m) => (
                    <option key={m} value={m}>
                      Every {m < 60 ? `${m} minutes` : m === 60 ? "hour" : `${m / 60} hours`}
                    </option>
                  ))}
                </Select>
              )}
            </div>
          </Field>

          <Field
            label="Steps"
            help="They run in order. A wait lets players finish what they're doing."
          >
            <ol className="flex flex-col gap-2">
              {spec.steps.map((step, i) => (
                <li
                  // biome-ignore lint/suspicious/noArrayIndexKey: steps have no ids; order is the identity
                  key={i}
                  className="flex items-center gap-2 rounded-md border bg-sunken px-2 py-1.5"
                >
                  <span className="w-5 text-center font-mono text-xs text-muted-foreground">
                    {i + 1}
                  </span>
                  <span className="w-28 shrink-0 text-sm">{STEP_LABEL[step.type]}</span>
                  {step.type === "command" && (
                    <Input
                      aria-label="Command"
                      value={step.text}
                      onChange={(e) => setStep(i, { type: "command", text: e.target.value })}
                      className="h-7 font-mono text-xs"
                    />
                  )}
                  {step.type === "wait" && (
                    <Select
                      aria-label="How long"
                      value={step.seconds}
                      onChange={(e) =>
                        setStep(i, { type: "wait", seconds: Number(e.target.value) })
                      }
                      className="h-7"
                    >
                      {[10, 30, 60, 120, 300, 600, 900, 1800].map((s) => (
                        <option key={s} value={s}>
                          {s < 60 ? `${s} seconds` : `${s / 60} minute${s === 60 ? "" : "s"}`}
                        </option>
                      ))}
                    </Select>
                  )}
                  <span className="ml-auto flex shrink-0">
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-xs"
                      aria-label="Up"
                      disabled={i === 0}
                      onClick={() => move(i, -1)}
                    >
                      <ArrowUp />
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-xs"
                      aria-label="Down"
                      disabled={i === spec.steps.length - 1}
                      onClick={() => move(i, 1)}
                    >
                      <ArrowDown />
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-xs"
                      aria-label="Remove the step"
                      onClick={() =>
                        setSpec({ ...spec, steps: spec.steps.filter((_, j) => j !== i) })
                      }
                    >
                      <X />
                    </Button>
                  </span>
                </li>
              ))}
            </ol>
            <DropdownMenu>
              <DropdownMenuTrigger
                render={<Button type="button" variant="outline" size="sm" className="self-start" />}
              >
                <Plus data-icon="inline-start" /> Add a step
              </DropdownMenuTrigger>
              <DropdownMenuContent>
                {(Object.keys(STEP_LABEL) as Step["type"][]).map((t) => (
                  <DropdownMenuItem key={t} onClick={() => add(t)}>
                    {STEP_LABEL[t]}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          </Field>

          <SwitchRow
            label="Only while the server runs"
            help="Skip it when the server is off (unless a step starts it)."
            checked={spec.only_when_running ?? true}
            onChange={(on) => setSpec({ ...spec, only_when_running: on })}
          />

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              disabled={save.isPending || !spec.name.trim() || spec.steps.length === 0}
            >
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
