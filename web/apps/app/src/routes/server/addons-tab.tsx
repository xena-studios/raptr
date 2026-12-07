// Plugins, mods and datapacks: what's installed (on, off, updates) and Modrinth search.
import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle, Download, Puzzle, Search, Trash2 } from "lucide-react";
import { useDeferredValue, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { q } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { AddonKind, ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

const PLURAL: Record<AddonKind, string> = { plugin: "Plugins", mod: "Mods", datapack: "Datapacks" };

export default function AddonsTab({ server }: { server: ServerDetails }) {
  const kinds = server.addon_kinds;
  const [kind, setKind] = useState<AddonKind>(kinds[0] ?? "plugin");
  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-6 p-6">
      {kinds.length > 1 && (
        <div role="tablist" className="flex gap-1">
          {kinds.map((k) => (
            <button
              key={k}
              type="button"
              role="tab"
              aria-selected={k === kind}
              onClick={() => setKind(k)}
              className={cn(
                "h-8 rounded-md px-3 font-mono text-[0.7rem] tracking-wider uppercase",
                k === kind ? "bg-brand-wash text-brand" : "text-muted-foreground hover:bg-muted",
              )}
            >
              {PLURAL[k]}
            </button>
          ))}
        </div>
      )}
      <Installed id={server.id} kind={kind} />
      <Find id={server.id} kind={kind} />
    </div>
  );
}

function Installed({ id, kind }: { id: string; kind: AddonKind }) {
  const [checking, setChecking] = useState(false);
  const list = useQuery(q.addons(id, kind, checking));
  const { confirm } = useConfirm();
  const refresh = [["addons", id]];
  const toggle = useAction({
    run: (v: { file: string; enabled: boolean }) =>
      raptr.call("addon_set_enabled", { id, kind, ...v }),
    done: (r) => r.message,
    refresh,
  });
  const update = useAction({
    run: (file: string) => raptr.call("addon_update", { id, kind, file }),
    done: (r) => r.message,
    failed: "Couldn't update it",
    refresh,
  });
  const remove = useAction({
    run: (file: string) => raptr.call("addon_remove", { id, kind, file, confirm: true }),
    done: (r) => r.message,
    refresh,
  });

  return (
    <Section
      title={`Installed ${PLURAL[kind].toLowerCase()}`}
      description="Changes load the next time the server starts."
      actions={
        <Button
          variant="outline"
          size="sm"
          onClick={() => setChecking(true)}
          disabled={checking && list.isFetching}
        >
          <ArrowUpCircle data-icon="inline-start" />{" "}
          {checking && list.isFetching ? "Checking…" : "Check for updates"}
        </Button>
      }
    >
      {list.isPending && <Loading />}
      {list.isError && <Failed error={list.error} retry={() => void list.refetch()} />}
      {list.data?.length === 0 && (
        <Empty icon={Puzzle} title={`No ${PLURAL[kind].toLowerCase()} yet`}>
          Find some below. Raptr picks the build for this server's version.
        </Empty>
      )}
      {!!list.data?.length && (
        <ul className="divide-y rounded-lg border bg-card">
          {list.data.map((a) => (
            <li key={a.file} className="flex items-center gap-3 px-4 py-2.5">
              <Switch
                checked={a.enabled}
                onCheckedChange={(enabled) => toggle.mutate({ file: a.file, enabled })}
                aria-label={`${a.name} on`}
              />
              <span className="min-w-0 flex-1">
                <span
                  className={cn("block truncate text-sm", !a.enabled && "text-muted-foreground")}
                >
                  {a.name}
                </span>
                <span className="block truncate font-mono text-xs text-muted-foreground">
                  {a.version ?? a.file}
                </span>
              </span>
              {a.update && (
                <Button
                  size="sm"
                  variant="outline"
                  onClick={() => update.mutate(a.file)}
                  disabled={update.isPending}
                >
                  Update to {a.update}
                </Button>
              )}
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label={`Remove ${a.name}`}
                onClick={async () => {
                  const ok = await confirm({
                    title: `Remove ${a.name}?`,
                    description: "It goes to the server's trash.",
                    confirm: "Remove",
                    destructive: true,
                  });
                  if (ok) remove.mutate(a.file);
                }}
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

function Find({ id, kind }: { id: string; kind: AddonKind }) {
  const [query, setQuery] = useState("");
  const deferred = useDeferredValue(query.trim());
  const hits = useQuery({ ...q.addonSearch(id, kind, deferred), placeholderData: (p) => p });
  const install = useAction({
    run: (project: string) => raptr.call("addons_install", { id, kind, project }),
    done: (r) => `Installed ${r.installed.join(", ")}`,
    failed: "Couldn't install it",
    refresh: [["addons", id]],
  });
  return (
    <Section title="Find more" description="From Modrinth.">
      <div className="relative">
        <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
        <Input
          placeholder={`Search ${PLURAL[kind].toLowerCase()}`}
          className="h-9 pl-8"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label={`Search ${PLURAL[kind].toLowerCase()}`}
        />
      </div>
      {hits.isPending && <Loading />}
      {hits.isError && <Failed error={hits.error} retry={() => void hits.refetch()} />}
      <ul className="grid gap-2 md:grid-cols-2">
        {hits.data?.map((h) => (
          <li key={h.project_id} className="flex gap-3 rounded-lg border bg-card p-3">
            <span className="min-w-0 flex-1">
              <span className="flex items-center gap-2">
                <span className="truncate font-medium">{h.title}</span>
                <Badge variant="secondary">
                  {Intl.NumberFormat(undefined, { notation: "compact" }).format(h.downloads)}
                </Badge>
              </span>
              <span className="line-clamp-2 text-sm text-muted-foreground">{h.description}</span>
              <span className="text-xs text-muted-foreground">by {h.author}</span>
            </span>
            <Button
              size="sm"
              variant="outline"
              className="self-start"
              disabled={install.isPending && install.variables === h.project_id}
              onClick={() => install.mutate(h.project_id)}
            >
              <Download data-icon="inline-start" /> Install
            </Button>
          </li>
        ))}
      </ul>
    </Section>
  );
}
