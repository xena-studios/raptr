// A Minecraft server's config: the optimizer that tunes it for how it's played, every
// server.properties setting in plain words, and its other config files a click from
// the editor.
import { useQuery } from "@tanstack/react-query";
import { FileCog, FolderCog, Gauge, RotateCcw, Search, Sparkles, X } from "lucide-react";
import { useMemo, useState } from "react";
import { Failed, Loading } from "@/components/empty";
import { NativeNotice } from "@/components/native-notice";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useNativeLocked } from "@/lib/caller";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { has } from "../tabs";
import { GROUPS, SETTINGS, type Setting, settingFor } from "./catalog";
import GameConfig from "./game-config";
import { PropertyRow, SaveBar, useDraft } from "./properties-form";
import { type Mode, Optimizer } from "./tuning/optimizer";
import { describeAnswers } from "./tuning/plan";
import { useAnswers } from "./tuning/store";
import { useServerProperties } from "./use-config";

export default function ConfigTab({ server }: { server: ServerDetails }) {
  const locked = useNativeLocked()(server.id);
  return (
    <>
      {locked && <NativeNotice className="mx-6 mt-6" />}
      {has(server, "properties") ? (
        <MinecraftConfig server={server} />
      ) : (
        <GameConfig server={server} />
      )}
    </>
  );
}

function MinecraftConfig({ server }: { server: ServerDetails }) {
  const props = useServerProperties(server);
  const draft = useDraft(props.values);
  const [needle, setNeedle] = useState("");
  const [optimizing, setOptimizing] = useState<Mode | null>(null);
  const answers = useAnswers(server.id);

  const groups = useMemo(() => {
    const values = props.values;
    const shown: Setting[] = [];
    const seen = new Set<string>();
    for (const s of SETTINGS)
      if (values ? values.has(s.key) : s.core) {
        shown.push(s);
        seen.add(s.key);
      }
    for (const [key, value] of values ?? []) if (!seen.has(key)) shown.push(settingFor(key, value));
    const n = needle.trim().toLowerCase();
    const match = (s: Setting) =>
      !n ||
      s.label.toLowerCase().includes(n) ||
      s.key.includes(n) ||
      s.help?.toLowerCase().includes(n);
    return GROUPS.map((g) => ({
      ...g,
      settings: shown.filter((s) => s.group === g.id && match(s)),
    })).filter((g) => g.settings.length);
  }, [props.values, needle]);

  if (props.file.isPending)
    return (
      <div className="p-6">
        <Loading />
      </div>
    );
  if (props.file.isError)
    return (
      <div className="p-6">
        <Failed error={props.file.error} retry={() => void props.file.refetch()} />
      </div>
    );

  const missing = props.file.data.text === null;

  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-10 p-6">
      {has(server, "tuning") && <OptimizeCard server={server} onOpen={setOptimizing} />}

      <Section
        title="Server settings"
        description={
          missing
            ? "The server writes server.properties at its first start. What you save here is used from then."
            : "Everything in server.properties. Saved changes are used from the next start."
        }
        actions={<OpenFile server={server} path="server.properties" label="Open the file" />}
      >
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            value={needle}
            onChange={(e) => setNeedle(e.target.value)}
            placeholder="Find a setting"
            aria-label="Find a setting"
            className="pl-8"
          />
          {needle && (
            <button
              type="button"
              className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
              onClick={() => setNeedle("")}
              aria-label="Clear"
            >
              <X className="size-3.5" />
            </button>
          )}
        </div>
        {groups.length === 0 && (
          <p className="py-6 text-center text-sm text-muted-foreground">
            No setting matches “{needle}”.
          </p>
        )}
        {groups.map((g) => (
          <div key={g.id} className="rounded-lg border bg-card">
            <div className="border-b px-4 py-2.5">
              <h3 className="text-sm font-medium">{g.title}</h3>
              <p className="text-xs text-muted-foreground">{g.description}</p>
            </div>
            <div className="divide-y px-4">
              {g.settings.map((s) => (
                <PropertyRow key={s.key} server={server} setting={s} draft={draft} showKey />
              ))}
            </div>
          </div>
        ))}
      </Section>

      <ConfigFiles server={server} />

      <SaveBar
        sticky
        draft={draft}
        saving={props.saving}
        onSave={async () => {
          if (await props.save(draft.changes, "Settings saved")) draft.reset();
        }}
      />

      <Optimizer
        server={server}
        mode={optimizing}
        initial={answers}
        onClose={() => setOptimizing(null)}
      />
    </div>
  );
}

