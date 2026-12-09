// Which automatic backups to keep, somewhere: a preset or your own numbers, said in
// words. For this computer it also sets how often automatic backups happen.
import { useEffect, useState } from "react";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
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
import {
  presetOf,
  RETENTION_PRESETS,
  type Retention,
  reachWords,
  retentionWords,
} from "@/lib/backups";
import { cn } from "@/lib/cn";

const EVERY = [1, 2, 3, 6, 12, 24];

export interface KeepChoice {
  keep: Retention;
  /** Only for this computer: hours between automatic backups (null: off). */
  everyHours?: number | null;
}

export function KeepDialog({
  open,
  title,
  description,
  value,
  everyHours,
  schedule,
  onClose,
  onSave,
}: {
  open: boolean;
  title: string;
  description: string;
  value: Retention;
  everyHours: number | null;
  /** Show the automatic backups switch and interval (this computer). */
  schedule?: boolean;
  onClose: () => void;
  onSave: (c: KeepChoice) => void;
}) {
  const [keep, setKeep] = useState(value);
  const [custom, setCustom] = useState(false);
  const [auto, setAuto] = useState(everyHours != null);
  const [every, setEvery] = useState(everyHours ?? 6);
  useEffect(() => {
    if (!open) return;
    setKeep(value);
    setCustom(presetOf(value) === "custom");
    setAuto(everyHours != null);
    setEvery(everyHours ?? 6);
  }, [open, value, everyHours]);

  const chosen = custom ? "custom" : presetOf(keep);
  const num = (key: keyof Retention, label: string, unit: string, min = 0) => (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      <span aria-hidden="true">{label}</span>
      <span className="relative">
        <Input
          type="number"
          min={min}
          max={999}
          value={keep[key]}
          onChange={(e) =>
            setKeep({ ...keep, [key]: Math.max(min, Number.parseInt(e.target.value, 10) || 0) })
          }
          className="pr-14 tabular-nums"
          aria-label={label}
        />
        <span className="pointer-events-none absolute inset-y-0 right-2.5 flex items-center">
          {unit}
        </span>
      </span>
    </div>
  );

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-lg">
        <div className="flex flex-col gap-5 overflow-y-auto p-6">
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription>{description}</DialogDescription>
          </DialogHeader>

          {schedule && (
            <div className="rounded-lg border bg-card p-3">
              <div className="flex items-center justify-between gap-4 text-sm font-medium">
                <span id="keep-auto">Back up automatically</span>
                <Switch checked={auto} onCheckedChange={setAuto} aria-labelledby="keep-auto" />
              </div>
              {auto && (
                <div className="mt-3 flex items-center justify-between gap-4 text-sm">
                  <span className="text-muted-foreground" aria-hidden="true">
                    Every
                  </span>
                  <Select
                    className="w-40"
                    value={every}
                    onChange={(e) => setEvery(Number(e.target.value))}
                    aria-label="Hours between backups"
                  >
                    {EVERY.map((h) => (
                      <option key={h} value={h}>
                        {h === 1 ? "hour" : h === 24 ? "day" : `${h} hours`}
                      </option>
                    ))}
                  </Select>
                </div>
              )}
            </div>
          )}

          <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 text-sm font-medium">Keep</legend>
            {RETENTION_PRESETS.map((p) => (
              <button
                key={p.id}
                type="button"
                aria-pressed={chosen === p.id}
                onClick={() => {
                  setKeep(p.keep);
                  setCustom(false);
                }}
                className={cn(
                  "rounded-lg border bg-card px-3 py-2.5 text-left transition-colors hover:border-brand/50",
                  chosen === p.id && "border-brand bg-brand-wash",
                )}
              >
                <span className="block text-sm font-medium">{p.label}</span>
                <span className="block text-xs text-muted-foreground">{p.line}</span>
              </button>
            ))}
            <button
              type="button"
              aria-pressed={chosen === "custom"}
              onClick={() => setCustom(true)}
              className={cn(
                "rounded-lg border bg-card px-3 py-2.5 text-left transition-colors hover:border-brand/50",
                chosen === "custom" && "border-brand bg-brand-wash",
              )}
            >
              <span className="block text-sm font-medium">Your own</span>
              <span className="block text-xs text-muted-foreground">Choose each number.</span>
            </button>
            {chosen === "custom" && (
              <div className="grid grid-cols-2 gap-3 pt-1 sm:grid-cols-4">
                {num("last", "Newest", "", 1)}
                {num("daily", "Daily for", "days")}
                {num("weekly", "Weekly for", "weeks")}
                {num("monthly", "Monthly for", "months")}
              </div>
            )}
          </fieldset>

          <p className="rounded-lg bg-sunken/60 px-3 py-2 text-xs text-pretty text-muted-foreground">
            {retentionWords(keep)} That's{" "}
            {reachWords(keep, schedule ? (auto ? every : null) : everyHours)}. Older automatic
            backups are deleted; ones you make yourself are kept until you delete them.
          </p>
        </div>
        <DialogFooter className="m-0 px-6 py-3">
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button
            onClick={() => {
              onSave({ keep, ...(schedule ? { everyHours: auto ? every : null } : {}) });
              onClose();
            }}
          >
            Save
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
