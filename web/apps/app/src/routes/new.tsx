// New server: pick what to run (a game, an app, a preset or an imported egg), then
// configure it; start from a Modrinth modpack; or bring a server or an egg you already
// have.

import type { EggsSearchResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useNavigate as useRouterNavigate, useSearch } from "@tanstack/react-router";
import { FolderInput, Layers, Package, Plus, Search, Server, Sparkles } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { Empty, Failed, Loading } from "@/components/empty";
import { openAddMachine } from "@/components/machines";
import { ScreenHeader } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { useNavigate } from "@/lib/link";
import { LOCAL, MachineProvider, useMachine } from "@/lib/machine";
import { thisComputer, useRemoteMachines } from "@/lib/machine-list";
import { webBuild } from "@/lib/raptr";
import { FromBlueprintDialog } from "./new/blueprint";
import { Configure } from "./new/configure";
import { ImportPanel } from "./new/import";
import { ModpackPanel } from "./new/modpack";

export type Entry = EggsSearchResult["entries"][number];
export type Preset = EggsSearchResult["presets"][number];

const CATEGORIES = [
  { id: null, label: "All" },
  { id: "minecraft", label: "Minecraft" },
  { id: "games", label: "Games" },
  { id: "voice", label: "Voice" },
  { id: "apps", label: "Apps" },
  { id: "other", label: "Other" },
  { id: "imported", label: "Imported" },
] as const;

/** Machines the person may add servers to: their own, and Cloud machines where they're an
 *  owner or admin (adding a server is an admin's job). */
function useAddableMachines() {
  return useRemoteMachines().filter(
    (m) => !m.cloud || m.cloud.role === "owner" || m.cloud.role === "admin",
  );
}

export function NewServer() {
  const { machine: asked } = useSearch({ from: "/new" });
  const remotes = useAddableMachines();
  // The web app has no engine of its own: a new server goes on one of its machines.
  const machine = asked ?? (webBuild ? remotes[0]?.id : undefined) ?? LOCAL;
  if (webBuild && machine === LOCAL) return <NeedsMachine />;
  return (
    <MachineProvider id={machine}>
      <NewServerOn />
    </MachineProvider>
  );
}

/** The web app with no machines yet: a server needs somewhere to run first. */
function NeedsMachine() {
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader title="New server">
        Servers run on the machines linked to your account.
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full flex-col px-4 pt-6 pb-12 sm:px-6">
          <Empty
            icon={Server}
            title="Add a machine first"
            action={
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button onClick={() => openAddMachine("code")}>
                  <Plus data-icon="inline-start" /> Add a machine
                </Button>
                <a
                  href="https://raptr.dev/docs/raptr-cloud/"
                  target="_blank"
                  rel="noreferrer"
                  className={buttonVariants({ variant: "ghost" })}
                >
                  How linking works
                </a>
              </div>
            }
          >
            On a computer running Raptr, use "Link this computer" in Settings → Machines, or run{" "}
            <code>raptr link</code> on a server. Then add it here with the code it shows.
          </Empty>
        </div>
      </div>
    </div>
  );
}

/** Where it goes, when there are machines: this computer or one of them. */
function MachinePicker() {
  const remotes = useAddableMachines();
  const { id } = useMachine();
  const { mode } = useSearch({ from: "/new" });
  const navigate = useRouterNavigate();
  if (remotes.length === 0 || (webBuild && remotes.length === 1)) return null;
  const choices = [...(webBuild ? [] : [{ id: LOCAL, name: thisComputer() }]), ...remotes];
  return (
    <fieldset className="flex flex-wrap items-center gap-1.5">
      <legend className="sr-only">Machine</legend>
      <span className="mr-1 text-sm text-muted-foreground">On</span>
      {choices.map((m) => (
        <button
          key={m.id}
          type="button"
          aria-pressed={m.id === id}
          onClick={() =>
            void navigate({
              to: "/new",
              search: { ...(mode ? { mode } : {}), ...(m.id === LOCAL ? {} : { machine: m.id }) },
            })
          }
          className={cn(
            "rounded-full border px-3 py-1 text-sm transition-colors",
            m.id === id
              ? "border-brand bg-brand-wash text-foreground"
              : "text-muted-foreground hover:bg-muted hover:text-foreground",
          )}
        >
          {m.name}
        </button>
      ))}
    </fieldset>
  );
}

