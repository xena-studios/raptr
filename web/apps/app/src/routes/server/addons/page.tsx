// One add-on's page: its icon and numbers, install / update / turn off, the long
// description, the gallery, the versions that fit this server (with changelogs), what it
// needs, and its links and people.
import { RpcError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { useParams, useSearch } from "@tanstack/react-router";
import {
  ArrowLeft,
  ArrowUpCircle,
  BookOpen,
  Bug,
  Check,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Code,
  Download,
  ExternalLink,
  Heart,
  LoaderCircle,
  MessagesSquare,
  Scale,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Markdown } from "@/components/markdown";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { Link, useNavigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { AddonKind } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { NotFound } from "@/routes/not-found";
import {
  AddonIcon,
  CategoryChip,
  compact,
  installedWords,
  PLURAL,
  SINGULAR,
  since,
} from "./shared";

type Project = NonNullable<ReturnType<typeof useProject>["data"]>;
type Version = Project["versions"][number];

function useProject(id: string, kind: AddonKind | null, project: string) {
  const { q } = useMachine();
  return useQuery(q.addonProject(id, kind, project));
}

type Tab = "description" | "gallery" | "versions";

export function AddonPage() {
  const { q } = useMachine();
  const { id, project } = useParams({ strict: false }) as { id: string; project: string };
  const { kind: kindParam } = useSearch({ strict: false }) as {
    kind?: "plugin" | "mod" | "datapack";
  };
  const server = useQuery(q.server(id)).data;
  const kind = (kindParam ?? server?.addon_kinds[0] ?? null) as AddonKind | null;
  const page = useProject(id, kind, project);
  const [tab, setTab] = useState<Tab>("description");

  const back = (
    <Link
      to="/servers/$id/$tab"
      params={{ id, tab: "addons" }}
      className="inline-flex items-center gap-1 self-start text-sm text-muted-foreground hover:text-foreground"
    >
      <ArrowLeft className="size-4" /> {kind ? PLURAL[kind] : "Add-ons"}
    </Link>
  );

  if (page.isPending)
    return (
      <div className="flex w-full max-w-5xl flex-col gap-4 p-6 max-md:px-4">
        {back}
        <Loading />
      </div>
    );
  if (page.isError && page.error instanceof RpcError && page.error.isNotFound) return <NotFound />;
  if (page.isError)
    return (
      <div className="flex w-full max-w-5xl flex-col gap-4 p-6 max-md:px-4">
        {back}
        <Failed error={page.error} retry={() => void page.refetch()} />
      </div>
    );
  const p = page.data;
  const tint = p.color != null ? `#${p.color.toString(16).padStart(6, "0")}` : null;

  return (
    <div className="page-body">
      {back}
      <header
        className="relative overflow-hidden rounded-lg border bg-card"
        style={
          tint ? { backgroundImage: `linear-gradient(135deg, ${tint}22, transparent 55%)` } : {}
        }
      >
        <div className="flex flex-wrap items-start gap-5 p-5">
          <AddonIcon url={p.icon_url} color={p.color} size={84} className="shadow-sm" />
          <div className="min-w-0 flex-1">
            <h1 className="text-2xl font-semibold tracking-tight">{p.title}</h1>
            <p className="text-sm text-muted-foreground">
              by{" "}
              {p.authors
                .map((a) => a.name)
                .slice(0, 3)
                .join(", ") || "unknown"}
            </p>
            <p className="mt-2 max-w-2xl text-pretty">{p.description}</p>
            <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-1.5 text-sm text-muted-foreground">
              <Stat icon={Download} title="Downloads">
                {compact(p.downloads)}
              </Stat>
              <Stat icon={Heart} title="Followers">
                {compact(p.follows)}
              </Stat>
              <span>Updated {since(p.updated)}</span>
              {p.license && (
                <Stat icon={Scale} title="License">
                  {p.license.id.startsWith("LicenseRef") ? p.license.name : p.license.id}
                </Stat>
              )}
            </div>
            {p.categories.length > 0 && (
              <div className="mt-3 flex flex-wrap gap-1.5">
                {p.categories.map((c) => (
                  <CategoryChip key={c} name={c} />
                ))}
              </div>
            )}
          </div>
          <Actions server={id} kind={kind} p={p} />
        </div>
        {p.requires.length > 0 && (
          <div className="flex flex-wrap items-center gap-2 border-t bg-muted/30 px-5 py-2.5 text-sm">
            <span className="text-muted-foreground">Needs</span>
            {p.requires.map((r) => (
              <Link
                key={r.project_id}
                to="/servers/$id/addons/$project"
                params={{ id, project: r.slug || r.project_id }}
                search={{ kind: kind ?? undefined }}
                className="inline-flex items-center gap-1.5 rounded-full border bg-card py-0.5 pr-2.5 pl-0.5 hover:border-brand/50"
              >
                <AddonIcon url={r.icon_url} size={20} className="rounded-full" />
                {r.title}
                {r.installed && <Check className="size-3.5 text-ok-text" aria-label="installed" />}
              </Link>
            ))}
            {!p.installed && p.requires.some((r) => !r.installed) && (
              <span className="text-xs text-muted-foreground">Installed with it.</span>
            )}
          </div>
        )}
      </header>

      <div className="grid gap-6 lg:grid-cols-[1fr_16rem]">
        <div className="flex min-w-0 flex-col gap-4">
          <div role="tablist" aria-label="About it" className="flex gap-1 border-b">
            {(
              [
                ["description", "Description", null],
                ["gallery", "Gallery", p.gallery.length],
                ["versions", "Versions", p.versions.length],
              ] as [Tab, string, number | null][]
            )
              .filter(([t, , n]) => t !== "gallery" || n)
              .map(([t, label, n]) => (
                <button
                  key={t}
                  type="button"
                  role="tab"
                  aria-selected={tab === t}
                  onClick={() => setTab(t)}
                  className={cn(
                    "-mb-px border-b-2 px-3 py-2 font-mono text-[0.6875rem] tracking-[0.05em] uppercase transition-colors duration-150 coarse:py-3",
                    tab === t
                      ? "border-brand text-foreground"
                      : "border-transparent text-muted-foreground hover:text-foreground",
                  )}
                >
                  {label}
                  {n != null && <span className="ml-1.5 text-xs text-muted-foreground">{n}</span>}
                </button>
              ))}
          </div>
          <div role="tabpanel">
            {tab === "description" &&
              (p.body.trim() ? (
                <Markdown text={p.body} />
              ) : (
                <p className="text-sm text-muted-foreground">No description.</p>
              ))}
            {tab === "gallery" && <Gallery images={p.gallery} />}
            {tab === "versions" && <Versions server={id} kind={kind} p={p} />}
          </div>
        </div>
        <Aside p={p} />
      </div>
    </div>
  );
}

function Stat({
  icon: Icon,
  title,
  children,
}: {
  icon: typeof Download;
  title: string;
  children: ReactNode;
}) {
  return (
    <span className="inline-flex items-center gap-1.5" title={title}>
      <Icon className="size-3.5" />
      <span className="sr-only">{title}:</span>
      {children}
    </span>
  );
}

function Actions({ server, kind, p }: { server: string; kind: AddonKind | null; p: Project }) {
  const { raptr } = useMachine();
  const navigate = useNavigate();
  const { confirm } = useConfirm();
  const refresh = [["addons", server]];
  const install = useAction({
    run: (version: string | null) =>
      raptr.call("addons_install", { id: server, kind, project: p.project_id, version }),
    done: (r) => installedWords(p.title, r.installed),
    failed: "Couldn't install it",
    refresh,
  });
  const update = useAction({
    run: (file: string) => raptr.call("addon_update", { id: server, kind, file }),
    done: (r) => r.message,
    failed: "Couldn't update it",
    refresh,
  });
  const toggle = useAction({
    run: (v: { file: string; enabled: boolean }) =>
      raptr.call("addon_set_enabled", { id: server, kind, ...v }),
    done: (r) => r.message,
    refresh,
  });
  const remove = useAction({
    run: (file: string) => raptr.call("addon_remove", { id: server, kind, file, confirm: true }),
    done: (r) => r.message,
    refresh,
    onDone: () => void navigate({ to: "/servers/$id/$tab", params: { id: server, tab: "addons" } }),
  });
  const i = p.installed;

  if (!p.fits)
    return (
      <div className="flex max-w-56 flex-col items-end gap-1 text-right">
        <Button disabled>
          <Download data-icon="inline-start" /> Install
        </Button>
        <span className="inline-flex items-start gap-1 text-xs text-warn-text">
          <TriangleAlert className="mt-0.5 size-3 shrink-0" />
          No version fits this server's game version.
        </span>
      </div>
    );
  if (!i)
    return (
      <div className="flex flex-col items-end gap-1">
        <Button size="lg" onClick={() => install.mutate(null)} disabled={install.isPending}>
          {install.isPending ? (
            <LoaderCircle data-icon="inline-start" className="animate-spin" />
          ) : (
            <Download data-icon="inline-start" />
          )}
          {install.isPending ? "Installing…" : `Install ${kind ? SINGULAR[kind] : ""}`.trim()}
        </Button>
        <span className="text-xs text-muted-foreground">
          {p.versions.find((v) => v.channel === "release")?.number ?? p.versions[0]?.number} · loads
          at the next start
        </span>
      </div>
    );
  return (
    <div className="flex flex-col items-end gap-2">
      <span className="inline-flex items-center gap-1.5 text-sm text-ok-text">
        <Check className="size-4" /> Installed
        <span className="font-mono text-xs text-muted-foreground">{i.version}</span>
      </span>
      <div className="flex items-center gap-2">
        {i.update && (
          <Button size="sm" onClick={() => update.mutate(i.file)} disabled={update.isPending}>
            <ArrowUpCircle data-icon="inline-start" />
            {update.isPending ? "Updating…" : `Update to ${i.update}`}
          </Button>
        )}
        <span className="flex items-center gap-2 text-sm">
          <Switch
            checked={i.enabled}
            onCheckedChange={(enabled) => toggle.mutate({ file: i.file, enabled })}
            aria-label={`${p.title} on`}
          />
          {i.enabled ? "On" : "Off"}
        </span>
        <Button
          size="icon-sm"
          variant="ghost"
          aria-label={`Remove ${p.title}`}
          onClick={async () => {
            const ok = await confirm({
              title: `Remove ${p.title}?`,
              description: "It goes to the server's trash, so you can get it back for 7 days.",
              confirm: "Remove",
              destructive: true,
            });
            if (ok) remove.mutate(i.file);
          }}
        >
          <Trash2 />
        </Button>
      </div>
    </div>
  );
}

function Gallery({ images }: { images: Project["gallery"] }) {
  const [open, setOpen] = useState<number | null>(null);
  const shown = open == null ? null : images[open];
  const step = (by: number) =>
    setOpen((i) => (i == null ? i : (i + by + images.length) % images.length));
  return (
    <>
      <ul className="grid gap-3 sm:grid-cols-2">
        {images.map((img, i) => (
          <li key={img.url}>
            <button
              type="button"
              onClick={() => setOpen(i)}
              className="group block w-full overflow-hidden rounded-lg border bg-sunken text-left"
            >
              <img
                src={img.url}
                alt={img.title ?? ""}
                loading="lazy"
                referrerPolicy="no-referrer"
                className="aspect-video w-full object-cover"
              />
              {(img.title || img.description) && (
                <span className="block px-3 py-2">
                  {img.title && <span className="block text-sm font-medium">{img.title}</span>}
                  {img.description && (
                    <span className="block text-xs text-muted-foreground">{img.description}</span>
                  )}
                </span>
              )}
            </button>
          </li>
        ))}
      </ul>
      {shown && (
        <Dialog open onOpenChange={(o) => !o && setOpen(null)}>
          <DialogContent
            className="sm:max-w-5xl"
            onKeyDown={(e) => {
              if (e.key === "ArrowRight") step(1);
              if (e.key === "ArrowLeft") step(-1);
            }}
          >
            <DialogTitle>{shown.title ?? "Picture"}</DialogTitle>
            <div className="relative">
              <img
                src={shown.url}
                alt={shown.title ?? ""}
                referrerPolicy="no-referrer"
                className="max-h-[70vh] w-full rounded-md object-contain"
              />
              {images.length > 1 && (
                <>
                  <Button
                    variant="outline"
                    size="icon"
                    aria-label="Previous picture"
                    className="absolute top-1/2 left-2 -translate-y-1/2"
                    onClick={() => step(-1)}
                  >
                    <ChevronLeft />
                  </Button>
                  <Button
                    variant="outline"
                    size="icon"
                    aria-label="Next picture"
                    className="absolute top-1/2 right-2 -translate-y-1/2"
                    onClick={() => step(1)}
                  >
                    <ChevronRight />
                  </Button>
                </>
              )}
            </div>
            {shown.description && (
              <p className="text-sm text-muted-foreground">{shown.description}</p>
            )}
          </DialogContent>
        </Dialog>
      )}
    </>
  );
}

function Versions({ server, kind, p }: { server: string; kind: AddonKind | null; p: Project }) {
  const { raptr } = useMachine();
  const [open, setOpen] = useState<string | null>(p.versions[0]?.id ?? null);
  const install = useAction({
    run: (version: string) =>
      raptr.call("addons_install", { id: server, kind, project: p.project_id, version }),
    done: (r) => installedWords(p.title, r.installed),
    failed: "Couldn't install it",
    refresh: [["addons", server]],
  });
  if (p.versions.length === 0)
    return (
      <p className="text-sm text-muted-foreground">
        No version fits this server's game version and loader.
      </p>
    );
  return (
    <ul className="divide-y rounded-lg border bg-card">
      {p.versions.map((v) => (
        <VersionRow
          key={v.id}
          v={v}
          current={p.installed?.version === v.number}
          open={open === v.id}
          onOpen={() => setOpen(open === v.id ? null : v.id)}
          installing={install.isPending && install.variables === v.id}
          onInstall={() => install.mutate(v.id)}
          replaces={!!p.installed}
        />
      ))}
    </ul>
  );
}

function VersionRow({
  v,
  current,
  open,
  onOpen,
  installing,
  onInstall,
  replaces,
}: {
  v: Version;
  current: boolean;
  open: boolean;
  onOpen: () => void;
  installing: boolean;
  onInstall: () => void;
  replaces: boolean;
}) {
  return (
    <li>
      <div className="flex flex-wrap items-center gap-3 px-4 py-2.5">
        <button
          type="button"
          onClick={onOpen}
          aria-expanded={open}
          className="flex min-w-0 flex-1 items-center gap-2 text-left"
        >
          <ChevronDown
            className={cn(
              "size-4 shrink-0 text-muted-foreground transition-transform",
              !open && "-rotate-90",
            )}
          />
          <span className="font-mono text-sm">{v.number}</span>
          {v.channel !== "release" && (
            <Badge
              variant="outline"
              className={cn(
                "uppercase",
                v.channel === "beta" ? "text-warn-text" : "text-danger-text",
              )}
            >
              {v.channel}
            </Badge>
          )}
          <span className="truncate text-xs text-muted-foreground">
            {since(v.published)} · {compact(v.downloads)} downloads ·{" "}
            {v.game_versions.slice(0, 3).join(", ")}
          </span>
        </button>
        {current ? (
          <span className="inline-flex items-center gap-1 text-xs text-ok-text">
            <Check className="size-3.5" /> Installed
          </span>
        ) : (
          <Button size="sm" variant="outline" onClick={onInstall} disabled={installing}>
            {installing ? "Installing…" : replaces ? "Switch to this" : "Install"}
          </Button>
        )}
      </div>
      {open && (
        <div className="border-t bg-muted/20 px-4 py-3 pl-10">
          {v.changelog?.trim() ? (
            <Markdown text={v.changelog} />
          ) : (
            <p className="text-sm text-muted-foreground">No changelog.</p>
          )}
        </div>
      )}
    </li>
  );
}

function Aside({ p }: { p: Project }) {
  const links: { label: string; url: string | null; icon: typeof Code }[] = [
    { label: "Modrinth page", url: p.links.page, icon: ExternalLink },
    { label: "Source code", url: p.links.source, icon: Code },
    { label: "Report a problem", url: p.links.issues, icon: Bug },
    { label: "Wiki", url: p.links.wiki, icon: BookOpen },
    { label: "Discord", url: p.links.discord, icon: MessagesSquare },
  ];
  return (
    <aside className="flex flex-col gap-5 text-sm">
      <Box title="Links">
        <ul className="flex flex-col gap-1">
          {links
            .filter((l) => l.url)
            .map((l) => (
              <li key={l.label}>
                <a
                  href={l.url ?? undefined}
                  target="_blank"
                  rel="noopener noreferrer"
                  className="inline-flex items-center gap-2 text-muted-foreground hover:text-foreground"
                >
                  <l.icon className="size-3.5" /> {l.label}
                </a>
              </li>
            ))}
          {p.links.donate.map((d) => (
            <li key={d.url}>
              <a
                href={d.url}
                target="_blank"
                rel="noopener noreferrer"
                className="inline-flex items-center gap-2 text-muted-foreground hover:text-foreground"
              >
                <Heart className="size-3.5" /> Support on {d.platform}
              </a>
            </li>
          ))}
        </ul>
      </Box>
      {p.authors.length > 0 && (
        <Box title="People">
          <ul className="flex flex-col gap-2">
            {p.authors.map((a) => (
              <li key={a.name} className="flex items-center gap-2">
                {a.avatar_url ? (
                  <img
                    src={a.avatar_url}
                    alt=""
                    referrerPolicy="no-referrer"
                    className="size-6 rounded-full bg-muted"
                  />
                ) : (
                  <span className="grid size-6 place-items-center rounded-full bg-muted text-[0.6875rem] font-medium uppercase">
                    {a.name.slice(0, 1)}
                  </span>
                )}
                <span className="min-w-0">
                  <span className="block truncate">{a.name}</span>
                  <span className="block text-xs text-muted-foreground">{a.role}</span>
                </span>
              </li>
            ))}
          </ul>
        </Box>
      )}
      <Box title="Details">
        <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-xs">
          {p.license && (
            <>
              <dt className="text-muted-foreground">License</dt>
              <dd>
                {p.license.url ? (
                  <a
                    href={p.license.url}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="hover:underline"
                  >
                    {p.license.name || p.license.id}
                  </a>
                ) : (
                  p.license.name || p.license.id
                )}
              </dd>
            </>
          )}
          <dt className="text-muted-foreground">Published</dt>
          <dd>{new Date(p.published).toLocaleDateString(undefined, { dateStyle: "medium" })}</dd>
          <dt className="text-muted-foreground">Updated</dt>
          <dd>{new Date(p.updated).toLocaleDateString(undefined, { dateStyle: "medium" })}</dd>
          <dt className="text-muted-foreground">Project</dt>
          <dd className="truncate font-mono">{p.slug}</dd>
        </dl>
      </Box>
    </aside>
  );
}

function Box({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      <h2 className="font-mono text-[0.6875rem] tracking-[0.08em] text-muted-foreground uppercase">
        {title}
      </h2>
      {children}
    </section>
  );
}
