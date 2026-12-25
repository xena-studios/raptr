// The server's blueprint: link one (find its servers, pick this one, see what a first
// sync does), and once linked, where it comes from, whether it follows its branch or is
// pinned, its last sync, what happens on new changes, its secrets, its history (and
// rolling back), taking what another server runs, its network (the other servers on the
// same blueprint, started and stopped together), the databases it shares, dev mode for a
// folder, and unlinking.
import type { BlueprintReleasesResult, BlueprintStatusResult } from "@raptr/protocol";
import { useMutation, useQueries, useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  ArrowDownToLine,
  Bell,
  ChevronRight,
  Code,
  Database,
  GitBranch,
  GitCommitHorizontal,
  KeyRound,
  Layers,
  Pin,
  Play,
  RefreshCw,
  RotateCw,
  ShieldCheck,
  SlidersHorizontal,
  Square,
} from "lucide-react";
import { type ReactNode, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { CheckRow, Field, Select } from "@/components/form";
import { GitHubSignIn } from "@/components/github-sign-in";
import { StateDot } from "@/components/state";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { ago } from "@/lib/format";
import { Link } from "@/lib/link";
import { useCan, useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { lookAgain, SecretInput, SyncDialog, shortCommit, useBlueprint } from "../blueprint";
import { Part, Row } from "./shared";

const UNLINKED: BlueprintStatusResult = {
  linked: false,
  repo: null,
  ref: null,
  path: null,
  server: null,
  sync_before_start: false,
  sync_at_next_start: false,
  synced: null,
  pinned: null,
  auto: "notify",
  latest: null,
  behind: false,
  dev: false,
  trusted: false,
  profile: null,
  problem: null,
  databases: [],
};

/** "owner/repo" for a GitHub link; anything else as it is. */
export function repoName(repo: string): string {
  const m = repo.match(/^(?:https?:\/\/)?github\.com\/([^/]+\/[^/]+?)(?:\.git)?\/?$/i);
  return m?.[1] ?? repo;
}

/** A blueprint in a folder on this computer (not a Git link): only these have dev mode. */
export function isFolder(repo: string | null): boolean {
  return !!repo && (repo.startsWith("/") || repo.startsWith("~"));
}

export function BlueprintPart({ server }: { server: ServerDetails }) {
  const machine = useMachine();
  const can = useCan();
  const id = server.id;
  const { status, preview } = useBlueprint(id);
  const [linking, setLinking] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [saving, setSaving] = useState(false);
  const b = status.data;
  const openSync = () => {
    lookAgain(machine, id);
    setSyncing(true);
  };

  return (
    <Part
      id="blueprint"
      title="Blueprint"
      description="Keep this server's files and plugins in sync with a blueprint in Git."
      actions={
        b?.linked && (
          <Button variant="outline" size="sm" onClick={openSync}>
            <RefreshCw data-icon="inline-start" /> Check for changes
          </Button>
        )
      }
    >
      {!b ? (
        <div className="h-16 rounded-lg border bg-card" />
      ) : b.linked ? (
        <Linked
          server={server}
          b={b}
          secrets={preview.data?.secrets ?? []}
          profiles={preview.data?.profiles ?? []}
          onSync={openSync}
        />
      ) : (
        <div className="flex flex-wrap items-center gap-x-4 gap-y-3 rounded-lg border bg-card px-4 py-3.5">
          <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
            <Layers className="size-4" />
          </span>
          <p className="min-w-48 flex-1 text-xs text-pretty text-muted-foreground">
            A blueprint describes a server's files, plugins and settings. Link one and Raptr brings
            this server in line with it, whenever you like.
          </p>
          <div className="flex gap-2">
            {can("blueprint_save") && (
              <Button variant="ghost" onClick={() => setSaving(true)}>
                Save as blueprint
              </Button>
            )}
            <Button variant="outline" onClick={() => setLinking(true)}>
              Link a blueprint
            </Button>
          </div>
        </div>
      )}
      {saving && <SaveDialog server={server} onClose={() => setSaving(false)} />}
      {linking && (
        <LinkDialog
          id={id}
          onClose={() => setLinking(false)}
          onLinked={() => {
            setLinking(false);
            setSyncing(true);
          }}
        />
      )}
      <SyncDialog server={server} open={syncing} onClose={() => setSyncing(false)} />
    </Part>
  );
}

type Auto = BlueprintStatusResult["auto"];

const AUTO: { value: Auto; label: string }[] = [
  { value: "off", label: "Do nothing" },
  { value: "notify", label: "Let me know" },
  { value: "next_start", label: "Sync at next start" },
];

/** How many syncs the history shows before "Show all". */
const RECENT = 5;

function Linked({
  server,
  b,
  secrets,
  profiles,
  onSync,
}: {
  server: ServerDetails;
  b: BlueprintStatusResult;
  secrets: { name: string; ask: string | null; generate: boolean; set: boolean }[];
  /** The blueprint's profiles, as of the last look at it. */
  profiles: string[];
  /** Opens the sync preview, looking at the blueprint again. */
  onSync: () => void;
}) {
  const { raptr, q, queryClient } = useMachine();
  const can = useCan();
  const id = server.id;
  const { confirm } = useConfirm();
  const settings = useAction({
    run: (change: { sync_before_start?: boolean; auto?: Auto }) =>
      raptr.call("blueprint_settings", { id, ...change }),
    failed: "Couldn't change it",
    onDone: (r) => queryClient.setQueryData(q.blueprint(id).queryKey, r),
  });
  // Another profile changes what a sync brings (memory, Java settings, port), so the
  // preview opens.
  const profile = useAction({
    run: (name: string) => raptr.call("blueprint_settings", { id, profile: name }),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.blueprint(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
      onSync();
    },
  });
  // The link's own profile stays in the list even when the blueprint dropped it, so
  // it can be seen and changed.
  const profileChoices =
    b.profile && !profiles.includes(b.profile) ? [b.profile, ...profiles] : profiles;
  // Pinning or following again changes what a sync brings, so the preview opens.
  const pin = useAction({
    run: (commit: string | null) => raptr.call("blueprint_pin", { id, commit }),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.blueprint(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
      onSync();
    },
  });
  const trust = useAction({
    run: (on: boolean) => raptr.call("blueprint_trust", { id, trusted: on, confirm: true }),
    done: (_, on) => (on ? "Trusted the blueprint" : "Stopped trusting the blueprint"),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.blueprint(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
    },
  });
  const dev = useAction({
    run: (on: boolean) => raptr.call("blueprint_dev", { id, on }),
    done: (_, on) => (on ? "Dev mode is on" : "Dev mode is off"),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.blueprint(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
    },
  });
  const unlink = useAction({
    run: () => raptr.call("blueprint_unlink", { id }),
    done: (r) => r.message,
    failed: "Couldn't unlink it",
    onDone: () => {
      queryClient.removeQueries({ queryKey: ["blueprint", id, "preview"] });
      queryClient.removeQueries({ queryKey: ["blueprint", id, "releases"] });
      queryClient.setQueryData(q.blueprint(id).queryKey, UNLINKED);
    },
  });
  const where = [b.path, b.server && `server ${b.server}`].filter(Boolean).join(" · ");
  const branch = b.ref ? <span className="font-mono">{b.ref}</span> : "its main branch";

  return (
    <>
      {b.problem && (
        <div
          role="status"
          className="flex items-start gap-3 rounded-lg border border-warn/40 bg-warn-wash px-4 py-3"
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0 text-warn-text" aria-hidden="true" />
          <p className="min-w-0 flex-1 text-sm text-pretty">
            Raptr can't look for new changes. {b.problem}
          </p>
          <Button variant="outline" size="sm" onClick={onSync}>
            Try again
          </Button>
        </div>
      )}
      {/github\.com[/:]/i.test(b.repo ?? "") && <GitHubSignIn onConnected={onSync} />}
      {b.behind && !b.pinned && (
        <div
          role="status"
          className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg border bg-card px-4 py-3"
        >
          <span className="size-2 shrink-0 rounded-full bg-primary" aria-hidden="true" />
          <p className="min-w-48 flex-1 text-sm">
            New changes on {branch}
            {b.latest && (
              <span className="ml-2 font-mono text-xs text-muted-foreground">
                {shortCommit(b.latest)}
              </span>
            )}
          </p>
          <Button variant="outline" size="sm" onClick={onSync}>
            See changes
          </Button>
        </div>
      )}
      <div className="divide-y rounded-lg border bg-card">
        <Row
          icon={<Layers className="size-4" />}
          label={repoName(b.repo ?? "")}
          help={where && <span className="font-mono">{where}</span>}
        >
          <Button
            variant="ghost"
            size="sm"
            disabled={unlink.isPending}
            onClick={async () => {
              const ok = await confirm({
                title: "Unlink the blueprint?",
                description: "The server stops syncing from it. Its files stay as they are.",
                confirm: "Unlink",
              });
              if (ok) unlink.mutate();
            }}
          >
            Unlink
          </Button>
        </Row>
        {b.pinned ? (
          <Row
            icon={<Pin className="size-4" />}
            label={
              <span data-testid="blueprint-version">
                Pinned to <span className="font-mono">{shortCommit(b.pinned)}</span>
              </span>
            }
            help="It stays on this release, whatever changes in the blueprint."
          >
            <Button
              variant="outline"
              size="sm"
              disabled={pin.isPending}
              onClick={() => pin.mutate(null)}
            >
              Follow {b.ref ?? "the branch"} again
            </Button>
          </Row>
        ) : (
          <Row
            icon={<GitBranch className="size-4" />}
            label={<span data-testid="blueprint-version">Following {branch}</span>}
            help="It gets the blueprint's newest changes when it syncs."
          />
        )}
        <Row
          icon={<GitCommitHorizontal className="size-4" />}
          label="Last sync"
          help={
            b.synced ? (
              <span data-testid="last-sync">
                <span className="font-mono">{shortCommit(b.synced.commit)}</span> {b.synced.subject}{" "}
                · {ago(b.synced.at)}
              </span>
            ) : (
              "Not synced yet"
            )
          }
        >
          {b.sync_at_next_start && (
            <span className="text-xs text-warn-text">Syncs at its next start</span>
          )}
        </Row>
        <Row
          icon={<Bell className="size-4" />}
          label={<label htmlFor={`bp-auto-${id}`}>When it changes</label>}
          help="What Raptr does when the blueprint gets new changes."
        >
          <Select
            id={`bp-auto-${id}`}
            className="w-auto"
            value={b.auto}
            disabled={settings.isPending}
            onChange={(e) => settings.mutate({ auto: e.target.value as Auto })}
          >
            {AUTO.map((a) => (
              // Syncing by itself skips the preview: for a trusted blueprint only.
              <option
                key={a.value}
                value={a.value}
                disabled={a.value === "next_start" && !b.trusted}
              >
                {a.label}
              </option>
            ))}
          </Select>
        </Row>
        <Row
          icon={<RefreshCw className="size-4" />}
          label="Sync before every start"
          help={
            b.trusted
              ? "Gets the blueprint's newest changes each time the server starts."
              : "It brings new changes without showing them first, so trust the blueprint to turn it on."
          }
        >
          <Switch
            checked={b.sync_before_start && b.trusted}
            disabled={settings.isPending || !b.trusted}
            onCheckedChange={(v) => settings.mutate({ sync_before_start: v })}
            aria-label="Sync before every start"
          />
        </Row>
        {profileChoices.length > 0 && (
          <Row
            icon={<SlidersHorizontal className="size-4" />}
            label={<label htmlFor={`bp-profile-${id}`}>Profile</label>}
            help="What differs on this machine: memory, Java settings, port. The blueprint says what each profile changes."
          >
            <Select
              id={`bp-profile-${id}`}
              className="w-auto"
              value={b.profile ?? ""}
              disabled={profile.isPending}
              onChange={(e) => profile.mutate(e.target.value)}
            >
              <option value="">None</option>
              {profileChoices.map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </Select>
          </Row>
        )}
        <Row
          icon={<ShieldCheck className="size-4" />}
          label="I trust this blueprint"
          help="Its jars and plugins are code. Trusted, it can sync into a server on this computer and sync new changes by itself. Trust only your own blueprints, or ones from people you trust."
        >
          <Switch
            checked={b.trusted}
            disabled={trust.isPending}
            onCheckedChange={async (v) => {
              const ok =
                !v ||
                (await confirm({
                  title: "Trust this blueprint?",
                  description:
                    "Its jars and plugins run on this computer as you, and it can sync new changes without showing them first.",
                  confirm: "Trust it",
                }));
              if (ok) trust.mutate(v);
            }}
            aria-label="I trust this blueprint"
          />
        </Row>
        {isFolder(b.repo) && can("blueprint_dev") && (
          <Row
            icon={<Code className="size-4" />}
            label="Dev mode"
            help={
              b.trusted
                ? "Use your own plugin builds, and sync when they or the blueprint change."
                : "Trust the blueprint first: dev mode syncs your changes without the preview."
            }
          >
            <Switch
              checked={b.dev}
              disabled={dev.isPending || !b.trusted}
              onCheckedChange={(v) => dev.mutate(v)}
              aria-label="Dev mode"
            />
          </Row>
        )}
        <Promote id={id} b={b} onSync={onSync} />
      </div>
      <Network id={id} />
      <Databases id={id} b={b} />
      {secrets.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <Heading>Secrets</Heading>
          <p className="text-xs text-muted-foreground">
            Passwords and keys the blueprint needs. They stay on this computer.
          </p>
          <ul className="divide-y rounded-lg border bg-card">
            {secrets.map((s) => (
              <li key={s.name} className="flex items-start gap-4 px-4 py-3.5">
                <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
                  <KeyRound className="size-4" />
                </span>
                <div className="min-w-0 flex-1">
                  {s.generate ? (
                    <>
                      <div className="font-mono text-xs">{s.name}</div>
                      <div className="text-xs text-muted-foreground">Made by Raptr</div>
                    </>
                  ) : (
                    <SecretInput id={id} secret={{ ...s, optional: false }} />
                  )}
                </div>
                <span
                  className={
                    s.set || s.generate
                      ? "mt-0.5 shrink-0 text-xs text-ok-text"
                      : "mt-0.5 shrink-0 text-xs text-warn-text"
                  }
                >
                  {s.set || s.generate ? "Set" : "Not set"}
                </span>
              </li>
            ))}
          </ul>
        </div>
      )}
      <History
        id={id}
        b={b}
        busy={pin.isPending}
        onRollBack={async (r) => {
          const ok = await confirm({
            title: `Roll back to ${shortCommit(r.commit)}?`,
            description: (
              <>
                The server stays on “{r.subject}” until you follow {branch} again. You'll see what
                changes before anything syncs.
              </>
            ),
            confirm: "Roll back",
          });
          if (ok) pin.mutate(r.commit);
        }}
      />
    </>
  );
}

function Heading({ children }: { children: ReactNode }) {
  return (
    <h3 className="mt-2 font-mono text-[0.6875rem] tracking-wider text-muted-foreground uppercase">
      {children}
    </h3>
  );
}

type Power = "start" | "stop" | "restart" | "sync";

const POWER: { action: Power; label: string; icon: ReactNode; busy: string }[] = [
  {
    action: "start",
    label: "Start all",
    icon: <Play data-icon="inline-start" />,
    busy: "Starting…",
  },
  {
    action: "stop",
    label: "Stop all",
    icon: <Square data-icon="inline-start" />,
    busy: "Stopping…",
  },
  {
    action: "restart",
    label: "Restart all",
    icon: <RotateCw data-icon="inline-start" />,
    busy: "Restarting…",
  },
  {
    action: "sync",
    label: "Sync all",
    icon: <RefreshCw data-icon="inline-start" />,
    busy: "Syncing…",
  },
];

/** The servers here on the same blueprint, in start order, and starting, stopping,
 *  restarting or syncing them together (one at a time). Shown when there's more than
 *  this one. States come from the live servers list when it has them. */
function Network({ id }: { id: string }) {
  const { raptr, q, queryClient } = useMachine();
  const { confirm } = useConfirm();
  const network = useQuery(q.blueprintNetwork(id, true));
  const servers = useQuery(q.servers());
  const power = useAction({
    run: (action: Power) => raptr.call("blueprint_network_power", { id, action, confirm: true }),
    done: (r) => r.message,
    failed: "Couldn't do it",
    refresh: [["servers"]],
    onDone: () => {
      for (const n of network.data ?? [])
        void queryClient.invalidateQueries({ queryKey: ["blueprint", n.id] });
    },
  });
  const list = network.data ?? [];
  if (list.length < 2) return null;
  const live = new Map((servers.data ?? []).map((s) => [s.id, s.state]));

  const run = async (action: Power) => {
    if (action === "restart" || action === "sync") {
      const ok = await confirm({
        title:
          action === "sync"
            ? `Sync all ${list.length} servers?`
            : `Restart all ${list.length} servers?`,
        description: `${
          action === "sync"
            ? "Each one gets the blueprint's newest changes, and the running ones restart."
            : "Each one restarts."
        } They go one at a time in start order, and players wait on the fallback server meanwhile.`,
        confirm: action === "sync" ? "Sync all" : "Restart all",
      });
      if (!ok) return;
    }
    power.mutate(action);
  };

  return (
    <div className="flex flex-col gap-1.5">
      <Heading>Network</Heading>
      <p className="text-xs text-muted-foreground">
        The servers here on this blueprint, in the order they start.
      </p>
      <ul className="divide-y rounded-lg border bg-card" aria-label="Network">
        {list.map((n) => (
          <li key={n.id} className="flex items-center gap-3 px-4 py-2.5">
            <StateDot state={live.get(n.id) ?? n.state} />
            {n.id === id ? (
              <span className="min-w-0 flex-1 truncate text-sm">
                {n.name} <span className="text-xs text-muted-foreground">(this one)</span>
              </span>
            ) : (
              <Link
                to="/servers/$id/$tab"
                params={{ id: n.id, tab: "settings" }}
                className="min-w-0 flex-1 truncate text-sm underline-offset-4 hover:underline"
              >
                {n.name}
              </Link>
            )}
            <span className="shrink-0 font-mono text-xs text-muted-foreground">{n.server}</span>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        {POWER.map((p) => (
          <Button
            key={p.action}
            variant="outline"
            size="sm"
            disabled={power.isPending}
            onClick={() => void run(p.action)}
          >
            {p.icon}
            {power.isPending && power.variables === p.action ? p.busy : p.label}
          </Button>
        ))}
      </div>
    </div>
  );
}

/** The blueprint's databases this server uses: made once for the blueprint and shared
 *  by its servers. Their details are on the server's Databases tab. */
function Databases({ id, b }: { id: string; b: BlueprintStatusResult }) {
  if (b.databases.length === 0) return null;
  return (
    <div className="flex flex-col gap-1.5">
      <Heading>Databases</Heading>
      <p className="text-xs text-muted-foreground">
        From the blueprint, shared by its servers. Their passwords stay on this computer.
      </p>
      <ul className="divide-y rounded-lg border bg-card" aria-label="Blueprint databases">
        {b.databases.map((d) => (
          <li key={d.label} className="flex items-start gap-4 px-4 py-3.5">
            <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
              <Database className="size-4" />
            </span>
            <div className="min-w-0 flex-1">
              <div className="text-sm font-medium">{d.label}</div>
              <div className="text-xs text-muted-foreground">
                <span className="font-mono">{d.name}</span> · {d.engine}
                {d.plugins.length > 0 && <> · used by {d.plugins.join(", ")}</>}
              </div>
              <div className="text-xs text-muted-foreground">
                {d.shared_with.length > 0
                  ? `Shared with ${d.shared_with.join(", ")}`
                  : "Only this server so far"}
              </div>
            </div>
            <Link
              to="/servers/$id/$tab"
              params={{ id, tab: "databases" }}
              className="mt-0.5 shrink-0 text-xs underline-offset-4 hover:underline"
            >
              Details
            </Link>
          </li>
        ))}
      </ul>
    </div>
  );
}

type Release = BlueprintReleasesResult[number];

/** The server's syncs, newest first: which one it runs now, failed ones (undone), and
 *  rolling back to an older one. */
function History({
  id,
  b,
  busy,
  onRollBack,
}: {
  id: string;
  b: BlueprintStatusResult;
  busy: boolean;
  onRollBack: (r: Release) => void;
}) {
  const { q } = useMachine();
  const releases = useQuery(q.blueprintReleases(id, true));
  const [all, setAll] = useState(false);
  const list = releases.data ?? [];
  if (list.length === 0) return null;
  const now = list.findIndex((r) => r.ok && r.commit === b.synced?.commit);
  const shown = all ? list : list.slice(0, RECENT);

  return (
    <div className="flex flex-col gap-1.5">
      <Heading>History</Heading>
      <ul className="divide-y rounded-lg border bg-card" aria-label="History">
        {shown.map((r, i) => (
          <li
            key={`${r.commit}-${r.at}`}
            className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3"
          >
            <span
              className={cn(
                "grid size-8 shrink-0 place-items-center rounded-md",
                r.ok ? "bg-muted text-muted-foreground" : "bg-danger-wash text-danger-text",
              )}
            >
              {r.ok ? (
                <GitCommitHorizontal className="size-4" />
              ) : (
                <AlertTriangle className="size-4" aria-hidden="true" />
              )}
            </span>
            <div className="min-w-48 flex-1">
              <div className="text-sm">
                <span className="font-mono text-xs text-muted-foreground">
                  {shortCommit(r.commit)}
                </span>{" "}
                {r.subject}
              </div>
              <div className="text-xs text-muted-foreground">
                {ago(r.at)} · {r.changed} {plural(r.changed, "change")}
              </div>
              {!r.ok && (
                <details className="group mt-1">
                  <summary className="flex w-fit cursor-pointer list-none items-center gap-1 text-xs text-danger-text select-none">
                    <ChevronRight className="size-3 transition-transform group-open:rotate-90" />
                    Why it didn't work
                  </summary>
                  <p className="mt-1 text-xs text-pretty text-muted-foreground">{r.message}</p>
                </details>
              )}
            </div>
            <div className="flex shrink-0 items-center gap-2">
              {i === now ? (
                <Badge variant="ok">Now</Badge>
              ) : !r.ok ? (
                <Badge variant="destructive" title={r.message}>
                  Failed
                </Badge>
              ) : r.commit === b.synced?.commit ? null : b.pinned === r.commit ? (
                <Badge variant="secondary">Pinned</Badge>
              ) : (
                now >= 0 &&
                i > now && (
                  <Button variant="ghost" size="sm" disabled={busy} onClick={() => onRollBack(r)}>
                    Roll back to this
                  </Button>
                )
              )}
            </div>
          </li>
        ))}
      </ul>
      {list.length > RECENT && (
        <Button
          variant="ghost"
          size="sm"
          className="self-start text-muted-foreground"
          onClick={() => setAll(!all)}
        >
          {all ? "Show fewer" : `Show all ${list.length}`}
        </Button>
      )}
    </div>
  );
}

/** Other servers following the same blueprint that have synced: this one can take
 *  what one of them runs (say, from a test server to the real one). Only the engine's
 *  notes about each link are read, never the repo. */
function Promote({ id, b, onSync }: { id: string; b: BlueprintStatusResult; onSync: () => void }) {
  const { raptr, q, queryClient } = useMachine();
  const { confirm } = useConfirm();
  const servers = useQuery(q.servers());
  const others = (servers.data ?? []).filter((s) => s.id !== id);
  const links = useQueries({ queries: others.map((s) => q.blueprint(s.id)) });
  const same = others.flatMap((s, i) => {
    const l = links[i]?.data;
    return l?.linked && l.repo === b.repo && l.synced ? [{ ...s, synced: l.synced }] : [];
  });
  const promote = useAction({
    run: (from: string) => raptr.call("blueprint_promote", { id, from }),
    failed: "Couldn't change it",
    onDone: (r) => {
      queryClient.setQueryData(q.blueprint(id).queryKey, r);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id] });
      onSync();
    },
  });

  return same.map((s) => (
    <Row
      key={s.id}
      icon={<ArrowDownToLine className="size-4" />}
      label={`Use what ${s.name} runs`}
      help={
        <>
          <span className="font-mono">{shortCommit(s.synced.commit)}</span> {s.synced.subject} ·
          synced {ago(s.synced.at)}
        </>
      }
    >
      <Button
        variant="outline"
        size="sm"
        disabled={
          promote.isPending || b.pinned === s.synced.commit || b.synced?.commit === s.synced.commit
        }
        onClick={async () => {
          const ok = await confirm({
            title: `Use what ${s.name} runs?`,
            description: (
              <>
                This server is held at the release {s.name} last synced (
                <span className="font-mono">{shortCommit(s.synced.commit)}</span>). You'll see what
                changes before anything syncs.
              </>
            ),
            confirm: "Use it",
          });
          if (ok) promote.mutate(s.id);
        }}
      >
        Use it
      </Button>
    </Row>
  ));
}

/** Where the blueprint is, which of its servers this one is, then link. */
function LinkDialog({
  id,
  onClose,
  onLinked,
}: {
  id: string;
  onClose: () => void;
  onLinked: () => void;
}) {
  const { raptr, q, queryClient } = useMachine();
  const [repo, setRepo] = useState("");
  const [ref, setRef] = useState("");
  const [path, setPath] = useState("");
  const [servers, setServers] = useState<string[] | null>(null);
  const [server, setServer] = useState("");
  const [trusted, setTrusted] = useState(false);
  const [profiles, setProfiles] = useState<string[]>([]);
  const [profile, setProfile] = useState("");
  const where = { repo: repo.trim(), ref: ref.trim() || null, path: path.trim() || null };

  const find = useMutation({
    mutationFn: () => raptr.call("blueprint_servers", where),
    onSuccess: (r) => {
      setServers(r.servers);
      setServer(r.servers.length === 1 ? (r.servers[0] as string) : "");
      setProfiles(r.profiles);
      setProfile("");
      // A folder on this computer is most likely the user's own.
      setTrusted(r.local);
    },
  });
  const link = useMutation({
    mutationFn: () =>
      raptr.call("blueprint_link", {
        id,
        ...where,
        server,
        trusted,
        profile: profile || null,
        confirm: true,
      }),
    onSuccess: (p) => {
      queryClient.setQueryData(q.blueprintPreview(id, true).queryKey, p);
      void queryClient.invalidateQueries({ queryKey: ["blueprint", id], exact: true });
      onLinked();
    },
  });
  // Changing where it is means finding its servers again.
  const edit = (set: (v: string) => void) => (v: string) => {
    set(v);
    setServers(null);
    find.reset();
    link.reset();
  };
  const error = find.error ?? link.error;

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Link a blueprint</DialogTitle>
          <DialogDescription>
            Nothing changes yet: you'll see what a sync would do first.
          </DialogDescription>
        </DialogHeader>
        <form
          id="link-blueprint"
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (!where.repo) return;
            if (servers && server) link.mutate();
            else find.mutate();
          }}
        >
          <Field
            label="Blueprint"
            htmlFor="bp-repo"
            help="A GitHub repo like owner/repo, any Git link, or a folder on this computer."
          >
            <Input
              id="bp-repo"
              autoFocus
              autoComplete="off"
              spellCheck={false}
              placeholder="owner/repo"
              value={repo}
              onChange={(e) => edit(setRepo)(e.target.value)}
            />
          </Field>
          <Field label="Branch" htmlFor="bp-ref" help="Leave empty for its main branch.">
            <Input
              id="bp-ref"
              autoComplete="off"
              spellCheck={false}
              placeholder="Optional"
              value={ref}
              onChange={(e) => edit(setRef)(e.target.value)}
            />
          </Field>
          <details className="group">
            <summary className="flex cursor-pointer list-none items-center gap-1 text-xs text-muted-foreground select-none hover:text-foreground">
              <ChevronRight className="size-3.5 transition-transform group-open:rotate-90" />
              Advanced
            </summary>
            <Field
              className="mt-3"
              label="Where it is in the repo"
              htmlFor="bp-path"
              help="The folder with raptr-blueprint.toml, when it isn't at the top, in server/ or in deploy/."
            >
              <Input
                id="bp-path"
                autoComplete="off"
                spellCheck={false}
                placeholder="Found by itself"
                value={path}
                onChange={(e) => edit(setPath)(e.target.value)}
              />
            </Field>
          </details>
          {servers && servers.length > 1 && (
            <Field label="Which server is this?" htmlFor="bp-server">
              <Select id="bp-server" value={server} onChange={(e) => setServer(e.target.value)}>
                <option value="" disabled>
                  Pick one of its {servers.length} servers
                </option>
                {servers.map((s) => (
                  <option key={s} value={s}>
                    {s}
                  </option>
                ))}
              </Select>
            </Field>
          )}
          {servers && servers.length === 1 && (
            <p className="text-sm">
              It has one server, <span className="font-medium">{servers[0]}</span>.
            </p>
          )}
          {servers && servers.length === 0 && (
            <p className="text-sm text-warn-text">This blueprint has no servers.</p>
          )}
          {error && (
            <p role="alert" className="text-xs text-danger-text">
              {message(error)}
            </p>
          )}
          {servers && server && profiles.length > 0 && (
            <Field
              label="Profile"
              htmlFor="bp-link-profile"
              help="What differs on this machine: memory, Java settings, port. The blueprint says what each profile changes."
            >
              <Select
                id="bp-link-profile"
                value={profile}
                onChange={(e) => setProfile(e.target.value)}
              >
                <option value="">None: the blueprint as written</option>
                {profiles.map((p) => (
                  <option key={p} value={p}>
                    {p}
                  </option>
                ))}
              </Select>
            </Field>
          )}
          {servers && server && (
            <>
              <CheckRow checked={trusted} onChange={setTrusted}>
                <span>I trust this blueprint</span>
              </CheckRow>
              <p className="text-xs text-pretty text-muted-foreground">
                A blueprint brings jars and plugins, which are code. On a server that runs on this
                computer they run as you, so it syncs only from a blueprint you trust: your own, or
                one from someone you trust.
              </p>
            </>
          )}
        </form>
        {!servers && <GitHubSignIn onConnected={() => where.repo && find.mutate()} />}
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          {servers ? (
            <Button type="submit" form="link-blueprint" disabled={!server || link.isPending}>
              {link.isPending ? "Linking…" : "Link"}
            </Button>
          ) : (
            <Button type="submit" form="link-blueprint" disabled={!where.repo || find.isPending}>
              {find.isPending ? "Looking…" : "Find servers"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Saves the server as a new blueprint in a folder, and shows what went in. */
function SaveDialog({ server, onClose }: { server: ServerDetails; onClose: () => void }) {
  const { raptr, queryClient } = useMachine();
  const id = server.id;
  const slug = server.name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  const [folder, setFolder] = useState(`~/Projects/${slug || "server"}`);
  const [follow, setFollow] = useState(true);
  const [onlyChanges, setOnlyChanges] = useState(true);
  const save = useMutation({
    mutationFn: () =>
      raptr.call("blueprint_save", {
        id,
        folder: folder.trim(),
        link: follow,
        overlays: onlyChanges,
        confirm: true,
      }),
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: ["blueprint", id] }),
  });
  const done = save.data;

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>{done ? "Saved as a blueprint" : "Save as blueprint"}</DialogTitle>
          <DialogDescription>
            {done
              ? "Put the folder in Git to share it or keep its history."
              : "Raptr writes what this server runs, its plugins and its config files into a new folder. Passwords and tokens are taken out and kept in Raptr."}
          </DialogDescription>
        </DialogHeader>
        {done ? (
          <ul className="flex flex-col gap-1.5 text-sm">
            <li>
              <span className="font-medium">{done.files.length}</span>{" "}
              <span className="text-muted-foreground">
                {plural(done.files.length, "config file")}
              </span>
            </li>
            <li>
              <span className="font-medium">{done.plugins.length}</span>{" "}
              <span className="text-muted-foreground">
                {plural(done.plugins.length, "plugin")} pinned to exact versions
              </span>
            </li>
            {done.jars.length > 0 && (
              <li>
                <span className="font-medium">{done.jars.length}</span>{" "}
                <span className="text-muted-foreground">
                  {plural(done.jars.length, "jar")} left out (not on Modrinth), for you to add to
                  the blueprint: {done.jars.join(", ")}
                </span>
              </li>
            )}
            {done.secrets.length > 0 && (
              <li className="flex flex-col gap-1">
                <span>
                  <span className="font-medium">{done.secrets.length}</span>{" "}
                  <span className="text-muted-foreground">
                    {plural(done.secrets.length, "secret")} taken out:
                  </span>
                </span>
                <ul className="flex flex-col gap-0.5 pl-3 font-mono text-xs text-muted-foreground">
                  {done.secrets.map((s) => (
                    <li key={s} className="flex items-center gap-1.5">
                      <KeyRound className="size-3 shrink-0" /> {s}
                    </li>
                  ))}
                </ul>
              </li>
            )}
            {done.left_out.length > 0 && (
              <li>
                <span className="font-medium">{done.left_out.length}</span>{" "}
                <span className="text-muted-foreground">
                  {plural(done.left_out.length, "config file")} left out (Raptr couldn't read{" "}
                  {done.left_out.length === 1 ? "it" : "them"} to take secrets out):{" "}
                  {done.left_out.join(", ")}
                </span>
              </li>
            )}
            <li className="mt-1 font-mono text-xs break-all text-muted-foreground selectable">
              {done.file}
            </li>
          </ul>
        ) : (
          <form
            id="save-blueprint"
            className="flex flex-col gap-4"
            onSubmit={(e) => {
              e.preventDefault();
              if (folder.trim()) save.mutate();
            }}
          >
            <Field label="New folder" htmlFor="bp-folder" help="It must be new or empty.">
              <Input
                id="bp-folder"
                autoFocus
                autoComplete="off"
                spellCheck={false}
                value={folder}
                onChange={(e) => {
                  setFolder(e.target.value);
                  save.reset();
                }}
              />
            </Field>
            <div className="flex items-center justify-between gap-4 text-sm">
              <span id="bp-only-label">
                Only what you changed
                <span className="block text-xs text-muted-foreground">
                  Keeps just the settings that differ from a fresh server, so updates bring their
                  new defaults. Takes a minute: Raptr starts a copy once to compare.
                </span>
              </span>
              <Switch
                checked={onlyChanges}
                onCheckedChange={setOnlyChanges}
                aria-labelledby="bp-only-label"
              />
            </div>
            <div className="flex items-center justify-between gap-4 text-sm">
              <span id="bp-follow-label">
                Follow it from now on
                <span className="block text-xs text-muted-foreground">
                  Changes to the blueprint can then sync to this server.
                </span>
              </span>
              <Switch
                checked={follow}
                onCheckedChange={setFollow}
                aria-labelledby="bp-follow-label"
              />
            </div>
            {save.error && (
              <p role="alert" className="text-xs text-danger-text">
                {message(save.error)}
              </p>
            )}
          </form>
        )}
        <DialogFooter>
          {done ? (
            <Button onClick={onClose}>Done</Button>
          ) : (
            <>
              <Button variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="submit"
                form="save-blueprint"
                disabled={!folder.trim() || save.isPending}
              >
                {save.isPending ? (onlyChanges ? "Comparing…" : "Saving…") : "Save"}
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** "file" or "files", for a count shown before it. */
function plural(n: number, word: string): string {
  return n === 1 ? word : `${word}s`;
}