function NewServerOn() {
  const admin = usePerm()("admin");
  if (!admin)
    return (
      <div className="p-8 text-sm text-muted-foreground">
        Your role on this machine can't add servers. Ask an owner or admin of its organisation.
      </div>
    );
  return <NewServerForm />;
}

function NewServerForm() {
  const { mode } = useSearch({ from: "/new" });
  const { id: machine } = useMachine();
  const navigate = useNavigate();
  const [picked, setPicked] = useState<{ entry: Entry; preset?: Preset } | null>(null);
  const [fromBlueprint, setFromBlueprint] = useState(false);

  const importing = mode === "import";
  const modpack = mode === "modpack";
  const onMachine = machine === LOCAL ? {} : { machine };
  const goTo = (to: "import" | "modpack" | null) =>
    void navigate({ to: "/new", search: { ...(to ? { mode: to } : {}), ...onMachine } });
  const back = (
    <Button variant="outline" onClick={() => goTo(null)}>
      <Sparkles data-icon="inline-start" /> Make a new one
    </Button>
  );
  const header = (
    <ScreenHeader
      title={
        picked
          ? "New server"
          : importing
            ? "Bring a server you have"
            : modpack
              ? "New server from a modpack"
              : "New server"
      }
      actions={
        !picked && (
          <div className="flex flex-wrap gap-2">
            <Button variant="ghost" onClick={() => setFromBlueprint(true)}>
              <Layers data-icon="inline-start" /> From a blueprint…
            </Button>
            {modpack ? (
              back
            ) : (
              <Button variant="outline" onClick={() => goTo("modpack")}>
                <Package data-icon="inline-start" /> Modrinth modpack
              </Button>
            )}
            {importing ? (
              back
            ) : (
              <Button variant="outline" onClick={() => goTo("import")}>
                <FolderInput data-icon="inline-start" /> Import
              </Button>
            )}
          </div>
        )
      }
    >
      {/* Configure titles what's being set up itself. */}
      {picked
        ? null
        : importing
          ? "A server folder or archive from another host or computer, or a Pterodactyl egg."
          : modpack
            ? "Search Modrinth or use a .mrpack file. Raptr installs the loader and every server-side mod."
            : "Games, voice servers and apps. Raptr downloads what each needs."}
    </ScreenHeader>
  );

  return (
    <div className="flex h-full flex-col">
      {header}
      {fromBlueprint && <FromBlueprintDialog onClose={() => setFromBlueprint(false)} />}
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-5xl flex-col gap-6 px-6 pt-6 pb-12 max-md:px-4">
          {!picked && <MachinePicker />}
          {picked ? (
            <Configure
              entry={picked.entry}
              preset={picked.preset}
              onBack={() => setPicked(null)}
              onCreated={(id) =>
                void navigate({ to: "/servers/$id/$tab", params: { id, tab: "console" } })
              }
            />
          ) : importing ? (
            <ImportPanel onEggImported={(entry) => setPicked({ entry })} />
          ) : modpack ? (
            <ModpackPanel
              onCreated={(id) =>
                void navigate({ to: "/servers/$id/$tab", params: { id, tab: "console" } })
              }
            />
          ) : (
            <Picker
              onPick={(entry, preset) => setPicked({ entry, preset })}
              onModpack={() => goTo("modpack")}
            />
          )}
        </div>
      </div>
    </div>
  );
}

