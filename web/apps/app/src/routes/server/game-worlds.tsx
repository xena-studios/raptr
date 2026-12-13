// Another game's worlds (Valheim, Terraria, Factorio…): which one it plays, the others
// in its folder to switch to, a new one, and deleting one to the trash.
import { useQuery } from "@tanstack/react-query";
import { Globe, Plus, Trash2 } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { ago, bytes } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

export default function GameWorlds({ server }: { server: ServerDetails }) {
  const { raptr } = useMachine();
  const { confirm } = useConfirm();
  const [name, setName] = useState("");
  const stopped = server.state === "stopped" || server.state === "crashed";
  const list = useQuery({
    queryKey: ["game-worlds", server.id],
    queryFn: () => raptr.call("game_worlds_list", { id: server.id }),
  });
  const refresh = [
    ["game-worlds", server.id],
    ["server", server.id],
  ];
  const switchTo = useAction({
    run: (world: string) => raptr.call("game_world_switch", { id: server.id, name: world }),
    done: (r) => r.message,
    failed: "Couldn't switch worlds",
    refresh,
  });
  const remove = useAction({
    run: (world: string) =>
      raptr.call("game_world_delete", { id: server.id, name: world, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't delete it",
    refresh,
  });

  function make(e: FormEvent) {
    e.preventDefault();
    if (name.trim()) switchTo.mutate(name.trim(), { onSuccess: () => setName("") });
  }

  if (list.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (list.isError)
    return (
      <div className="p-6">
        <Failed error={list.error} retry={() => void list.refetch()} />
      </div>
    );
  const { worlds, active, setting } = list.data;
  const made = worlds.some((w) => w.active);

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-10 p-6">
      <Section
        title="Worlds"
        description={`It plays ${active}${made ? "" : ", which it makes at its next start"}. Switching sets ${setting} and is used from the next start.`}
      >
        {worlds.length === 0 ? (
          <Empty icon={Globe} title="No worlds yet">
            The server makes {active} when it first starts.
          </Empty>
        ) : (
          <ul className="divide-y rounded-lg border bg-card">
            {worlds.map((w) => (
              <li key={w.name} className="flex items-center gap-3 px-3 py-2.5">
                <Globe className="size-4 shrink-0 text-muted-foreground" />
                <span className="min-w-0 flex-1">
                  <span className="flex items-center gap-2 text-sm font-medium">
                    {w.name}
                    {w.active && <Badge variant="ok">Playing</Badge>}
                  </span>
                  <span className="block text-xs text-muted-foreground tabular-nums">
                    {bytes(w.size)}
                    {w.modified ? ` · saved ${ago(w.modified)}` : ""}
                  </span>
                </span>
                {!w.active && (
                  <Button
                    size="sm"
                    variant="outline"
                    disabled={switchTo.isPending}
                    onClick={() => switchTo.mutate(w.name)}
                  >
                    Play this
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="ghost"
                  aria-label={`Delete ${w.name}`}
                  title={stopped ? undefined : "Stop the server first."}
                  disabled={!stopped || remove.isPending}
                  onClick={async () => {
                    const ok = await confirm({
                      title: `Delete the world ${w.name}?`,
                      description:
                        "Its files go to the server's trash, where they stay for 7 days.",
                      confirm: "Delete",
                    });
                    if (ok) remove.mutate(w.name);
                  }}
                >
                  <Trash2 />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section title="A new world" description="It's made the next time the server starts.">
        <form onSubmit={make} className="flex gap-2">
          <Input
            aria-label="New world's name"
            placeholder="Name"
            maxLength={64}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
          <Button type="submit" disabled={!name.trim() || switchTo.isPending}>
            <Plus data-icon="inline-start" /> Make it
          </Button>
        </form>
      </Section>
    </div>
  );
}
