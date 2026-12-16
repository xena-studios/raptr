// The optimizer: a few questions about the server, then every change it suggests with
// why, from what it is now to what it'll be. Any change can be left out or given your
// own value before anything is saved.
import { useQueries } from "@tanstack/react-query";
import {
  ArrowLeft,
  ArrowRight,
  ChevronDown,
  ExternalLink,
  Lightbulb,
  RotateCcw,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { Select } from "@/components/form";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { configFile, saveConfig, saveFailed } from "../use-config";
import {
  type Answers,
  defaults,
  describeAnswers,
  plan,
  QUESTION_COUNT,
  type Question,
  questionsFor,
  tips,
} from "./plan";
import { edits, hasPaper, type Row, resolve, same, type Texts } from "./resolve";
import { BY_ID, GROUPS, SETTINGS, TUNING_FILES } from "./settings";
import { guessMachine, saveAnswers } from "./store";

export type Mode = "ask" | "defaults";

export function Optimizer({
  server,
  mode,
  initial,
  onClose,
}: {
  server: ServerDetails;
  mode: Mode | null;
  initial: Partial<Answers> | null;
  onClose: () => void;
}) {
  const machine = useMachine();
  const files = useQueries({
    queries: TUNING_FILES.map((p) => ({
      ...configFile(machine, server.id, p),
      enabled: mode !== null,
    })),
  });
  const texts: Texts = Object.fromEntries(TUNING_FILES.map((p, i) => [p, files[i]?.data]));
  const loaded = files.every((f) => f.isSuccess);

  const [answers, setAnswers] = useState<Partial<Answers>>({});
  const [step, setStep] = useState(0);
  // Each time it opens: the last answers (or good guesses), from the first question.
  useEffect(() => {
    if (!mode) return;
    setAnswers(initial ?? { machine: guessMachine(), farms: "some", mobs: "none" });
    setStep(0);
  }, [mode, initial]);

  const questions = questionsFor(answers);
  const reviewing = mode === "defaults" || step >= questions.length;
  const complete = (a: Partial<Answers>): a is Answers =>
    !!a.kind && !!a.players && !!a.machine && !!a.audience;

  return (
    <Dialog open={mode !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-3xl">
        {mode === "ask" && !reviewing && (
          <Ask
            question={questions[step] as Question}
            index={step}
            total={Math.max(questions.length, QUESTION_COUNT)}
            value={answers[(questions[step] as Question).key]}
            onPick={(v) => {
              const next = { ...answers, [(questions[step] as Question).key]: v };
              setAnswers(next);
              setStep(step + 1);
            }}
            onBack={step > 0 ? () => setStep(step - 1) : undefined}
          />
        )}
        {reviewing && (mode === "defaults" || complete(answers)) && (
          <Review
            server={server}
            texts={texts}
            loaded={loaded}
            answers={mode === "ask" && complete(answers) ? answers : null}
            onBack={mode === "ask" ? () => setStep(questions.length - 1) : undefined}
            onEdit={mode === "ask" ? () => setStep(0) : undefined}
            onDone={(a) => {
              if (a) saveAnswers(server.id, a);
              onClose();
            }}
            onClose={onClose}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

function Ask({
  question,
  index,
  total,
  value,
  onPick,
  onBack,
}: {
  question: Question;
  index: number;
  total: number;
  value: string | undefined;
  onPick: (v: string) => void;
  onBack?: () => void;
}) {
  return (
    <>
      <div className="flex flex-col gap-4 overflow-y-auto p-6">
        <div className="flex items-center gap-1.5" aria-hidden="true">
          {Array.from({ length: total }, (_, i) => (
            <span
              // biome-ignore lint/suspicious/noArrayIndexKey: fixed steps
              key={i}
              className={cn("h-1 flex-1 rounded-full", i <= index ? "bg-brand" : "bg-muted")}
            />
          ))}
        </div>
        <DialogHeader>
          <p className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
            Question {index + 1} of {total}
          </p>
          <DialogTitle className="text-lg">{question.title}</DialogTitle>
          <DialogDescription>{question.help}</DialogDescription>
        </DialogHeader>
        <div className={cn("grid gap-2", question.options.length > 3 && "sm:grid-cols-2")}>
          {question.options.map((o) => {
            const Icon = o.icon;
            const on = value === o.value;
            return (
              <button
                key={o.value}
                type="button"
                aria-pressed={on}
                onClick={() => onPick(o.value)}
                className={cn(
                  "flex items-start gap-3 rounded-lg border bg-card p-3.5 text-left transition-colors hover:border-brand/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                  on && "border-brand bg-brand-wash",
                )}
              >
                <span
                  className={cn(
                    "grid size-8 shrink-0 place-items-center rounded-md bg-sunken",
                    on ? "text-brand" : "text-muted-foreground",
                  )}
                >
                  <Icon className="size-4" />
                </span>
                <span className="min-w-0">
                  <span className="block text-sm font-medium">{o.label}</span>
                  <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                    {o.line}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
      </div>
      <DialogFooter className="m-0 px-6 py-3">
        {onBack && (
          <Button variant="ghost" onClick={onBack} className="mr-auto">
            <ArrowLeft data-icon="inline-start" /> Back
          </Button>
        )}
        {value && (
          <Button variant="outline" onClick={() => onPick(value)}>
            Next <ArrowRight data-icon="inline-end" />
          </Button>
        )}
      </DialogFooter>
    </>
  );
}

const SOURCE_TITLE: Record<string, string> = {
  YouHaveTrouble: "From YouHaveTrouble's minecraft-optimization guide",
  "Paper Chan": "From Paper Chan's optimization guide",
  "both guides": "Both guides agree",
  Raptr: "Raptr",
};

function Review({
  server,
  texts,
  loaded,
  answers,
  onBack,
  onEdit,
  onDone,
  onClose,
}: {
  server: ServerDetails;
  texts: Texts;
  loaded: boolean;
  /** Null: back to the defaults. */
  answers: Answers | null;
  onBack?: () => void;
  onEdit?: () => void;
  onDone: (a: Answers | null) => void;
  onClose: () => void;
}) {
  const machine = useMachine();
  const [values, setValues] = useState<Record<string, string>>({});
  const [off, setOff] = useState<Set<string>>(new Set());
  const [showSame, setShowSame] = useState(false);
  const [saving, setSaving] = useState(false);

  const rows = useMemo(() => {
    if (!loaded) return [];
    if (answers) return resolve(plan(answers, { sim: Number(values.sim) || undefined }), texts);
    // Defaults: only what this server has and has changed.
    const ids = SETTINGS.map((s) => s.id);
    return resolve(
      defaults((id) => BY_ID.get(id)?.initial ?? "", ids),
      texts,
    ).filter((r) => r.where && r.now !== undefined);
  }, [answers, texts, loaded, values.sim]);

  const chosenValue = (r: Row) => values[r.setting.id] ?? r.planned.value;
  const here = rows.filter((r) => r.where);
  const changing = here.filter((r) => !same(r.now, r.planned.value));
  const already = here.filter((r) => same(r.now, r.planned.value));
  const absent = rows.filter((r) => !r.where);
  const chosen = changing.filter((r) => !off.has(r.setting.id) && !same(r.now, chosenValue(r)));
  const paper = hasPaper(texts);
  const missingFiles = [
    ...new Set(absent.flatMap((r) => r.setting.where.map((w) => w.file))),
  ].filter((f) => texts[f]?.text == null);

  async function apply() {
    setSaving(true);
    try {
      for (const e of edits(
        chosen.map((r) => ({ row: r, value: chosenValue(r) })),
        texts,
      )) {
        try {
          await saveConfig(machine, server, e.file, e.before, e.text);
        } catch (err) {
          saveFailed(machine, server, e.file, err);
          return;
        }
      }
      const running = server.state === "running" || server.state === "starting";
      toast.success(
        answers ? "Tuned" : "Back to the defaults",
        `${chosen.length} ${chosen.length === 1 ? "setting" : "settings"} changed${running ? ". Restart the server to use them" : ""}.`,
      );
      onDone(answers);
    } finally {
      setSaving(false);
    }
  }

  return (
    <>
      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto p-6">
        <DialogHeader>
          <DialogTitle className="text-lg">
            {answers ? "Here's the plan" : "Back to the defaults"}
          </DialogTitle>
          <DialogDescription>
            {answers ? (
              <>
                For {describeAnswers(answers).toLowerCase()}.{" "}
                {onEdit && (
                  <button
                    type="button"
                    className="underline underline-offset-2 hover:text-foreground"
                    onClick={onEdit}
                  >
                    Change the answers
                  </button>
                )}
              </>
            ) : (
              "Every setting the optimizer changes, as Minecraft, Spigot and Paper ship it."
            )}
          </DialogDescription>
        </DialogHeader>

        {!loaded ? (
          <p className="py-10 text-center text-sm text-muted-foreground">
            Reading the server's config…
          </p>
        ) : (
          <>
            {!paper && (
              <p className="rounded-lg border border-warn/40 bg-warn-wash px-3 py-2 text-xs text-pretty">
                This server doesn't run Paper, so only server.properties can be tuned. Paper has
                most of these settings and runs the same worlds much faster.
              </p>
            )}
            {changing.length === 0 ? (
              <p className="rounded-lg border border-dashed px-4 py-8 text-center text-sm text-muted-foreground">
                Everything is already set this way.
              </p>
            ) : (
              GROUPS.map((g) => {
                const mine = changing.filter((r) => r.setting.group === g.id);
                if (!mine.length) return null;
                return (
                  <section key={g.id}>
                    <h3 className="mb-1.5 font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
                      {g.title}
                    </h3>
                    <ul className="divide-y rounded-lg border bg-card">
                      {mine.map((r) => (
                        <ChangeRow
                          key={r.setting.id}
                          row={r}
                          value={chosenValue(r)}
                          on={!off.has(r.setting.id)}
                          edited={
                            values[r.setting.id] !== undefined &&
                            !same(values[r.setting.id], r.planned.value)
                          }
                          onToggle={(on) =>
                            setOff((s) => {
                              const n = new Set(s);
                              if (on) n.delete(r.setting.id);
                              else n.add(r.setting.id);
                              return n;
                            })
                          }
                          onValue={(v) => setValues((x) => ({ ...x, [r.setting.id]: v }))}
                          onReset={() =>
                            setValues((x) => {
                              const { [r.setting.id]: _, ...rest } = x;
                              return rest;
                            })
                          }
                        />
                      ))}
                    </ul>
                  </section>
                );
              })
            )}

            {already.length > 0 && (
              <section>
                <button
                  type="button"
                  className="flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground"
                  onClick={() => setShowSame(!showSame)}
                  aria-expanded={showSame}
                >
                  <ChevronDown
                    className={cn("size-3 transition-transform", showSame && "rotate-180")}
                  />
                  {already.length} {already.length === 1 ? "setting is" : "settings are"} already
                  right
                </button>
                {showSame && (
                  <ul className="mt-1.5 grid gap-x-6 gap-y-1 text-xs text-muted-foreground sm:grid-cols-2">
                    {already.map((r) => (
                      <li key={r.setting.id} className="flex justify-between gap-3">
                        <span className="truncate">{r.setting.label}</span>
                        <span className="font-mono">{shown(r, r.planned.value)}</span>
                      </li>
                    ))}
                  </ul>
                )}
              </section>
            )}

            {absent.length > 0 && (
              <p className="text-xs text-pretty text-muted-foreground">
                {absent.length} {absent.length === 1 ? "setting isn't" : "settings aren't"} on this
                server
                {missingFiles.length > 0 && ` (no ${missingFiles.join(", ")})`}, so{" "}
                {absent.length === 1 ? "it's" : "they're"} left out
                {missingFiles.includes("pufferfish.yml")
                  ? "; Pufferfish and Purpur have the rest"
                  : ""}
                .
              </p>
            )}

            {answers && <Tips answers={answers} paper={paper} />}
          </>
        )}
      </div>
      <DialogFooter className="m-0 px-6 py-3">
        {onBack ? (
          <Button variant="ghost" onClick={onBack} className="mr-auto">
            <ArrowLeft data-icon="inline-start" /> Back
          </Button>
        ) : (
          <Button variant="ghost" onClick={onClose} className="mr-auto">
            Cancel
          </Button>
        )}
        <span className="hidden self-center text-xs text-muted-foreground sm:block">
          Every file is changed in place; comments stay.
        </span>
        <Button onClick={() => void apply()} disabled={saving || !loaded || chosen.length === 0}>
          {saving
            ? "Saving…"
            : chosen.length
              ? `Apply ${chosen.length} ${chosen.length === 1 ? "change" : "changes"}`
              : "Nothing to change"}
        </Button>
      </DialogFooter>
    </>
  );
}

/** A value as people read it. */
function shown(r: Row, v: string | undefined): string {
  if (v === undefined) return "not set";
  const k = r.setting.kind;
  if (k.type === "bool") return v === "true" ? "on" : "off";
  if (k.type === "choice") return k.options.find(([x]) => x === v)?.[1] ?? v;
  if (k.type === "despawn") return v === "default" ? "128 (vanilla)" : `${v} blocks`;
  if (k.unit && v !== "default" && v !== "-1") return `${v} ${k.unit}`;
  if (v === "-1") return "no limit";
  return v;
}

function ChangeRow({
  row,
  value,
  on,
  edited,
  onToggle,
  onValue,
  onReset,
}: {
  row: Row;
  value: string;
  on: boolean;
  edited: boolean;
  onToggle: (on: boolean) => void;
  onValue: (v: string) => void;
  onReset: () => void;
}) {
  const s = row.setting;
  const id = `tune-${s.id}`;
  return (
    <li className={cn("flex gap-3 px-3 py-2.5", !on && "opacity-55")}>
      <Checkbox
        checked={on}
        onCheckedChange={(v) => onToggle(Boolean(v))}
        aria-label={`Change ${s.label}`}
        className="mt-0.5"
      />
      <div className="min-w-0 flex-1">
        <label htmlFor={id} className="block text-sm font-medium">
          {s.label}
        </label>
        <p className="mt-0.5 text-xs text-pretty text-muted-foreground">
          {row.planned.why}{" "}
          <span
            className="whitespace-nowrap text-muted-foreground/90"
            title={SOURCE_TITLE[row.planned.source]}
          >
            · {row.planned.source}
          </span>
        </p>
        <p className="mt-1 font-mono text-[0.6875rem] text-muted-foreground">
          {row.where?.file} · {row.where?.path}
        </p>
      </div>
      <div className="flex shrink-0 flex-col items-end gap-1">
        <span className="font-mono text-[0.6875rem] text-muted-foreground line-through decoration-muted-foreground/50">
          {shown(row, row.now)}
        </span>
        <div className="flex items-center gap-1">
          {edited && (
            <button
              type="button"
              onClick={onReset}
              className="text-muted-foreground hover:text-foreground"
              aria-label="Use the suggested value"
              title={`Use the suggested value (${shown(row, row.planned.value)})`}
            >
              <RotateCcw className="size-3" />
            </button>
          )}
          <ValueInput id={id} row={row} value={value} disabled={!on} onChange={onValue} />
        </div>
        {edited && <Badge variant="outline">yours</Badge>}
      </div>
    </li>
  );
}

function ValueInput({
  id,
  row,
  value,
  disabled,
  onChange,
}: {
  id: string;
  row: Row;
  value: string;
  disabled: boolean;
  onChange: (v: string) => void;
}) {
  const k = row.setting.kind;
  if (k.type === "bool")
    return (
      <span className="flex items-center gap-2 text-xs">
        {value === "true" ? "On" : "Off"}
        <Switch
          id={id}
          checked={value === "true"}
          disabled={disabled}
          onCheckedChange={(v) => onChange(v ? "true" : "false")}
        />
      </span>
    );
  if (k.type === "choice")
    return (
      <Select
        id={id}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
        className="w-52"
      >
        {k.options.map(([v, label]) => (
          <option key={v} value={v}>
            {label}
          </option>
        ))}
      </Select>
    );
  const unit = k.type === "despawn" ? "blocks" : k.unit;
  return (
    <div className="relative">
      <Input
        id={id}
        value={value}
        disabled={disabled}
        inputMode="decimal"
        onChange={(e) => onChange(e.target.value.trim())}
        className={cn("h-8 w-32 text-right font-mono text-sm tabular-nums", unit && "pr-[4.5rem]")}
        aria-invalid={k.type === "number" && value !== "" && Number.isNaN(Number(value))}
      />
      {unit && (
        <span className="pointer-events-none absolute inset-y-0 right-2 flex items-center text-[0.6875rem] text-muted-foreground">
          {unit}
        </span>
      )}
    </div>
  );
}

function Tips({ answers, paper }: { answers: Answers; paper: boolean }) {
  return (
    <section className="rounded-lg border bg-sunken/50 p-4">
      <h3 className="mb-2 flex items-center gap-1.5 text-sm font-medium">
        <Lightbulb className="size-4 text-brand" /> Also worth doing
      </h3>
      <ul className="grid gap-3 sm:grid-cols-2">
        {tips(answers, paper).map((t) => (
          <li key={t.title} className="text-xs text-pretty">
            <span className="block font-medium text-foreground">{t.title}</span>
            <span className="mt-0.5 block text-muted-foreground">{t.body}</span>
            {t.link && (
              <a
                href={t.link.href}
                target="_blank"
                rel="noreferrer"
                className="mt-1 inline-flex items-center gap-0.5 text-brand-strong hover:underline"
              >
                {t.link.label} <ExternalLink className="size-3" />
              </a>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
