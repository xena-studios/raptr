// What a schedule does, in order: each step with its own controls, moved up and down,
// and a picker to add more (warn players, say something, wait, back up, restart…).
import { ArrowDown, ArrowUp, Plus, X } from "lucide-react";
import { useState } from "react";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { cn } from "@/lib/cn";
import {
  duration,
  insertAt,
  newStep,
  STEP_ORDER,
  STEPS,
  type Step,
  type StepKey,
  stepKey,
} from "./model";

export function StepsEditor({
  steps,
  onChange,
  canAnnounce,
  countsPlayers,
}: {
  steps: Step[];
  onChange: (s: Step[]) => void;
  canAnnounce: boolean;
  countsPlayers: boolean;
}) {
  const set = (i: number, step: Step) => onChange(steps.map((s, j) => (j === i ? step : s)));
  const move = (i: number, by: number) => {
    const next = [...steps];
    const [s] = next.splice(i, 1);
    if (s) next.splice(i + by, 0, s);
    onChange(next);
  };
  const add = (key: StepKey) => {
    const step = newStep(key, steps);
    const at = insertAt(steps, step);
    onChange([...steps.slice(0, at), step, ...steps.slice(at)]);
  };
  const takes = duration(steps);

  return (
    <div className="flex flex-col gap-2">
      {steps.length === 0 ? (
        <p className="rounded-lg border border-dashed px-3 py-4 text-center text-sm text-muted-foreground">
          No steps yet. Add what it should do.
        </p>
      ) : (
        <ol className="relative flex flex-col gap-1.5">
          {steps.map((step, i) => {
            const key = stepKey(step);
            const info = STEPS[key];
            return (
              <li
                // biome-ignore lint/suspicious/noArrayIndexKey: steps have no ids; order is the identity
                key={i}
                className="flex flex-wrap items-center gap-2 rounded-lg border bg-card px-2.5 py-2"
              >
                <span className="grid size-6 shrink-0 place-items-center rounded-md bg-muted font-mono text-[0.65rem] text-muted-foreground">
                  {i + 1}
                </span>
                <info.icon className="size-4 shrink-0 text-muted-foreground" />
                <span className="w-36 shrink-0 text-sm font-medium">{info.label}</span>
                <span className="flex min-w-40 flex-1 items-center gap-2">
                  <Controls step={step} keyOf={key} onChange={(s) => set(i, s)} />
                </span>
                <span className="ml-auto flex shrink-0">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Move step ${i + 1} up`}
                    disabled={i === 0}
                    onClick={() => move(i, -1)}
                  >
                    <ArrowUp />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Move step ${i + 1} down`}
                    disabled={i === steps.length - 1}
                    onClick={() => move(i, 1)}
                  >
                    <ArrowDown />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-xs"
                    aria-label={`Remove step ${i + 1}`}
                    onClick={() => onChange(steps.filter((_, j) => j !== i))}
                  >
                    <X />
                  </Button>
                </span>
              </li>
            );
          })}
        </ol>
      )}
      <div className="flex items-center justify-between gap-2">
        <AddStep onAdd={add} canAnnounce={canAnnounce} countsPlayers={countsPlayers} />
        {takes && <span className="text-xs text-muted-foreground">Takes {takes}</span>}
      </div>
    </div>
  );
}

