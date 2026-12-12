// Bring what you have: a server folder or archive (from another host, a Pterodactyl
// backup, a Raptr export), or a Pterodactyl / Pelican egg.
import { useNavigate } from "@tanstack/react-router";
import { FileJson, FolderOpen } from "lucide-react";
import { type FormEvent, useState } from "react";
import { CheckRow, Field } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { canPick, pickPath } from "@/lib/pick";
import { queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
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

function ServerImport() {
  const navigate = useNavigate();
  const [path, setPath] = useState("");
  const [name, setName] = useState("");
  const [eula, setEula] = useState(false);
  const run = useAction({
    run: () =>
      raptr.call("import_server", {
        path: path.trim(),
        name: name.trim() || null,
        accept_eula: eula,
      }),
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

  function submit(e: FormEvent) {
    e.preventDefault();
    if (path.trim()) run.mutate();
  }

  return (
    <Section
      title="A server"
      description="Raptr works out what it is (Paper, Fabric, Forge, Bedrock, Steam games, Terraria, Factorio…) and copies it in. The original stays where it is."
    >
      <form onSubmit={submit} className="flex flex-col gap-4 rounded-lg border bg-card p-4">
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
          <Button type="submit" disabled={!path.trim() || run.isPending}>
            {run.isPending ? "Importing…" : "Import"}
          </Button>
        </div>
      </form>
    </Section>
  );
}

function EggImport({ onImported }: { onImported: (entry: Entry) => void }) {
  const [source, setSource] = useState("");
  const run = useAction({
    run: async () => {
      const s = source.trim();
      const imported = await raptr.call(
        "egg_import",
        /^https?:\/\//.test(s) ? { url: s } : { path: s },
      );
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
          if (source.trim()) run.mutate();
        }}
        className="flex flex-col gap-4 rounded-lg border bg-card p-4"
      >
        <Field label="File or link" htmlFor="egg-source">
          <div className="flex gap-2">
            <Input
              id="egg-source"
              placeholder="https://… or /path/to/egg.json"
              value={source}
              onChange={(e) => setSource(e.target.value)}
              className="font-mono text-xs"
            />
            {canPick && (
              <Button type="button" variant="outline" onClick={() => void browse()}>
                <FileJson data-icon="inline-start" /> File
              </Button>
            )}
          </div>
        </Field>
        <div>
          <Button type="submit" disabled={!source.trim() || run.isPending}>
            {run.isPending ? "Importing…" : "Import the egg"}
          </Button>
        </div>
      </form>
    </Section>
  );
}