function Picker({
  onPick,
  onModpack,
}: {
  onPick: (entry: Entry, preset?: Preset) => void;
  onModpack: () => void;
}) {
  const { q } = useMachine();
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const deferred = useDeferredValue(query.trim());
  const eggs = useQuery({ ...q.eggs(deferred, category), placeholderData: (prev) => prev });

  const entries = eggs.data?.entries ?? [];
  const presets = eggs.data?.presets ?? [];
  const byEgg = new Map(entries.map((e) => [e.egg, e]));
  // Ready-made setups for what's listed (the category picked, or everything).
  const shownPresets = presets.filter((p) => byEgg.has(p.egg));

  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative min-w-60 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            autoFocus
            placeholder="Search: Paper, Valheim, Palworld, TeamSpeak…"
            className="h-9 pl-8"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Search"
          />
        </div>
        <div role="tablist" aria-label="Category" className="flex flex-wrap gap-1">
          {CATEGORIES.map((c) => (
            <button
              key={c.label}
              type="button"
              role="tab"
              aria-selected={category === c.id}
              onClick={() => setCategory(c.id)}
              className={cn(
                "h-8 rounded-sm px-2.5 font-mono text-[0.6875rem] tracking-[0.05em] uppercase transition-colors coarse:h-10 coarse:px-3",
                category === c.id
                  ? "bg-brand-wash text-brand"
                  : "text-muted-foreground hover:bg-muted hover:text-foreground",
              )}
            >
              {c.label}
            </button>
          ))}
        </div>
      </div>

      {eggs.isPending && <Loading />}
      {eggs.isError && <Failed error={eggs.error} retry={() => void eggs.refetch()} />}

      {shownPresets.length > 0 && (
        <section>
          <h2 className="kicker mb-2">Ready-made</h2>
          <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            {shownPresets.map((p) => {
              const entry = byEgg.get(p.egg);
              return (
                <li key={p.preset}>
                  <button
                    type="button"
                    disabled={!entry}
                    onClick={() => entry && onPick(entry, p)}
                    className="flex h-full w-full flex-col gap-1 rounded-lg border bg-card p-3 text-left transition-[border-color,scale] duration-150 ease-out hover:border-brand/60 active:scale-[0.985] disabled:opacity-50"
                  >
                    <span className="font-medium">{p.name}</span>
                    <span className="text-sm text-muted-foreground">{p.description}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </section>
      )}

      {eggs.isSuccess && entries.length === 0 && (
        <Empty icon={Search} title="Nothing matches">
          Try another word, or import a Pterodactyl egg for anything else.
        </Empty>
      )}
      <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
        {/* Minecraft also comes as whole modpacks. */}
        {category === "minecraft" && !deferred && (
          <li>
            <button
              type="button"
              onClick={onModpack}
              className="flex h-full w-full flex-col gap-1.5 rounded-lg border border-dashed bg-card p-3 text-left transition-[border-color,scale] duration-150 ease-out hover:border-brand/50 active:scale-[0.985]"
            >
              <span className="flex items-center gap-1.5 font-medium">
                <Package className="size-4 text-brand" aria-hidden="true" /> Modrinth modpack
              </span>
              <span className="line-clamp-2 text-sm text-muted-foreground">
                A whole pack of mods and settings, from Modrinth or a .mrpack file.
              </span>
            </button>
          </li>
        )}
        {entries.map((e) => (
          <li key={e.egg}>
            <button
              type="button"
              onClick={() => onPick(e)}
              disabled={e.can_run === false}
              title={e.note ?? undefined}
              className="flex h-full w-full flex-col gap-1.5 rounded-lg border bg-card p-3 text-left transition-[border-color,scale] duration-150 ease-out hover:border-brand/50 active:scale-[0.985] disabled:cursor-not-allowed disabled:opacity-50"
            >
              <span className="flex items-start justify-between gap-2">
                <span className="font-medium">{e.name}</span>
                <span className="flex shrink-0 gap-1">
                  {e.imported && <Badge variant="outline">imported</Badge>}
                  {e.runs.includes("container") && !e.runs.includes("native") && (
                    <Badge variant="outline">container</Badge>
                  )}
                </span>
              </span>
              <span className="line-clamp-2 text-sm text-muted-foreground">{e.description}</span>
              {e.note && <span className="text-xs text-warn">{e.note}</span>}
            </button>
          </li>
        ))}
      </ul>
      {eggs.data && eggs.data.total > entries.length && (
        <p className="text-center text-xs text-muted-foreground">
          Showing {entries.length} of {eggs.data.total}. Search to narrow it down.
        </p>
      )}
    </div>
  );
}