function Controls({
  step,
  keyOf,
  onChange,
}: {
  step: Step;
  keyOf: StepKey;
  onChange: (s: Step) => void;
}) {
  if (step.type === "command" && keyOf === "say")
    return (
      <Input
        aria-label="Message"
        value={step.text.replace(/^say\s?/i, "")}
        onChange={(e) => onChange({ type: "command", text: `say ${e.target.value}` })}
        placeholder="Thanks for playing!"
        className="h-7 text-xs"
      />
    );
  if (step.type === "command")
    return (
      <Input
        aria-label="Command"
        value={step.text}
        onChange={(e) => onChange({ type: "command", text: e.target.value })}
        placeholder="weather clear"
        className="h-7 font-mono text-xs"
        spellCheck={false}
        autoCapitalize="off"
      />
    );
  if (step.type === "wait") return <WaitControl step={step} onChange={onChange} />;
  if (step.type === "warn")
    return (
      <>
        <Select
          aria-label="Warn how long before"
          value={step.minutes}
          onChange={(e) => onChange({ ...step, minutes: Number(e.target.value) })}
          className="h-7 w-28 shrink-0"
        >
          {[1, 2, 3, 5, 10, 15, 30, 60].map((m) => (
            <option key={m} value={m}>
              {m} min
            </option>
          ))}
        </Select>
        <Input
          aria-label="What's coming"
          value={step.about}
          onChange={(e) => onChange({ ...step, about: e.target.value })}
          placeholder="The server restarts"
          className="h-7 text-xs"
          title={`Players see "${step.about} in ${step.minutes} minutes."`}
        />
      </>
    );
  if (step.type === "wait_for_empty")
    return (
      <Select
        aria-label="Wait at most"
        value={step.max_minutes}
        onChange={(e) => onChange({ type: "wait_for_empty", max_minutes: Number(e.target.value) })}
        className="h-7 w-40"
      >
        {[5, 10, 15, 30, 60, 120, 240, 480].map((m) => (
          <option key={m} value={m}>
            at most {m < 60 ? `${m} min` : `${m / 60} h`}
          </option>
        ))}
      </Select>
    );
  return <span className="text-xs text-muted-foreground">{STEPS[keyOf].hint}</span>;
}

function WaitControl({
  step,
  onChange,
}: {
  step: Extract<Step, { type: "wait" }>;
  onChange: (s: Step) => void;
}) {
  const unit = step.seconds % 3600 === 0 ? 3600 : step.seconds % 60 === 0 ? 60 : 1;
  const amount = step.seconds / unit;
  return (
    <>
      <Input
        type="number"
        aria-label="How long"
        min={1}
        value={amount}
        onChange={(e) =>
          onChange({ type: "wait", seconds: Math.max(1, Number(e.target.value) || 1) * unit })
        }
        className="h-7 w-20"
      />
      <Select
        aria-label="Unit"
        value={unit}
        onChange={(e) => onChange({ type: "wait", seconds: amount * Number(e.target.value) })}
        className="h-7 w-28"
      >
        <option value={1}>seconds</option>
        <option value={60}>minutes</option>
        <option value={3600}>hours</option>
      </Select>
    </>
  );
}

function AddStep({
  onAdd,
  canAnnounce,
  countsPlayers,
}: {
  onAdd: (k: StepKey) => void;
  canAnnounce: boolean;
  countsPlayers: boolean;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger render={<Button type="button" variant="outline" size="sm" />}>
        <Plus data-icon="inline-start" /> Add a step
      </PopoverTrigger>
      <PopoverContent align="start" className="w-[26rem] p-1.5">
        <div className="grid grid-cols-2 gap-1">
          {STEP_ORDER.map((k) => {
            const info = STEPS[k];
            const off =
              (info.needs === "announce" && !canAnnounce) ||
              (info.needs === "players" && !countsPlayers);
            return (
              <button
                key={k}
                type="button"
                disabled={off}
                title={
                  off
                    ? info.needs === "announce"
                      ? "This game can't send messages to players."
                      : "Raptr can't count this game's players."
                    : undefined
                }
                onClick={() => {
                  onAdd(k);
                  setOpen(false);
                }}
                className={cn(
                  "flex items-start gap-2.5 rounded-md p-2 text-left hover:bg-muted disabled:opacity-40 disabled:hover:bg-transparent",
                )}
              >
                <info.icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                <span className="flex flex-col">
                  <span className="text-sm font-medium">{info.label}</span>
                  <span className="text-xs text-muted-foreground">{info.hint}</span>
                </span>
              </button>
            );
          })}
        </div>
      </PopoverContent>
    </Popover>
  );
}