/** What the optimizer does, what the server is tuned for, and the way in. */
function OptimizeCard({ server, onOpen }: { server: ServerDetails; onOpen: (m: Mode) => void }) {
  const answers = useAnswers(server.id);
  return (
    <section className="relative overflow-hidden rounded-xl border bg-card">
      <div className="flex flex-wrap items-center gap-5 p-5">
        <span className="grid size-12 shrink-0 place-items-center rounded-lg bg-brand-wash text-brand">
          <Gauge className="size-6" />
        </span>
        <div className="min-w-0 flex-1">
          <p className="font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
            Optimize
          </p>
          <h2 className="mt-0.5 text-base font-semibold tracking-tight">
            {answers
              ? `Tuned for ${describeAnswers(answers).toLowerCase()}`
              : "Tune it for how it's played"}
          </h2>
          <p className="mt-1 max-w-xl text-sm text-pretty text-muted-foreground">
            {answers
              ? "Changed the server, or how it's played? Answer again and see what changes."
              : "Answer a few questions and Raptr suggests changes to make it run smoother. You see every change, and why, before anything is saved."}
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {answers && (
            <Button variant="ghost" size="sm" onClick={() => onOpen("defaults")}>
              <RotateCcw data-icon="inline-start" /> Defaults
            </Button>
          )}
          <Button onClick={() => onOpen("ask")} size="sm" variant={answers ? "outline" : "default"}>
            <Sparkles data-icon="inline-start" /> {answers ? "Tune again" : "Tune it"}
          </Button>
        </div>
      </div>
    </section>
  );
}

function OpenFile({ server, path, label }: { server: ServerDetails; path: string; label: string }) {
  return (
    <Button
      nativeButton={false}
      variant="outline"
      size="sm"
      render={
        <Link
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: "files" }}
          search={{ file: path }}
        />
      }
    >
      <FileCog data-icon="inline-start" /> {label}
    </Button>
  );
}

/** The server's other config files, as they turn up: what each is for, and Edit. */
const KNOWN: { path: string; what: string }[] = [
  { path: "server.properties", what: "Minecraft's own settings (all of them are above)." },
  { path: "bukkit.yml", what: "Spawn limits, how often things happen, chunk unloading." },
  { path: "spigot.yml", what: "When far-off mobs sleep, item merging, how far things are seen." },
  {
    path: "config/paper-global.yml",
    what: "Paper, for the whole server: chunk loading, proxies, messages.",
  },
  {
    path: "config/paper-world-defaults.yml",
    what: "Paper, for every world: entities, redstone, explosions, anti-xray.",
  },
  { path: "purpur.yml", what: "Purpur's gameplay settings: rideable mobs, mob behaviour, tweaks." },
  { path: "pufferfish.yml", what: "Pufferfish's performance settings." },
  { path: "leaves.yml", what: "Leaves' settings." },
  { path: "commands.yml", what: "Command aliases." },
  {
    path: "permissions.yml",
    what: "Bukkit permission groups (most servers use a plugin instead).",
  },
  { path: "help.yml", what: "What /help shows." },
  { path: "eula.txt", what: "Minecraft's EULA, accepted when the server was made." },
];

function ConfigFiles({ server }: { server: ServerDetails }) {
  const { q } = useMachine();
  const root = useQuery(q.files(server.id, ""));
  const config = useQuery({
    ...q.files(server.id, "config"),
    enabled: root.data?.some((f) => f.path === "config") ?? false,
  });
  const here = new Set([...(root.data ?? []), ...(config.data ?? [])].map((f) => f.path));
  const files = KNOWN.filter((f) => here.has(f.path));
  const folders = [
    { path: "plugins", what: "Each plugin's settings are in its own folder." },
    { path: "config", what: "Mods' settings, and Paper's." },
  ].filter((f) => here.has(f.path));
  if (!root.isSuccess || (!files.length && !folders.length)) return null;
  return (
    <Section
      title="Config files"
      description="Open one in the editor. Changes are used from the next start."
    >
      <ul className="grid gap-2 sm:grid-cols-2">
        {files.map((f) => (
          <li key={f.path}>
            <Link
              to="/servers/$id/$tab"
              params={{ id: server.id, tab: "files" }}
              search={{ file: f.path }}
              className="group flex h-full items-start gap-3 rounded-lg border bg-card p-3 transition-colors hover:border-brand/50"
            >
              <FileCog className="mt-0.5 size-4 shrink-0 text-muted-foreground group-hover:text-brand" />
              <span className="min-w-0">
                <span className="block truncate font-mono text-xs font-medium">{f.path}</span>
                <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                  {f.what}
                </span>
              </span>
            </Link>
          </li>
        ))}
        {folders.map((f) => (
          <li key={f.path}>
            <Link
              to="/servers/$id/$tab"
              params={{ id: server.id, tab: "files" }}
              search={{ dir: f.path }}
              className="group flex h-full items-start gap-3 rounded-lg border border-dashed bg-card p-3 transition-colors hover:border-brand/50"
            >
              <FolderCog className="mt-0.5 size-4 shrink-0 text-muted-foreground group-hover:text-brand" />
              <span className="min-w-0">
                <span className="block truncate font-mono text-xs font-medium">{f.path}/</span>
                <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                  {f.what}
                </span>
              </span>
            </Link>
          </li>
        ))}
      </ul>
    </Section>
  );
}
