// Bring what you have: a server folder or archive (from another host, a Pterodactyl
// backup, a Raptr export), or a Pterodactyl / Pelican egg.

import type { RaptrClient } from "@raptr/protocol";
import { FileJson, FolderOpen } from "lucide-react";
import { type FormEvent, useState } from "react";
import { CheckRow, Field } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { useNavigate } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";
import { upload } from "@/lib/transfer";
import { useAction } from "@/lib/use-action";
import type { Entry } from "../new";

export function ImportPanel({ onEggImported }: { onEggImported: (entry: Entry) => void }) {
  return (
    <div className="grid gap-6 lg:grid-cols-2">
      <ServerImport />
      <EggImport onImported={onEggImported} />
    </div>
  );
}

/** Uploads a file to the machine's staging folder; resolves with its path there. */
function stage(raptr: RaptrClient, file: File, onProgress: (done: number, total: number) => void) {
  return upload(
    raptr,
    file,
    () => raptr.call("staging_upload_begin", { name: file.name, size: file.size }),
    onProgress,
  );
}

function ServerImport() {
  const { raptr, remote } = useMachine();
  const navigate = useNavigate();
  const [path, setPath] = useState("");
  // Another machine can't read a path here: the archive is uploaded there first.
  const [file, setFile] = useState<File | null>(null);
  const [sent, setSent] = useState<number | null>(null);
  const [name, setName] = useState("");
  const [eula, setEula] = useState(false);
  const run = useAction({
    run: async () => {
      let from = path.trim();
      if (remote && file) {
        setSent(0);
        try {
          from = await stage(raptr, file, (done) => setSent(done));
        } finally {
          setSent(null);
        }
      }
      return raptr.call("import_server", {
        path: from,
        name: name.trim() || null,
        accept_eula: eula,
      });
    },
    failed: "Couldn't import it",
    done: (r) => `Found ${r.detected}`,
    refresh: [["servers"]],
    onDone: (r) => void navigate({ to: "/servers/$id/$tab", params: { id: r.id, tab: "console" } }),
  });

  async function browse(folder: boolean) {
    const [picked] = await pickPath({
      folder,
      title: folder ? "Pick the server's folder" : "Pick the server's archive",
      filters: folder ? undefined : [{ name: "Archives", extensions: ["zip", "gz", "tgz", "tar"] }],
    });
    if (picked) setPath(picked);
  }

  const ready = remote ? file !== null : path.trim() !== "";
  function submit(e: FormEvent) {
    e.preventDefault();
    if (ready) run.mutate();
  }

  return (
    <Section
      title={remote ? "Upload a server (.zip)" : "A server"}
      description={
        remote
          ? "A server's folder as a .zip (or .tar.gz). Raptr uploads it, works out what it is (Paper, Fabric, Forge, Steam games…) and sets it up there."
          : "Raptr works out what it is (Paper, Fabric, Forge, Bedrock, Steam games, Terraria, Factorio…) and copies it in. The original stays where it is."
      }
    >
      <form onSubmit={submit} className="flex flex-col gap-4 rounded-lg border bg-card p-4">
        {remote ? (
          <Field label="Archive" htmlFor="import-file">
            <Input
              id="import-file"
              type="file"
              accept=".zip,.gz,.tgz,.tar"
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
              className="text-xs"
            />
          </Field>
        ) : (
          <Field label="Folder or archive" htmlFor="import-path">
            <div className="flex gap-2">
              <Input
                id="import-path"
                placeholder="/path/to/server or server.zip"
                value={path}
                onChange={(e) => setPath(e.target.value)}
                className="font-mono text-xs"
              />
              {canPick && (
                <>
                  <Button type="button" variant="outline" onClick={() => void browse(true)}>
                    <FolderOpen data-icon="inline-start" /> Folder
                  </Button>
                  <Button type="button" variant="outline" onClick={() => void browse(false)}>
                    Archive
                  </Button>
                </>
              )}
            </div>
          </Field>
        )}
        <Field label="Name" htmlFor="import-name" help="Leave it empty to use the folder's name.">
          <Input id="import-name" value={name} onChange={(e) => setName(e.target.value)} />
        </Field>
        <CheckRow checked={eula} onChange={setEula}>
          <span className="text-muted-foreground">
            If it's Minecraft, I agree to the{" "}
            <a
              className="text-brand underline-offset-4 hover:underline"
              href="https://aka.ms/MinecraftEULA"
              target="_blank"
              rel="noreferrer"
            >
              Minecraft EULA
            </a>
          </span>
        </CheckRow>
        <div>
          <Button type="submit" disabled={!ready || run.isPending}>
            {sent !== null && file
              ? `Uploading… ${Math.round((sent / Math.max(1, file.size)) * 100)}%`
              : run.isPending
                ? "Importing…"
                : remote
                  ? "Upload and import"
                  : "Import"}
          </Button>
        </div>
      </form>
    </Section>
  );
}

function EggImport({ onImported }: { onImported: (entry: Entry) => void }) {
  const { raptr, queryClient, remote } = useMachine();
  const [source, setSource] = useState("");
  const [file, setFile] = useState<File | null>(null);
  const run = useAction({
    run: async () => {
      const s = source.trim();
      const link = /^https?:\/\//.test(s);
      // On another machine, a file goes up first; a link it fetches itself.
      const from = remote && !link && file ? await stage(raptr, file, () => {}) : s;
      const imported = await raptr.call("egg_import", link ? { url: s } : { path: from });
      void queryClient.invalidateQueries({ queryKey: ["eggs"] });
      const found = await raptr.call("eggs_search", { category: "imported", limit: 500 });
      return { imported, entry: found.entries.find((e) => e.egg === imported.egg) };
    },
    failed: "Couldn't import the egg",
    done: ({ imported }) =>
      imported.notes.length
        ? `Imported ${imported.name} (${imported.notes.length} notes)`
        : `Imported ${imported.name}`,
    onDone: ({ entry }) => entry && onImported(entry),
  });

  async function browse() {
    const [picked] = await pickPath({
      title: "Pick an egg",
      filters: [{ name: "Eggs", extensions: ["json", "yaml", "yml"] }],
    });
    if (picked) setSource(picked);
  }

  return (
    <Section
      title="An egg"
      description="A Pterodactyl or Pelican egg (JSON or YAML), or a Raptr egg folder. After importing, make a server from it."
    >
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (source.trim() || (remote && file)) run.mutate();
        }}
        className="flex flex-col gap-4 rounded-lg border bg-card p-4"
      >
        {remote && (
          <Field label="File" htmlFor="egg-file">
            <Input
              id="egg-file"
              type="file"
              accept=".json,.yaml,.yml"
              onChange={(e) => setFile(e.target.files?.[0] ?? null)}
              className="text-xs"
            />
          </Field>
        )}
        <Field label={remote ? "Or a link" : "File or link"} htmlFor="egg-source">
          <div className="flex gap-2">
            <Input
              id="egg-source"
              placeholder={remote ? "https://…" : "https://… or /path/to/egg.json"}
              value={source}
              onChange={(e) => setSource(e.target.value)}
              className="font-mono text-xs"
            />
            {canPick && !remote && (
              <Button type="button" variant="outline" onClick={() => void browse()}>
                <FileJson data-icon="inline-start" /> File
              </Button>
            )}
          </div>
        </Field>
        <div>
          <Button type="submit" disabled={!(source.trim() || (remote && file)) || run.isPending}>
            {run.isPending ? "Importing…" : "Import the egg"}
          </Button>
        </div>
      </form>
    </Section>
  );
}
