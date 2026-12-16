// Making or changing a schedule, as a sentence in three parts: when it runs, what it
// does, and only if.
import { type FormEvent, type ReactNode, useState } from "react";
import { Select, SwitchRow } from "@/components/form";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { useMachine } from "@/lib/machine";
import { useAction } from "@/lib/use-action";
import { isEvent, type Kit, type Spec } from "./model";
import { StepsEditor } from "./steps-editor";
import { WhenEditor } from "./when-editor";

export function Editor({
  server,
  initial,
  kit,
  onClose,
}: {
  server: string;
  initial: Spec;
  kit: Kit | undefined;
  onClose: () => void;
}) {
  const { raptr } = useMachine();
  const [spec, setSpec] = useState<Spec>(() => structuredClone(initial));
  const canAnnounce = kit?.can_announce ?? false;
  const countsPlayers = kit?.counts_players ?? false;
  const event = isEvent(spec.when);
  const save = useAction({
    run: () =>
      raptr.call("schedule_save", {
        id: server,
        schedule: {
          ...spec,
          id: spec.id ?? null,
          name: spec.name.trim(),
          // Something happening sets these off, whether or not the server is up then.
          only_when_running: event ? false : spec.only_when_running,
        },
      }),
    done: (r) => `Saved ${r.name}`,
    failed: "Couldn't save it",
    refresh: [["schedules", server]],
    onDone: onClose,
  });

  function submit(e: FormEvent) {
    e.preventDefault();
    save.mutate();
  }

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-2xl">
        <form onSubmit={submit} className="flex flex-col gap-6">
          <DialogHeader>
            <DialogTitle>{initial.id ? `Change ${initial.name}` : "New schedule"}</DialogTitle>
          </DialogHeader>

          <Input
            aria-label="Name"
            value={spec.name}
            onChange={(e) => setSpec({ ...spec, name: e.target.value })}
            placeholder="Name it: Nightly restart"
            maxLength={60}
            required
            className="h-10 text-base font-medium"
          />

          <Part n={1} title="When">
            <WhenEditor
              server={server}
              value={spec.when}
              onChange={(when) => setSpec({ ...spec, when })}
              countsPlayers={countsPlayers}
            />
          </Part>

          <Part n={2} title="Do this">
            <StepsEditor
              steps={spec.steps}
              onChange={(steps) => setSpec({ ...spec, steps })}
              canAnnounce={canAnnounce}
              countsPlayers={countsPlayers}
            />
          </Part>

          {(countsPlayers || !event) && (
            <Part n={3} title="Only if">
              <div className="flex flex-col gap-3 rounded-lg border bg-card p-3">
                {countsPlayers && (
                  <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                    <span>
                      Players
                      <span className="block text-xs text-muted-foreground">
                        Skip the run unless this is true when it's due.
                      </span>
                    </span>
                    <Select
                      aria-label="Players"
                      value={spec.players ?? "any"}
                      onChange={(e) =>
                        setSpec({ ...spec, players: e.target.value as Spec["players"] })
                      }
                      className="w-52"
                    >
                      <option value="any">Whoever's on</option>
                      <option value="none">Nobody's on</option>
                      <option value="some">Someone's on</option>
                    </Select>
                  </div>
                )}
                {!event && (
                  <SwitchRow
                    label="The server is running"
                    help="Skip it while the server is off, unless a step starts it."
                    checked={spec.only_when_running ?? true}
                    onChange={(on) => setSpec({ ...spec, only_when_running: on })}
                  />
                )}
              </div>
            </Part>
          )}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button
              type="submit"
              disabled={save.isPending || !spec.name.trim() || spec.steps.length === 0}
            >
              {save.isPending ? "Saving…" : "Save"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Part({ n, title, children }: { n: number; title: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-2.5">
      <legend className="mb-2.5 flex items-center gap-2 font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        <span className="grid size-5 place-items-center rounded-full bg-brand-wash text-[0.6875rem] text-brand">
          {n}
        </span>
        {title}
      </legend>
      {children}
    </fieldset>
  );
}
