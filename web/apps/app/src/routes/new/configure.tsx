// Configure a new server: its name, version and settings, memory, ports and where it
// runs (Advanced) and the EULA when there is one.
import { useQuery } from "@tanstack/react-query";
import { ArrowLeft, ChevronDown, ExternalLink } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { CheckRow, Field, Select } from "@/components/form";
import { PageHeader } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { askText, needsConfirm } from "@/lib/actions";
import { useMachine } from "@/lib/machine";
import { toggleOf } from "@/lib/toggle";
import { useAction } from "@/lib/use-action";
import type { Entry, Preset } from "../new";

type Runtime = "native" | "container";
type Variable = Entry["variables"][number];

// Memory, ports and what the egg marks advanced wait under Advanced (unless one must be
// filled).
const tucked = (v: Variable) =>
  !(v.required && !v.default) && (v.advanced || /^(MEMORY|.*PORT)$/.test(v.key));
// Words for variables whose egg label says less than it could.
const LABELS: Record<string, string> = { MOTD: "Message in the server list" };

// The owner's Minecraft name, remembered for the next whitelist preset (this browser only).
const OWNER_KEY = "raptr.minecraft-name";
function rememberedOwner(): string {
  try {
    return localStorage.getItem(OWNER_KEY) ?? "";
  } catch {
    return "";
  }
}
function rememberOwner(name: string) {
  try {
    if (name) localStorage.setItem(OWNER_KEY, name);
  } catch {
    // Storage is off: they type it again next time.
  }
}

/** Minecraft: Java Edition names, typed with commas or spaces between them. */
export function playerNames(text: string): string[] {
  const names = text.split(/[\s,;]+/).filter(Boolean);
  return names.filter((n, i) => names.findIndex((m) => m.toLowerCase() === n.toLowerCase()) === i);
}
const NAME = /^[A-Za-z0-9_]{3,16}$/;

