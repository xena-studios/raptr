// A Minecraft server's worlds: the one it plays (its size, dimensions, a copy of it,
// a reset), how it plays (a style in one click, and the world's settings), and the
// other worlds in its folder to switch to.
import { useQuery } from "@tanstack/react-query";
import {
  ArrowUpRight,
  Download,
  FolderOpen,
  Globe,
  Hammer,
  Heart,
  type LucideIcon,
  Play,
  RotateCcw,
  Skull,
  Sword,
} from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Rows } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/cn";
import { ago, bytes, canStart } from "@/lib/format";
import { Link } from "@/lib/link";
import { useCan, useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { settingFor } from "./config/catalog";
import { PropertyRow, SaveBar, useDraft } from "./config/properties-form";
import { useServerProperties } from "./config/use-config";
import GameWorlds from "./game-worlds";
import { has } from "./tabs";

type World = {
  name: string;
  folders: string[];
  active: boolean;
  size: number;
  last_played: string | null;
};

/** What a world folder is: the Overworld, the Nether or the End. */
function dimension(folder: string): string {
  if (/_nether$|DIM-1$/.test(folder)) return "Nether";
  if (/_the_end$|DIM1$/.test(folder)) return "The End";
  return "Overworld";
}

export default function WorldsTab({ server }: { server: ServerDetails }) {
  return has(server, "worlds") ? (
    <MinecraftWorlds server={server} />
  ) : (
    <GameWorlds server={server} />
  );
}

function MinecraftWorlds({ server }: { server: ServerDetails }) {
  const { raptr, q, refreshServer } = useMachine();
  const can = useCan();
  const id = server.id;
  const worlds = useQuery(q.worlds(id));
  const { confirm } = useConfirm();
  const refresh = [["worlds", id]];
  const swap = useAction({
    run: (world: string) => raptr.call("world_switch", { id, world }),
    done: (r) => r.note,
    refresh: [...refresh, ["config", id]],
  });
  const reset = useAction({
    run: (world: string) => raptr.call("world_reset", { id, world, seed: null, confirm: true }),
    done: (r) => r.note,
    onDone: () => refreshServer(id),
  });
  const copy = useAction({
    run: async (w: World) => {
      const [to] = await pickPath({ folder: true, title: `Save a copy of ${w.name} to…` });
      if (!to) return null;
      return raptr.call("files_export", { id, paths: w.folders, to });
    },
    done: (r) =>
      r ? `Copied to ${r.paths[0]?.replace(/\/[^/]+$/, "") ?? "your computer"}` : undefined,
    failed: "Couldn't copy it",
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
  // The server's live state (the list can be a moment old).
  const running = !canStart(server.state);
  const active = w.worlds.find((x) => x.active);
  const others = w.worlds.filter((x) => !x.active);
  const java = w.edition === "java";

  async function resetWorld(world: World) {
    const sure = await confirm({
      title: `Reset ${world.name}?`,
      description: `The server is backed up first. Then ${world.name} is deleted, and a new world is made at the next start${w.seed ? ` from the seed ${w.seed}` : " from a random seed"}. Everything built in it is gone (it's in the backup).`,
      confirm: "Reset",
      destructive: true,
      typeToConfirm: world.name,
    });
    if (sure) reset.mutate(world.name);
  }

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-8 p-6">
      <section className="overflow-hidden rounded-xl border bg-card">
        <div className="flex flex-wrap items-start gap-4 p-5">
          <span className="grid size-12 shrink-0 place-items-center rounded-lg bg-brand-wash text-brand">
            <Globe className="size-6" />
          </span>
          <div className="min-w-0 flex-1">
            <p className="font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
              {running ? "Playing now" : "Plays at the next start"}
            </p>
            <h2 className="mt-0.5 truncate text-xl font-semibold tracking-tight">{w.active}</h2>
            <p className="mt-1 text-sm text-muted-foreground">
              {active
                ? `${bytes(active.size)} · last saved ${ago(active.last_played)}`
                : "Not made yet: the server makes it when it starts."}
            </p>
            {active && active.folders.length > 0 && (
              <ul className="mt-2 flex flex-wrap gap-1.5">
                {active.folders.map((f) => (
                  <li key={f}>
                    <Badge variant="outline" title={f}>
                      {dimension(f)}
                    </Badge>
                  </li>
                ))}
              </ul>
            )}
          </div>
          {active && (
            <div className="flex flex-wrap items-center gap-1.5">
              <Button
                nativeButton={false}
                variant="outline"
                size="sm"
                render={
                  <Link
                    to="/servers/$id/$tab"
                    params={{ id, tab: "files" }}
                    search={{ dir: active.folders[0] ?? active.name }}
                  />
                }
              >
                <FolderOpen data-icon="inline-start" /> Files
              </Button>
              {canPick && can("files_export") && (
                <Button
                  variant="outline"
                  size="sm"
                  disabled={copy.isPending}
                  onClick={() => copy.mutate(active)}
                  title={running ? "Best with the server stopped, so the copy is whole" : undefined}
                >
                  <Download data-icon="inline-start" /> Save a copy
                </Button>
              )}
              <Button
                variant="outline"
                size="sm"
                className="text-danger-text hover:text-danger-text"
                disabled={running || reset.isPending}
                title={running ? "Stop the server first" : undefined}
                onClick={() => void resetWorld(active)}
              >
                <RotateCcw data-icon="inline-start" /> Reset
              </Button>
            </div>
          )}
        </div>
      </section>

      {java && <PlayStyle server={server} />}

      <WorldSettings server={server} />

      {others.length > 0 && (
        <Section
          title="Other worlds"
          description={
            running
              ? "Stop the server to switch worlds."
              : "In the server's folder. The server plays one at a time."
          }
        >
          <ul className="divide-y rounded-lg border bg-card">
            {others.map((world) => (
              <li key={world.name} className="flex flex-wrap items-center gap-3 px-4 py-3">
                <Globe className="size-4 text-muted-foreground" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{world.name}</span>
                  <span className="block text-xs text-muted-foreground">
                    {bytes(world.size)} · last saved {ago(world.last_played)}
                    {world.folders.length > 1 && ` · ${world.folders.map(dimension).join(", ")}`}
                  </span>
                </span>
                <Button
                  nativeButton={false}
                  variant="ghost"
                  size="sm"
                  render={
                    <Link
                      to="/servers/$id/$tab"
                      params={{ id, tab: "files" }}
                      search={{ dir: world.folders[0] ?? world.name }}
                    />
                  }
                >
                  Files
                </Button>
                <Button
                  variant="ghost"
                  size="sm"
                  className="text-danger-text hover:text-danger-text"
                  disabled={running || reset.isPending}
                  onClick={() => void resetWorld(world)}
                >
                  Reset
                </Button>
                <Button
                  variant="outline"
                  size="sm"
                  disabled={running || swap.isPending}
                  onClick={() => swap.mutate(world.name)}
                >
                  <Play data-icon="inline-start" /> Play this one
                </Button>
              </li>
            ))}
          </ul>
        </Section>
      )}
    </div>
  );
}

const STYLES: {
  id: string;
  name: string;
  icon: LucideIcon;
  line: string;
  values: Record<string, string>;
  /** Whether the settings now are this style (Survival on Easy is still Survival). */
  is: (v: (key: string) => string | undefined) => boolean;
}[] = [
  {
    id: "survival",
    name: "Survival",
    icon: Sword,
    line: "Monsters, hunger, and players can fight.",
    values: { gamemode: "survival", difficulty: "normal", hardcore: "false", pvp: "true" },
    is: (v) =>
      v("gamemode") === "survival" &&
      v("hardcore") !== "true" &&
      v("difficulty") !== "peaceful" &&
      v("pvp") !== "false",
  },
  {
    id: "hardcore",
    name: "Hardcore",
    icon: Skull,
    line: "Hard, one life: the dead become spectators.",
    values: { gamemode: "survival", difficulty: "hard", hardcore: "true", pvp: "true" },
    is: (v) => v("hardcore") === "true",
  },
  {
    id: "peaceful",
    name: "Peaceful",
    icon: Heart,
    line: "Survival with no monsters and no fighting.",
    values: { gamemode: "survival", difficulty: "peaceful", hardcore: "false", pvp: "false" },
    is: (v) =>
      v("gamemode") === "survival" && v("hardcore") !== "true" && v("difficulty") === "peaceful",
  },
  {
    id: "creative",
    name: "Creative",
    icon: Hammer,
    line: "Everyone builds, with every block, and flies.",
    values: {
      gamemode: "creative",
      "force-gamemode": "true",
      difficulty: "peaceful",
      hardcore: "false",
      pvp: "false",
    },
    is: (v) => v("gamemode") === "creative",
  },
];

/** How the world plays, in one click: game mode, difficulty, hardcore and PvP. */
function PlayStyle({ server }: { server: ServerDetails }) {
  const props = useServerProperties(server);
  const values = props.values;
  if (!values) return null;
  const now = STYLES.find((s) => s.is((k) => values.get(k)));
  return (
    <Section
      title="Play style"
      description="Sets the game mode, difficulty, hardcore and PvP together. Fine-tune them below."
    >
      <div
        role="radiogroup"
        aria-label="Play style"
        className="grid grid-cols-2 gap-2 lg:grid-cols-4"
      >
        {STYLES.map((s) => {
          const on = now?.id === s.id;
          const Icon = s.icon;
          return (
            <button
              key={s.id}
              type="button"
              aria-pressed={on}
              disabled={props.saving}
              onClick={() => {
                if (!on) void props.save(s.values, `${s.name} it is`);
              }}
              className={cn(
                "flex items-start gap-3 rounded-lg border bg-card p-3 text-left transition-colors hover:border-brand/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none",
                on && "border-brand bg-brand-wash",
              )}
            >
              <Icon
                className={cn(
                  "mt-0.5 size-4 shrink-0",
                  on ? "text-brand" : "text-muted-foreground",
                )}
              />
              <span className="min-w-0">
                <span className="block text-sm font-medium">{s.name}</span>
                <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                  {s.line}
                </span>
              </span>
            </button>
          );
        })}
      </div>
    </Section>
  );
}

const WORLD_KEYS = [
  "gamemode",
  "force-gamemode",
  "difficulty",
  "hardcore",
  "pvp",
  "allow-cheats",
  "spawn-protection",
  "allow-nether",
  "generate-structures",
  "level-type",
  "level-seed",
];

function WorldSettings({ server }: { server: ServerDetails }) {
  const props = useServerProperties(server);
  const draft = useDraft(props.values);
  const values = props.values;
  if (props.file.isPending) return null;
  const keys = WORLD_KEYS.filter((k) => values?.has(k));
  return (
    <Section
      title="World settings"
      description={
        values
          ? "Used from the next start. The world type and seed only shape worlds made from now on."
          : "The server writes its settings at its first start; they show here after it."
      }
      actions={
        <Link
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: "config" }}
          className="inline-flex items-center gap-0.5 text-xs text-muted-foreground hover:text-foreground"
        >
          Every setting <ArrowUpRight className="size-3" />
        </Link>
      }
    >
      {keys.length > 0 && (
        <Rows>
          {keys.map((k) => (
            <PropertyRow
              key={k}
              server={server}
              setting={settingFor(k, values?.get(k) ?? "")}
              draft={draft}
            />
          ))}
        </Rows>
      )}
      <SaveBar
        draft={draft}
        saving={props.saving}
        onSave={async () => {
          if (await props.save(draft.changes, "World settings saved")) draft.reset();
        }}
      />
    </Section>
  );
}
