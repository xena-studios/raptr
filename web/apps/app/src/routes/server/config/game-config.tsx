// Any game's config files: the ones its egg names, a click from the editor, with the
// keys Raptr writes into them before each start (a hand edit to one of those is
// replaced, so it's changed under Settings instead).
import { useQuery } from "@tanstack/react-query";
import { FileCog, SlidersHorizontal } from "lucide-react";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";

type ConfigFile = ServerDetails["config_files"][number];

export default function GameConfig({ server }: { server: ServerDetails }) {
  const files = server.config_files;
  return (
    <div className="mx-auto flex max-w-5xl flex-col gap-10 p-6">
      <Section
        title="Config files"
        description={`${server.game ?? "This game"}'s settings files. Open one in the editor; changes are used from the next start.`}
        actions={
          <Button
            nativeButton={false}
            variant="outline"
            size="sm"
            render={<Link to="/servers/$id/$tab" params={{ id: server.id, tab: "settings" }} />}
          >
            <SlidersHorizontal data-icon="inline-start" /> Game settings
          </Button>
        }
      >
        <ul className="flex flex-col gap-2">
          {files.map((f) => (
            <FileRow key={f.path} server={server} file={f} />
          ))}
        </ul>
      </Section>
    </div>
  );
}

function FileRow({ server, file }: { server: ServerDetails; file: ConfigFile }) {
  const { q } = useMachine();
  // Whether it's there yet: most games write theirs at the first start.
  const folder = file.path.includes("/") ? file.path.slice(0, file.path.lastIndexOf("/")) : "";
  const list = useQuery({ ...q.files(server.id, folder), retry: false });
  const exists = list.data?.some((f) => f.path === file.path);
  const fromSettings = file.managed.filter((k) => k.setting);
  return (
    <li className="rounded-lg border bg-card p-3">
      <div className="flex items-start gap-3">
        <FileCog className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate font-mono text-xs font-medium">{file.path}</span>
            <Badge variant="outline" className="text-[0.65rem] uppercase">
              {file.format}
            </Badge>
          </div>
          {file.managed.length > 0 && (
            <p className="mt-1 text-xs text-pretty text-muted-foreground">
              Raptr writes {file.managed.length === 1 ? "one key" : `${file.managed.length} keys`}{" "}
              here before each start
              {fromSettings.length > 0 && (
                <>
                  {" "}
                  from Game settings (
                  {fromSettings
                    .slice(0, 4)
                    .map((k) => k.setting)
                    .join(", ")}
                  {fromSettings.length > 4 && ", …"})
                </>
              )}
              . Change {file.managed.length === 1 ? "it" : "those"} there; an edit in the file is
              replaced.
            </p>
          )}
          {list.isSuccess && !exists && (
            <p className="mt-1 text-xs text-muted-foreground">
              Not there yet: the server writes it when it first starts.
            </p>
          )}
        </div>
        {exists && (
          <Button
            nativeButton={false}
            variant="outline"
            size="sm"
            render={
              <Link
                to="/servers/$id/$tab"
                params={{ id: server.id, tab: "files" }}
                search={{ file: file.path }}
              />
            }
          >
            Edit
          </Button>
        )}
      </div>
    </li>
  );
}
