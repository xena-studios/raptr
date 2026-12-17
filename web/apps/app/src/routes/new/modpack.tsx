// A server from a Modrinth modpack: find the pack (or bring a .mrpack file), pick a
// version that fits, see what it takes, name it and make it. Raptr installs the pack's
// loader and every server-side mod; the console shows the files arriving.
import type { ModpacksSearchResult, ModpackVersionsResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, Download, ExternalLink, FileArchive, Package, Search } from "lucide-react";
import { type FormEvent, useDeferredValue, useState } from "react";
import { Empty, Failed, Loading } from "@/components/empty";
import { CheckRow, Field, Select } from "@/components/form";
import { PageHeader, Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/cn";
import { megabytes } from "@/lib/format";
import { useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";
import { upload } from "@/lib/transfer";
import { useAction } from "@/lib/use-action";
import { AddonIcon, compact, since } from "../server/addons/shared";

type Hit = ModpacksSearchResult[number];
type Version = ModpackVersionsResult[number];

/** Where the pack comes from: Modrinth, or a file (a path on this computer, or one to
 *  upload to a machine elsewhere). */
type Source = { hit: Hit } | { path: string } | { file: File };

const SORTS = [
  { id: "relevance", label: "Best match" },
  { id: "downloads", label: "Most downloaded" },
  { id: "newest", label: "Newest" },
] as const;

export function ModpackPanel({ onCreated }: { onCreated: (id: string) => void }) {
  const [source, setSource] = useState<Source | null>(null);
  if (source)
    return <ModpackSetup source={source} onBack={() => setSource(null)} onCreated={onCreated} />;
  return (
    <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,1fr)_18rem]">
      <ModpackSearch onPick={(hit) => setSource({ hit })} />
      <FromFile onPick={setSource} />
    </div>
  );
}

