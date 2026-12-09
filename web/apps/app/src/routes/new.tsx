// New server: pick what to run (a game, an app, a preset or an imported egg), then
// configure it; or bring a server or an egg you already have.

import type { EggsSearchResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { FolderInput, Search, Sparkles } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { Empty, Failed, Loading } from "@/components/empty";
import { PageHeader } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { TOPBAR } from "@/lib/chrome";
import { cn } from "@/lib/cn";
import { q } from "@/lib/queries";
import { Configure } from "./new/configure";
import { ImportPanel } from "./new/import";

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

export function NewServer() {
  const { mode } = useSearch({ from: "/new" });
  const navigate = useNavigate();
  const [picked, setPicked] = useState<{ entry: Entry; preset?: Preset } | null>(null);

  if (picked) {
    return (
      <Screen>
        <Configure
          entry={picked.entry}
          preset={picked.preset}
          onBack={() => setPicked(null)}
          onCreated={(id) =>
            void navigate({ to: "/servers/$id/$tab", params: { id, tab: "console" } })
          }
        />
      </Screen>
    );
  }
  return (
    <Screen>
      <PageHeader
        eyebrow="New server"
        title={mode === "import" ? "Bring a server you have" : "What do you want to run?"}
        actions={
          <Button
            variant="outline"
            onClick={() =>
              void navigate({ to: "/new", search: mode === "import" ? {} : { mode: "import" } })
            }
          >
            {mode === "import" ? (
              <>
                <Sparkles data-icon="inline-start" /> Make a new one
              </>
            ) : (
              <>
                <FolderInput data-icon="inline-start" /> Import
              </>
            )}
          </Button>
        }
      >
        {mode === "import"
          ? "A server folder or archive from another host or computer, or a Pterodactyl egg."
          : "Games, voice servers and apps. Raptr downloads what each needs."}
      </PageHeader>
      {mode === "import" ? (
        <ImportPanel onEggImported={(entry) => setPicked({ entry })} />
      ) : (
        <Picker onPick={(entry, preset) => setPicked({ entry, preset })} />
      )}
    </Screen>
  );
}

function Screen({ children }: { children: React.ReactNode }) {
  return (
    <div className="h-full overflow-y-auto">
      {/* As tall as the title strip, so the window buttons and the toggle never sit on
          the heading, sidebar or not. */}
      <div data-tauri-drag-region="deep" style={{ height: TOPBAR }} />
      <div className="mx-auto flex max-w-5xl flex-col gap-6 px-8 pb-12">{children}</div>
    </div>
  );
}

function Picker({ onPick }: { onPick: (entry: Entry, preset?: Preset) => void }) {
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState<string | null>(null);
  const deferred = useDeferredValue(query.trim());
  const eggs = useQuery({ ...q.eggs(deferred, category), placeholderData: (prev) => prev });

  const entries = eggs.data?.entries ?? [];
  const presets = eggs.data?.presets ?? [];
  const byEgg = new Map(entries.map((e) => [e.egg, e]));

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
                "h-8 rounded-md px-2.5 font-mono text-[0.7rem] tracking-wider uppercase transition-colors",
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

      {presets.length > 0 && (category === null || category === "minecraft") && (
        <section>
          <h2 className="mb-2 font-mono text-[0.7rem] tracking-[0.2em] text-muted-foreground uppercase">
            Ready-made Minecraft
          </h2>
          <ul className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
            {presets.map((p) => {
              const entry = byEgg.get(p.egg);
              return (
                <li key={p.preset}>
                  <button
                    type="button"
                    disabled={!entry}
                    onClick={() => entry && onPick(entry, p)}
                    className="flex h-full w-full flex-col gap-1 rounded-lg border border-brand/25 bg-brand-wash/40 p-3 text-left transition-colors hover:border-brand/60 disabled:opacity-50"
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
        {entries.map((e) => (
          <li key={e.egg}>
            <button
              type="button"
              onClick={() => onPick(e)}
              disabled={e.can_run === false}
              title={e.note ?? undefined}
              className="flex h-full w-full flex-col gap-1.5 rounded-lg border bg-card p-3 text-left transition-colors hover:border-brand/50 disabled:cursor-not-allowed disabled:opacity-50"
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
