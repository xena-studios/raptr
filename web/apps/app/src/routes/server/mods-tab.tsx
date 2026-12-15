// Mods for games other than Minecraft: Thunderstore packages (Valheim's BepInEx mods)
// or uMod plugins (Rust's Oxide and Carbon), and Steam Workshop items for the games
// that take them. Minecraft's add-ons have their own tab (Modrinth).
import { useQuery } from "@tanstack/react-query";
import { Download, ExternalLink, Plus, Search, Trash2, TriangleAlert } from "lucide-react";
import { type FormEvent, useDeferredValue, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed } from "@/components/empty";
import { Section } from "@/components/page";
import { ListSkeleton } from "@/components/skeleton";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { AddonIcon, compact } from "./addons/shared";

export default function ModsTab({ server }: { server: ServerDetails }) {
  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-10 p-6">
      {server.workshop && <WorkshopSection server={server} />}
      {server.mods && <ModsSection server={server} />}
    </div>
  );
}

function ModsSection({ server }: { server: ServerDetails }) {
  const { raptr } = useMachine();
  const mods = server.mods;
  const { confirm } = useConfirm();
  const [query, setQuery] = useState("");
  const deferred = useDeferredValue(query.trim());
  const installed = useQuery({
    queryKey: ["game-mods", server.id],
    queryFn: () => raptr.call("game_mods_list", { id: server.id }),
    enabled: mods?.ready ?? false,
  });
  const search = useQuery({
    queryKey: ["game-mods-search", server.id, deferred],
    queryFn: () => raptr.call("game_mods_search", { id: server.id, query: deferred }),
    enabled: mods?.ready ?? false,
    staleTime: 5 * 60_000,
    // Typing keeps the last results until the next arrive.
    placeholderData: (prev) => prev,
  });
  const install = useAction({
    run: (mod: string) => raptr.call("game_mods_install", { id: server.id, mod }),
    done: (r) => `Added ${r.installed.join(", ")}. ${r.note}`,
    failed: "Couldn't add it",
    refresh: [["game-mods", server.id]],
  });
  const remove = useAction({
    run: (mod: string) => raptr.call("game_mods_remove", { id: server.id, mod, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't remove it",
    refresh: [["game-mods", server.id]],
  });
  if (!mods) return null;
  if (!mods.ready)
    return (
      <Section title="Mods" description={`From ${mods.site}.`}>
        <div className="flex items-center justify-between gap-4 rounded-lg border bg-card p-4 text-sm">
          <span className="text-pretty text-muted-foreground">{mods.note}</span>
          <Button
            nativeButton={false}
            variant="outline"
            size="sm"
            render={<Link to="/servers/$id/$tab" params={{ id: server.id, tab: "settings" }} />}
          >
            Settings
          </Button>
        </div>
      </Section>
    );
  const have = new Set((installed.data ?? []).map((m) => m.id.toLowerCase()));
  return (
    <>
      <Section title="Installed mods" description="They load the next time the server starts.">
        {installed.isPending ? (
          <ListSkeleton rows={3} />
        ) : installed.isError ? (
          <Failed error={installed.error} retry={() => void installed.refetch()} />
        ) : installed.data.length === 0 ? (
          <p className="text-sm text-muted-foreground">None yet: find some below.</p>
        ) : (
          <ul className="divide-y rounded-lg border bg-card">
            {installed.data.map((m) => (
              <li key={m.id} className="flex items-center gap-3 px-3 py-2">
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-sm font-medium">{m.name}</span>
                  <span className="block truncate font-mono text-xs text-muted-foreground">
                    {m.version ? `${m.version} · ` : ""}
                    {m.path}
                  </span>
                </span>
                <Button
                  variant="ghost"
                  size="sm"
                  aria-label={`Remove ${m.name}`}
                  disabled={remove.isPending}
                  onClick={async () => {
                    if (await confirm({ title: `Remove ${m.name}?`, confirm: "Remove" }))
                      remove.mutate(m.id);
                  }}
                >
                  <Trash2 />
                </Button>
              </li>
            ))}
          </ul>
        )}
      </Section>

      <Section title={`Find mods on ${mods.site}`}>
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            aria-label="Search mods"
            placeholder={`Search ${mods.site}`}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="pl-8"
          />
        </div>
        {search.isPending ? (
          <ListSkeleton rows={5} />
        ) : search.isError ? (
          <Failed error={search.error} retry={() => void search.refetch()} />
        ) : search.data.length === 0 ? (
          <p className="text-sm text-muted-foreground">Nothing matches.</p>
        ) : (
          <ul className="grid gap-2 sm:grid-cols-2">
            {search.data.map((h) => (
              <li key={h.id} className="flex gap-3 rounded-lg border bg-card p-3">
                <AddonIcon url={h.icon} size={44} />
                <div className="flex min-w-0 flex-1 flex-col gap-1">
                  <span className="flex items-baseline justify-between gap-2">
                    <span className="truncate text-sm font-medium">{h.name}</span>
                    <span className="inline-flex shrink-0 items-center gap-1 text-xs text-muted-foreground tabular-nums">
                      <Download className="size-3" aria-hidden="true" />
                      {compact(h.downloads)}
                    </span>
                  </span>
                  <span className="truncate text-xs text-muted-foreground">by {h.author}</span>
                  <span className="line-clamp-2 text-xs text-pretty text-muted-foreground">
                    {h.description}
                  </span>
                  <span className="mt-1 flex items-center gap-2">
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={install.isPending || have.has(h.id.toLowerCase())}
                      onClick={() => install.mutate(h.id)}
                    >
                      {have.has(h.id.toLowerCase()) ? "Installed" : "Install"}
                    </Button>
                    {h.url && (
                      <a
                        href={h.url}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-1 text-xs text-brand underline-offset-4 hover:underline"
                      >
                        Page <ExternalLink className="size-3" />
                      </a>
                    )}
                  </span>
                </div>
              </li>
            ))}
          </ul>
        )}
      </Section>
    </>
  );
}

function WorkshopSection({ server }: { server: ServerDetails }) {
  const { raptr } = useMachine();
  const [adding, setAdding] = useState("");
  const list = useQuery({
    queryKey: ["workshop", server.id],
    queryFn: () => raptr.call("workshop_list", { id: server.id }),
  });
  const save = useAction({
    run: (items: string[]) => raptr.call("workshop_set", { id: server.id, items }),
    done: (r) => r.note,
    failed: "Couldn't save the Workshop items",
    refresh: [["workshop", server.id]],
  });
  const collection = server.workshop?.collection ?? false;
  const ids = (list.data?.items ?? []).map((i) => i.id);

  function add(e: FormEvent) {
    e.preventDefault();
    const text = adding.trim();
    if (!text) return;
    save.mutate(collection ? [text] : [...ids, text], { onSuccess: () => setAdding("") });
  }

  return (
    <Section
      title="Steam Workshop"
      description={
        collection
          ? "The Workshop collection it loads. Paste the collection's link or id."
          : `Workshop items it loads, in order. They're downloaded ${
              server.workshop?.apply === "reinstall" ? "when you reinstall it" : "at the next start"
            }.`
      }
    >
      <form onSubmit={add} className="flex gap-2">
        <Input
          aria-label="Workshop link or id"
          placeholder="https://steamcommunity.com/sharedfiles/filedetails/?id=…"
          value={adding}
          onChange={(e) => setAdding(e.target.value)}
          className="font-mono text-xs"
        />
        <Button type="submit" disabled={!adding.trim() || save.isPending}>
          <Plus data-icon="inline-start" /> {collection && ids.length ? "Replace" : "Add"}
        </Button>
      </form>
      {list.isPending ? (
        <ListSkeleton rows={5} />
      ) : list.isError ? (
        <Failed error={list.error} retry={() => void list.refetch()} />
      ) : list.data.items.length === 0 ? (
        <p className="text-sm text-muted-foreground">None yet.</p>
      ) : (
        <ul className="divide-y rounded-lg border bg-card">
          {list.data.items.map((item) => (
            <li key={item.id} className="flex items-center gap-3 px-3 py-2">
              <AddonIcon url={item.preview} size={40} />
              <span className="min-w-0 flex-1">
                <span className="block truncate text-sm font-medium">
                  {item.title ?? `Item ${item.id}`}
                </span>
                <span className="flex items-center gap-2 font-mono text-xs text-muted-foreground">
                  {item.id}
                  {item.other_game && (
                    <span className="inline-flex items-center gap-1 font-sans text-warn-text">
                      <TriangleAlert className="size-3" /> From another game's Workshop
                    </span>
                  )}
                </span>
              </span>
              <a
                href={`https://steamcommunity.com/sharedfiles/filedetails/?id=${item.id}`}
                target="_blank"
                rel="noreferrer"
                aria-label={`Open ${item.title ?? item.id} on Steam`}
                className="text-muted-foreground hover:text-foreground"
              >
                <ExternalLink className="size-4" />
              </a>
              <Button
                variant="ghost"
                size="sm"
                aria-label={`Remove ${item.title ?? item.id}`}
                disabled={save.isPending}
                onClick={() => save.mutate(ids.filter((i) => i !== item.id))}
              >
                <Trash2 />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}