export function Configure({
  entry,
  preset,
  onBack,
  onCreated,
}: {
  entry: Entry;
  preset?: Preset;
  onBack: () => void;
  onCreated: (id: string) => void;
}) {
  const { raptr, q } = useMachine();
  const [name, setName] = useState(preset?.name ?? entry.name);
  const [runtime, setRuntime] = useState<Runtime | "auto">("auto");
  const [unstable, setUnstable] = useState(false);
  const [version, setVersion] = useState("");
  const [values, setValues] = useState<Record<string, string>>({});
  const [eula, setEula] = useState(false);
  const [advanced, setAdvanced] = useState(false);
  // A preset that turns the whitelist on asks who may join, or nobody could.
  const asksPlayers = preset?.whitelist === true;
  const [owner, setOwner] = useState(rememberedOwner);
  const [friends, setFriends] = useState("");
  const ownerName = owner.trim();
  const friendNames = playerNames(friends);
  const badNames = asksPlayers
    ? [...(ownerName ? [ownerName] : []), ...friendNames].filter((n) => !NAME.test(n))
    : [];

  // Versions come from the egg as it runs natively; in a container the egg picks.
  const listsVersions = entry.has_versions && runtime !== "container";
  const versions = useQuery({ ...q.versions(entry.egg, unstable), enabled: listsVersions });
  // A version picked from a list that's since changed (pre-releases off) doesn't count.
  const listed = versions.data?.some((v) => v.id === version) ?? false;
  const chosenVersion =
    (listed ? version : "") ||
    versions.data?.find((v) => v.stable)?.id ||
    versions.data?.[0]?.id ||
    "";

  const { confirm } = useConfirm();
  const create = useAction({
    run: async () => {
      const params = {
        name: name.trim(),
        ...(preset ? { preset: preset.preset } : { egg: entry.egg }),
        version: listsVersions ? chosenVersion || null : null,
        values: Object.fromEntries(Object.entries(values).filter(([, v]) => v !== "")),
        accept_eula: eula,
        runtime: runtime === "auto" ? null : runtime,
        ...(asksPlayers ? { whitelist: friendNames, operators: ownerName ? [ownerName] : [] } : {}),
      };
      try {
        return await raptr.call("create_server", params);
      } catch (e) {
        // An imported egg running on this computer: show what it runs, and ask.
        if (!needsConfirm(e)) throw e;
        const yes = await confirm({
          title: "Run this egg on your computer?",
          description: askText(e),
          confirm: "I trust it",
        });
        if (!yes) throw new Error("Not made: the egg wasn't trusted to run on this computer.");
        return raptr.call("create_server", { ...params, confirm: true });
      }
    },
    failed: "Couldn't make the server",
    done: () => `${name.trim()} is installing`,
    refresh: [["servers"]],
    onDone: (r) => {
      if (asksPlayers) rememberOwner(ownerName);
      onCreated(r.id);
    },
  });

  const missing = entry.variables.filter((v) => v.required && !(values[v.key] ?? v.default));
  const ready =
    name.trim() !== "" && (!entry.eula || eula) && missing.length === 0 && badNames.length === 0;

  function submit(e: FormEvent) {
    e.preventDefault();
    if (ready) create.mutate();
  }

  const variable = (v: Variable) => {
    const toggle = toggleOf(v.options);
    if (toggle)
      return (
        <CheckRow
          key={v.key}
          checked={(values[v.key] ?? v.default) === toggle.on}
          onChange={(on) => setValues({ ...values, [v.key]: on ? toggle.on : toggle.off })}
        >
          <span className="font-medium">{LABELS[v.key] ?? v.label}</span>
          {v.help && (
            <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">{v.help}</span>
          )}
        </CheckRow>
      );
    return (
      <Field key={v.key} label={LABELS[v.key] ?? v.label} htmlFor={`v-${v.key}`} help={v.help}>
        {v.options && v.options.length > 0 ? (
          <Select
            id={`v-${v.key}`}
            value={values[v.key] ?? v.default}
            onChange={(e) => setValues({ ...values, [v.key]: e.target.value })}
          >
            {v.options.map((o) => (
              <option key={o}>{o}</option>
            ))}
          </Select>
        ) : (
          <Input
            id={`v-${v.key}`}
            type={v.kind === "text" ? "text" : "number"}
            min={v.min ?? (v.kind === "port" ? 1 : undefined)}
            max={v.max ?? (v.kind === "port" ? 65535 : undefined)}
            placeholder={v.default}
            value={values[v.key] ?? ""}
            required={v.required && !v.default}
            onChange={(e) => setValues({ ...values, [v.key]: e.target.value })}
            className={v.kind === "text" ? undefined : "font-mono"}
          />
        )}
      </Field>
    );
  };

  return (
    <form onSubmit={submit} className="flex max-w-2xl flex-col gap-6">
      <div>
        <Button type="button" variant="ghost" size="sm" onClick={onBack} className="-ml-2">
          <ArrowLeft data-icon="inline-start" /> Back
        </Button>
      </div>
      <PageHeader
        eyebrow={preset ? `Preset · ${entry.name}` : undefined}
        title={preset?.name ?? entry.name}
      >
        {preset?.description ?? entry.description}
      </PageHeader>

      <Field label="Name" htmlFor="name" help="What it's called in Raptr. You can change it later.">
        <Input
          id="name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          maxLength={60}
          required
        />
      </Field>

      {asksPlayers && (
        <fieldset className="flex flex-col gap-4 rounded-lg border p-4">
          <legend className="px-1 text-sm font-medium">Who can join</legend>
          <p className="-mt-1 text-xs text-pretty text-muted-foreground">
            The whitelist is on, so only these players can join. You can add more later in Players.
          </p>
          <Field
            label="Your Minecraft name"
            htmlFor="owner"
            help="You can join and run commands as an operator. Leave it empty if you won't play."
          >
            <Input
              id="owner"
              value={owner}
              onChange={(e) => setOwner(e.target.value)}
              maxLength={16}
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="font-mono"
            />
          </Field>
          <Field
            label="Friends"
            htmlFor="friends"
            help="Their Minecraft names, with commas or spaces between them."
            error={
              badNames.length > 0
                ? `${badNames.join(", ")} ${badNames.length === 1 ? "isn't a Minecraft name" : "aren't Minecraft names"}: 3 to 16 letters, digits or _.`
                : undefined
            }
          >
            <Input
              id="friends"
              value={friends}
              onChange={(e) => setFriends(e.target.value)}
              placeholder="Alex, Steve"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="font-mono"
            />
          </Field>
        </fieldset>
      )}

      {listsVersions && (
        <Field
          label="Version"
          htmlFor="version"
          help={
            versions.isError
              ? "Couldn't load the versions; the newest stable one is used."
              : undefined
          }
        >
          <div className="flex items-center gap-3">
            <Select
              id="version"
              value={chosenVersion}
              onChange={(e) => setVersion(e.target.value)}
              disabled={versions.isPending}
            >
              {versions.isPending && <option>Loading…</option>}
              {versions.data?.map((v) => (
                <option key={v.id} value={v.id}>
                  {v.id}
                  {v.stable ? "" : " (pre-release)"}
                </option>
              ))}
            </Select>
            <CheckRow
              checked={unstable}
              onChange={setUnstable}
              className="shrink-0 items-center text-muted-foreground"
            >
              Pre-releases
            </CheckRow>
          </div>
        </Field>
      )}

      {entry.variables.filter((v) => !tucked(v)).map(variable)}

      {(entry.runs.length > 1 || entry.variables.some(tucked)) && (
        <div className="rounded-lg border">
          <button
            type="button"
            onClick={() => setAdvanced(!advanced)}
            aria-expanded={advanced}
            className="flex w-full items-center justify-between px-4 py-3 text-sm font-medium"
          >
            Advanced
            <ChevronDown className={advanced ? "size-4 rotate-180" : "size-4"} />
          </button>
          {advanced && (
            <div className="flex flex-col gap-6 border-t px-4 py-4">
              {entry.variables.filter(tucked).map(variable)}
              {entry.runs.length > 1 && (
                <Field
                  label="Run in"
                  htmlFor="runtime"
                  help={
                    entry.imported
                      ? "Automatic runs an imported egg in its container. On this computer, its own commands run as you. A container needs Docker, Podman, OrbStack or similar."
                      : "Automatic runs it on this computer directly, or in a container when you prefer containers (Settings). A container needs Docker, Podman, OrbStack or similar."
                  }
                >
                  <Select
                    id="runtime"
                    value={runtime}
                    onChange={(e) => setRuntime(e.target.value as Runtime | "auto")}
                  >
                    <option value="auto">Automatic</option>
                    <option value="native">This computer</option>
                    <option value="container">A container</option>
                  </Select>
                </Field>
              )}
            </div>
          )}
        </div>
      )}

      {entry.eula && (
        <CheckRow checked={eula} onChange={setEula} className="rounded-lg border bg-card p-4">
          <span>
            I agree to the{" "}
            <a
              href={entry.eula.url}
              target="_blank"
              rel="noreferrer"
              className="inline-flex items-center gap-0.5 text-brand underline-offset-4 hover:underline"
            >
              {entry.eula.title} <ExternalLink className="size-3" />
            </a>
          </span>
        </CheckRow>
      )}

      <div className="flex items-center gap-3">
        <Button type="submit" size="lg" disabled={!ready || create.isPending}>
          {create.isPending ? "Making it…" : "Make the server"}
        </Button>
        <p className="text-xs text-muted-foreground">
          It downloads and installs in the background.
        </p>
      </div>
    </form>
  );
}
