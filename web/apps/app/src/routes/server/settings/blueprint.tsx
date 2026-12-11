// The server's blueprint: link one (find its servers, pick this one, see what a first
// sync does), and once linked, where it comes from, its last sync, syncing before each
// start, its secrets, checking for changes and unlinking.
import type { BlueprintStatusResult } from "@raptr/protocol";
import { useMutation } from "@tanstack/react-query";
import { ChevronRight, GitCommitHorizontal, KeyRound, Layers, RefreshCw } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Field, Select } from "@/components/form";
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
import { message } from "@/lib/errors";
import { ago } from "@/lib/format";
import { q, queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { SecretInput, SyncDialog, shortCommit, useBlueprint } from "../blueprint";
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
};

/** "owner/repo" for a GitHub link; anything else as it is. */
export function repoName(repo: string): string {
  const m = repo.match(/^(?:https?:\/\/)?github\.com\/([^/]+\/[^/]+?)(?:\.git)?\/?$/i);
  return m?.[1] ?? repo;
}

export function BlueprintPart({ server }: { server: ServerDetails }) {
  const id = server.id;
  const { status, preview } = useBlueprint(id);
  const [linking, setLinking] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const [saving, setSaving] = useState(false);
  const b = status.data;

  return (
    <Part
      id="blueprint"
      title="Blueprint"
      description="Keep this server's files and plugins in sync with a blueprint in Git."
      actions={
        b?.linked && (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              void queryClient.invalidateQueries({ queryKey: ["blueprint", id, "preview"] });
              setSyncing(true);
            }}
          >
            <RefreshCw data-icon="inline-start" /> Check for changes
          </Button>
        )
      }
    >
      {!b ? (
        <div className="h-16 rounded-lg border bg-card" />
      ) : b.linked ? (
        <Linked server={server} b={b} secrets={preview.data?.secrets ?? []} />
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
            <Button variant="ghost" onClick={() => setSaving(true)}>
              Save as blueprint
            </Button>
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

function Linked({
  server,
  b,
  secrets,
}: {
  server: ServerDetails;
  b: BlueprintStatusResult;
  secrets: { name: string; ask: string | null; generate: boolean; set: boolean }[];
}) {
  const id = server.id;
  const { confirm } = useConfirm();
  const settings = useAction({
    run: (on: boolean) => raptr.call("blueprint_settings", { id, sync_before_start: on }),
    failed: "Couldn't change it",
    onDone: (r) => queryClient.setQueryData(q.blueprint(id).queryKey, r),
  });
  const unlink = useAction({
    run: () => raptr.call("blueprint_unlink", { id }),
    done: (r) => r.message,
    failed: "Couldn't unlink it",
    onDone: () => {
      queryClient.removeQueries({ queryKey: ["blueprint", id, "preview"] });
      queryClient.setQueryData(q.blueprint(id).queryKey, UNLINKED);
    },
  });
  const where = [b.ref && `branch ${b.ref}`, b.path, b.server && `server ${b.server}`]
    .filter(Boolean)
    .join(" · ");

  return (
    <>
      <div className="divide-y rounded-lg border bg-card">
        <Row
          icon={<Layers className="size-4" />}
          label={repoName(b.repo ?? "")}
          help={<span className="font-mono">{where || "default branch"}</span>}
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
          icon={<RefreshCw className="size-4" />}
          label="Sync before every start"
          help="Gets the blueprint's newest changes each time the server starts."
        >
          <Switch
            checked={b.sync_before_start}
            disabled={settings.isPending}
            onCheckedChange={(v) => settings.mutate(v)}
            aria-label="Sync before every start"
          />
        </Row>
      </div>
      {secrets.length > 0 && (
        <div className="flex flex-col gap-1.5">
          <h3 className="mt-2 font-mono text-[0.65rem] tracking-wider text-muted-foreground uppercase">
            Secrets
          </h3>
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
    </>
  );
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
  const [repo, setRepo] = useState("");
  const [ref, setRef] = useState("");
  const [path, setPath] = useState("");
  const [servers, setServers] = useState<string[] | null>(null);
  const [server, setServer] = useState("");
  const where = { repo: repo.trim(), ref: ref.trim() || null, path: path.trim() || null };

  const find = useMutation({
    mutationFn: () => raptr.call("blueprint_servers", where),
    onSuccess: (r) => {
      setServers(r.servers);
      setServer(r.servers.length === 1 ? (r.servers[0] as string) : "");
    },
  });
  const link = useMutation({
    mutationFn: () => raptr.call("blueprint_link", { id, ...where, server, confirm: true }),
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
          {servers && server && (
            <p className="text-xs text-pretty text-muted-foreground">
              A blueprint can add plugins, which run on your server. Link only ones you trust.
            </p>
          )}
        </form>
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
  const id = server.id;
  const slug = server.name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-|-$/g, "");
  const [folder, setFolder] = useState(`~/Projects/${slug || "server"}`);
  const [follow, setFollow] = useState(true);
  const save = useMutation({
    mutationFn: () =>
      raptr.call("blueprint_save", { id, folder: folder.trim(), link: follow, confirm: true }),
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
                  {plural(done.jars.length, "jar")} copied as{" "}
                  {done.jars.length === 1 ? "it is" : "they are"} (not on Modrinth):{" "}
                  {done.jars.join(", ")}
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
                {save.isPending ? "Saving…" : "Save"}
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