function ModpackSearch({ onPick }: { onPick: (hit: Hit) => void }) {
  const { raptr } = useMachine();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<(typeof SORTS)[number]["id"]>("relevance");
  const words = useDeferredValue(query.trim());
  const hits = useQuery({
    queryKey: ["modpacks", words, sort],
    queryFn: () => raptr.call("modpacks_search", { query: words, sort }),
    placeholderData: (prev) => prev,
    staleTime: 5 * 60_000,
  });

  return (
    <Section
      title="Find a modpack"
      description="From Modrinth: packs that run on Fabric, Forge or NeoForge."
    >
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative min-w-56 flex-1">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
          <Input
            autoFocus
            placeholder="Search: Cobblemon, All the Mods, Better MC…"
            className="h-9 pl-8"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            aria-label="Search modpacks"
          />
        </div>
        <Select
          value={sort}
          onChange={(e) => setSort(e.target.value as typeof sort)}
          aria-label="Order"
          className="h-9 w-auto"
        >
          {SORTS.map((s) => (
            <option key={s.id} value={s.id}>
              {s.label}
            </option>
          ))}
        </Select>
      </div>
      {hits.isPending && <Loading />}
      {hits.isError && <Failed error={hits.error} retry={() => void hits.refetch()} />}
      {hits.isSuccess && hits.data.length === 0 && (
        <Empty icon={Search} title="No modpacks match">
          Try other words, or use a .mrpack file.
        </Empty>
      )}
      <ul className="flex flex-col gap-2" aria-label="Modpacks">
        {hits.data?.map((h) => (
          <li key={h.project_id}>
            <button
              type="button"
              onClick={() => onPick(h)}
              className="flex w-full items-start gap-3 rounded-lg border bg-card p-3 text-left transition-[border-color,scale] duration-150 ease-out hover:border-brand/50 active:scale-[0.985]"
            >
              <AddonIcon url={h.icon_url} size={40} />
              <span className="flex min-w-0 flex-1 flex-col gap-1">
                <span className="flex items-start justify-between gap-2">
                  <span className="min-w-0">
                    <span className="block truncate font-medium">{h.title}</span>
                    <span className="block truncate text-xs text-muted-foreground">
                      by {h.author}
                    </span>
                  </span>
                  <span className="flex shrink-0 gap-1">
                    {h.loaders.map((l) => (
                      <Badge key={l} variant="outline">
                        {l}
                      </Badge>
                    ))}
                  </span>
                </span>
                <span className="line-clamp-2 text-sm text-pretty text-muted-foreground">
                  {h.description}
                </span>
                <span
                  className="inline-flex items-center gap-1 text-xs text-muted-foreground"
                  title={`${h.downloads.toLocaleString()} downloads`}
                >
                  <Download className="size-3" aria-hidden="true" /> {compact(h.downloads)}
                  <span className="sr-only">downloads</span>
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </Section>
  );
}

/** A .mrpack you have: a path on this computer, or a file to upload to a machine
 *  elsewhere. */
function FromFile({ onPick }: { onPick: (source: Source) => void }) {
  const { remote } = useMachine();
  const [path, setPath] = useState("");
  const [file, setFile] = useState<File | null>(null);

  async function browse() {
    const [picked] = await pickPath({
      title: "Pick a modpack",
      filters: [{ name: "Modrinth modpacks", extensions: ["mrpack"] }],
    });
    if (picked) setPath(picked);
  }

  const ready = remote ? file !== null : path.trim() !== "";
  return (
    <Section
      title="A .mrpack file"
      description="A Modrinth modpack you downloaded or made, from the Modrinth app or another launcher."
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (remote && file) onPick({ file });
          else if (path.trim()) onPick({ path: path.trim() });
        }}
        className="flex flex-col gap-4 rounded-lg border bg-card p-4"
      >
        {remote ? (
          <Field label="File" htmlFor="mrpack-file">
            <Input
              id="mrpack-file"
              type="file"
              accept=".mrpack"
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
              className="text-xs"
            />
          </Field>
        ) : (
          <Field label="File" htmlFor="mrpack-path">
            <div className="flex gap-2">
              <Input
                id="mrpack-path"
                placeholder="/path/to/pack.mrpack"
                value={path}
                onChange={(e) => setPath(e.target.value)}
                className="font-mono text-xs"
              />
              {canPick && (
                <Button type="button" variant="outline" onClick={() => void browse()}>
                  <FileArchive data-icon="inline-start" /> Choose…
                </Button>
              )}
            </div>
          </Field>
        )}
        <div>
          <Button type="submit" variant="outline" disabled={!ready}>
            Use this file
          </Button>
        </div>
      </form>
    </Section>
  );
}

/** Newest Minecraft version first ("1.21.10" after "1.21.9"). */
function byVersion(a: string, b: string): number {
  const pa = a.split(/[.-]/).map((n) => Number.parseInt(n, 10) || 0);
  const pb = b.split(/[.-]/).map((n) => Number.parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pb[i] ?? 0) - (pa[i] ?? 0);
    if (d) return d;
  }
  return 0;
}

