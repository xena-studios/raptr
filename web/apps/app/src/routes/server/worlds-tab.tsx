// A Minecraft server's worlds: which one it plays, switching, resetting, and the seed.
import { useQuery } from "@tanstack/react-query";
import { Globe, RotateCcw } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ago, bytes } from "@/lib/format";
import { q, refreshServer } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

export default function WorldsTab({ server }: { server: ServerDetails }) {
  const id = server.id;
  const worlds = useQuery(q.worlds(id));
  const { confirm } = useConfirm();
  const [seed, setSeed] = useState<string | null>(null);
  const refresh = [["worlds", id]];
  const swap = useAction({
    run: (world: string) => raptr.call("world_switch", { id, world }),
    done: (r) => r.note,
    refresh,
  });
  const reset = useAction({
    run: (v: { world: string; seed: string }) =>
      raptr.call("world_reset", { id, world: v.world, seed: v.seed || null, confirm: true }),
    done: (r) => r.note,
    onDone: () => refreshServer(id),
  });
  const setSeedNow = useAction({
    run: (s: string) => raptr.call("world_seed", { id, seed: s }),
    done: (r) => r.note,
    refresh,
    onDone: () => setSeed(null),
  });

  if (worlds.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (worlds.isError)
    return (
      <div className="p-6">
        <Failed error={worlds.error} retry={() => void worlds.refetch()} />
      </div>
    );
  const w = worlds.data;
  const running = w.running;

  return (
    <div className="mx-auto flex max-w-4xl flex-col gap-8 p-6">
      <Section
        title="Worlds"
        description={
          running
            ? "Stop the server to switch or reset worlds."
            : "The server plays the active world."
        }
      >
        <ul className="divide-y rounded-lg border bg-card">
          {w.worlds.map((world) => (
            <li key={world.name} className="flex items-center gap-3 px-4 py-3">
              <Globe className="size-4 text-muted-foreground" />
              <span className="min-w-0 flex-1">
                <span className="flex items-center gap-2 text-sm font-medium">
                  {world.name} {world.active && <Badge>active</Badge>}
                </span>
                <span className="block text-xs text-muted-foreground">
                  {bytes(world.size)} · played {ago(world.last_played)}
                  {world.folders.length > 1 && ` · ${world.folders.length} dimensions`}
                </span>
              </span>
              {!world.active && (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={running}
                  onClick={() => swap.mutate(world.name)}
                >
                  Play this one
                </Button>
              )}
              <Button
                variant="destructive"
                size="sm"
                disabled={running || reset.isPending}
                onClick={async () => {
                  const sure = await confirm({
                    title: `Reset ${world.name}?`,
                    description: `The server is backed up, then ${world.name} is deleted and a new world is made at the next start${w.seed ? ` from the seed ${w.seed}` : " from a random seed"}. Everything built in it is gone.`,
                    confirm: "Reset",
                    destructive: true,
                    typeToConfirm: world.name,
                  });
                  if (sure) reset.mutate({ world: world.name, seed: w.seed });
                }}
              >
                <RotateCcw data-icon="inline-start" /> Reset
              </Button>
            </li>
          ))}
        </ul>
      </Section>
      <Section
        title="Seed"
        description="Used for worlds made from now on. Existing worlds don't change."
      >
        <Field label="Seed" htmlFor="seed" help="Empty for a random seed.">
          <form
            className="flex gap-2"
            onSubmit={(e) => {
              e.preventDefault();
              setSeedNow.mutate((seed ?? w.seed).trim());
            }}
          >
            <Input
              id="seed"
              value={seed ?? w.seed}
              onChange={(e) => setSeed(e.target.value)}
              className="font-mono"
            />
            <Button type="submit" variant="outline" disabled={seed === null || seed === w.seed}>
              Save
            </Button>
          </form>
        </Field>
      </Section>
    </div>
  );
}