function ModpackSetup({
  source,
  onBack,
  onCreated,
}: {
  source: Source;
  onBack: () => void;
  onCreated: (id: string) => void;
}) {
  const { raptr } = useMachine();
  const hit = "hit" in source ? source.hit : null;
  const fileName = "file" in source ? source.file.name : "path" in source ? source.path : "";

  // Modrinth: its versions, filtered to a Minecraft version and to releases.
  const versions = useQuery({
    queryKey: ["modpack-versions", hit?.project_id],
    queryFn: () => raptr.call("modpack_versions", { project: hit?.project_id ?? "" }),
    enabled: hit !== null,
    staleTime: 5 * 60_000,
  });
  const [minecraft, setMinecraft] = useState("");
  const [betas, setBetas] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const all = versions.data ?? [];
  const games = [...new Set(all.flatMap((v) => v.game_versions))].sort(byVersion);
  const releases = all.filter((v) => v.version_type === "release");
  const shown = (betas || releases.length === 0 ? all : releases).filter(
    (v) => !minecraft || v.game_versions.includes(minecraft),
  );
  const version: Version | undefined = shown.find((v) => v.id === picked) ?? shown[0];

  // A file for a machine elsewhere goes up first, once.
  const [sent, setSent] = useState<number | null>(null);
  const staged = useQuery({
    queryKey: ["modpack-upload", fileName, "file" in source ? source.file.size : 0],
    queryFn: async () => {
      if (!("file" in source)) return null;
      const file = source.file;
      setSent(0);
      try {
        return await upload(
          raptr,
          file,
          () => raptr.call("staging_upload_begin", { name: file.name, size: file.size }),
          (done) => setSent(done),
        );
      } finally {
        setSent(null);
      }
    },
    enabled: "file" in source,
    staleTime: Number.POSITIVE_INFINITY,
    gcTime: 0,
    retry: false,
  });
  const path = "path" in source ? source.path : "file" in source ? (staged.data ?? null) : null;

  // What it takes: Raptr fetches the pack (into its cache) and reads it.
  const plan = useQuery({
    queryKey: ["modpack-plan", version?.id ?? null, path],
    queryFn: () =>
      raptr.call("modpack_plan", hit ? { version: version?.id ?? "" } : { path: path ?? "" }),
    enabled: hit ? version !== undefined : path !== null,
    staleTime: 10 * 60_000,
    retry: false,
  });

  const [name, setName] = useState("");
  const [memory, setMemory] = useState("");
  const [eula, setEula] = useState(false);
  const title = hit?.title ?? plan.data?.title ?? fileName.split(/[\\/]/).at(-1) ?? "Modpack";
  const serverName = name.trim() || plan.data?.title || hit?.title || "";
  const mb = Number(memory) || plan.data?.memory || 4096;

  const create = useAction({
    run: () =>
      raptr.call("modpack_create", {
        name: serverName,
        ...(hit ? { version: version?.id ?? "" } : { path: path ?? "" }),
        memory: mb,
        accept_eula: eula,
      }),
    failed: "Couldn't make the server",
    done: () => `${serverName} is installing`,
    refresh: [["servers"]],
    onDone: (r) => onCreated(r.id),
  });

  const ready = plan.isSuccess && serverName !== "" && eula && !create.isPending;
  function submit(e: FormEvent) {
    e.preventDefault();
    if (ready) create.mutate();
  }

  return (
    <form onSubmit={submit} className="flex max-w-2xl flex-col gap-6">
      <div>
        <Button type="button" variant="ghost" size="sm" onClick={onBack} className="-ml-2">
          <ArrowLeft data-icon="inline-start" /> Back
        </Button>
      </div>
      <div className="flex items-start gap-3">
        {hit ? (
          <AddonIcon url={hit.icon_url} size={48} />
        ) : (
          <span className="grid size-12 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
            <Package className="size-5" aria-hidden="true" />
          </span>
        )}
        <PageHeader title={title}>
          {hit ? (
            <>
              {hit.description}{" "}
              <a
                href={`https://modrinth.com/modpack/${hit.slug || hit.project_id}`}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-0.5 text-brand underline-offset-4 hover:underline"
              >
                Modrinth page <ExternalLink className="size-3" />
              </a>
            </>
          ) : (
            "A modpack from a file. Its mods run on the machine: use packs you trust."
          )}
        </PageHeader>
      </div>

      {hit && (
        <fieldset className="flex flex-col gap-3">
          <legend className="mb-1.5 text-sm font-medium">Version</legend>
          <div className="flex flex-wrap items-center gap-3">
            <Select
              value={minecraft}
              onChange={(e) => {
                setMinecraft(e.target.value);
                setPicked(null);
              }}
              aria-label="Minecraft version"
              className="w-auto"
              disabled={!versions.isSuccess}
            >
              <option value="">Any Minecraft version</option>
              {games.map((g) => (
                <option key={g} value={g}>
                  Minecraft {g}
                </option>
              ))}
            </Select>
            <CheckRow
              checked={betas}
              onChange={setBetas}
              className="shrink-0 items-center text-muted-foreground"
            >
              Betas
            </CheckRow>
          </div>
          {versions.isPending && <Loading />}
          {versions.isError && (
            <Failed error={versions.error} retry={() => void versions.refetch()} />
          )}
          {versions.isSuccess && shown.length === 0 && (
            <p className="text-sm text-muted-foreground">
              {all.length === 0
                ? "This pack has no version Raptr can run (Quilt packs aren't supported yet)."
                : "No version for that Minecraft version."}
            </p>
          )}
          {shown.length > 0 && (
            <div
              role="radiogroup"
              aria-label="Pack version"
              className="max-h-64 divide-y overflow-y-auto rounded-lg border bg-card"
            >
              {shown.map((v) => {
                const on = v.id === version?.id;
                return (
                  // biome-ignore lint/a11y/useSemanticElements: a row of facts, picked as one
                  <button
                    key={v.id}
                    type="button"
                    role="radio"
                    aria-checked={on}
                    onClick={() => setPicked(v.id)}
                    className={cn(
                      "flex w-full items-center gap-3 px-3 py-2.5 text-left text-sm transition-colors",
                      on ? "bg-brand-wash" : "hover:bg-muted",
                    )}
                  >
                    <span
                      aria-hidden="true"
                      className={cn(
                        "grid size-4 shrink-0 place-items-center rounded-full border",
                        on ? "border-brand" : "border-input",
                      )}
                    >
                      {on && <span className="size-2 rounded-full bg-brand" />}
                    </span>
                    <span className="min-w-0 flex-1 truncate font-medium">{v.version_number}</span>
                    {v.version_type !== "release" && (
                      <Badge variant="outline">{v.version_type}</Badge>
                    )}
                    <span className="shrink-0 font-mono text-xs text-muted-foreground">
                      {v.loaders.join(", ")} · MC {v.game_versions.join(", ")}
                    </span>
                    <span className="hidden shrink-0 text-xs text-muted-foreground sm:inline">
                      {since(v.date_published)}
                    </span>
                  </button>
                );
              })}
            </div>
          )}
        </fieldset>
      )}

      <section
        aria-label="What it takes"
        aria-live="polite"
        className="rounded-lg border bg-card p-4"
      >
        {sent !== null && "file" in source ? (
          <p className="text-sm text-muted-foreground">
            Uploading the pack… {Math.round((sent / Math.max(1, source.file.size)) * 100)}%
          </p>
        ) : staged.isError ? (
          <Failed error={staged.error} retry={() => void staged.refetch()} />
        ) : plan.isError ? (
          <Failed error={plan.error} retry={() => void plan.refetch()} />
        ) : plan.data ? (
          <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-1.5 text-sm">
            <dt className="text-muted-foreground">Runs on</dt>
            <dd>
              {plan.data.loader} {plan.data.loader_version}, Minecraft {plan.data.minecraft}
            </dd>
            <dt className="text-muted-foreground">Mods and files</dt>
            <dd>
              {plan.data.server_files.toLocaleString()} for the server
              {plan.data.client_only > 0
                ? ` (${plan.data.client_only.toLocaleString()} only players need, left out)`
                : ""}
            </dd>
            <dt className="text-muted-foreground">Memory</dt>
            <dd>{megabytes(plan.data.memory)} suggested</dd>
          </dl>
        ) : hit && !version ? (
          <p className="text-sm text-muted-foreground">Pick a version.</p>
        ) : (
          <p className="text-sm text-muted-foreground">Reading the pack…</p>
        )}
      </section>

      <Field
        label="Name"
        htmlFor="pack-name"
        help="What it's called in Raptr. You can change it later."
      >
        <Input
          id="pack-name"
          value={name}
          placeholder={plan.data?.title ?? hit?.title ?? ""}
          onChange={(e) => setName(e.target.value)}
          maxLength={60}
        />
      </Field>
      <Field
        label="Memory (MB)"
        htmlFor="pack-memory"
        help="Modpacks want more than a plain server: 4096 or more, and more for big packs."
      >
        <Input
          id="pack-memory"
          type="number"
          min={1024}
          max={65536}
          step={512}
          placeholder={String(plan.data?.memory ?? 4096)}
          value={memory}
          onChange={(e) => setMemory(e.target.value)}
          className="max-w-40 font-mono"
        />
      </Field>
      <CheckRow checked={eula} onChange={setEula} className="rounded-lg border bg-card p-4">
        <span>
          I agree to the{" "}
          <a
            href="https://aka.ms/MinecraftEULA"
            target="_blank"
            rel="noreferrer"
            className="inline-flex items-center gap-0.5 text-brand underline-offset-4 hover:underline"
          >
            Minecraft End User License Agreement <ExternalLink className="size-3" />
          </a>
        </span>
      </CheckRow>

      <div className="flex flex-wrap items-center gap-3">
        <Button type="submit" size="lg" disabled={!ready}>
          {create.isPending ? "Making it…" : "Make the server"}
        </Button>
        <p className="text-xs text-pretty text-muted-foreground">
          It installs in the background. Your players need the same modpack in their game.
        </p>
      </div>
    </form>
  );
}
