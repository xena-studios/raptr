// New servers from a blueprint in Git (or a folder): find its servers, pick which to
// make, accept the EULA, and Raptr makes them, linked and grouped under its name.
import { useMutation } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { ChevronRight } from "lucide-react";
import { useState } from "react";
import { CheckRow, Field } from "@/components/form";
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
import { toast } from "@/components/ui/toast";
import { message } from "@/lib/errors";
import { queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import { repoName } from "../server/settings/blueprint";

export function FromBlueprintDialog({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [repo, setRepo] = useState("");
  const [ref, setRef] = useState("");
  const [path, setPath] = useState("");
  const [servers, setServers] = useState<string[] | null>(null);
  const [picked, setPicked] = useState<string[]>([]);
  const [eula, setEula] = useState(false);
  const where = { repo: repo.trim(), ref: ref.trim() || null, path: path.trim() || null };

  const find = useMutation({
    mutationFn: () => raptr.call("blueprint_servers", where),
    onSuccess: (r) => {
      setServers(r.servers);
      setPicked(r.servers);
    },
  });
  const make = useMutation({
    mutationFn: () =>
      raptr.call("blueprint_create", {
        ...where,
        // Empty means all of them.
        servers: picked.length === servers?.length ? [] : picked,
        accept_eula: eula,
        confirm: true,
      }),
    onSuccess: (r) => {
      void queryClient.invalidateQueries({ queryKey: ["servers"] });
      const n = r.ids.length;
      toast.success(
        `Made ${n} ${n === 1 ? "server" : "servers"} from ${repoName(where.repo)}`,
        "They sync from the blueprint once they're installed.",
      );
      onClose();
      const first = r.ids[0];
      if (first) void navigate({ to: "/servers/$id/$tab", params: { id: first, tab: "console" } });
    },
  });
  // Changing where it is means finding its servers again.
  const edit = (set: (v: string) => void) => (v: string) => {
    set(v);
    setServers(null);
    find.reset();
    make.reset();
  };
  const error = find.error ?? make.error;
  const n = picked.length;

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>New servers from a blueprint</DialogTitle>
          <DialogDescription>
            Raptr makes the blueprint's servers, linked to it and grouped under its name.
          </DialogDescription>
        </DialogHeader>
        <form
          id="from-blueprint"
          className="flex flex-col gap-4"
          onSubmit={(e) => {
            e.preventDefault();
            if (!where.repo) return;
            if (servers) {
              if (n > 0 && eula) make.mutate();
            } else find.mutate();
          }}
        >
          <Field
            label="Blueprint"
            htmlFor="new-bp-repo"
            help="A GitHub repo like owner/repo, any Git link, or a folder on this computer."
          >
            <Input
              id="new-bp-repo"
              autoFocus
              autoComplete="off"
              spellCheck={false}
              placeholder="owner/repo"
              value={repo}
              onChange={(e) => edit(setRepo)(e.target.value)}
            />
          </Field>
          <Field label="Branch" htmlFor="new-bp-ref" help="Leave empty for its main branch.">
            <Input
              id="new-bp-ref"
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
              htmlFor="new-bp-path"
              help="The folder with raptr-blueprint.toml, when it isn't at the top, in server/ or in deploy/."
            >
              <Input
                id="new-bp-path"
                autoComplete="off"
                spellCheck={false}
                placeholder="Found by itself"
                value={path}
                onChange={(e) => edit(setPath)(e.target.value)}
              />
            </Field>
          </details>
          {servers && servers.length === 0 && (
            <p className="text-sm text-warn-text">This blueprint has no servers.</p>
          )}
          {servers && servers.length > 0 && (
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-2 text-sm font-medium">Servers to make</legend>
              <div className="flex flex-col gap-2 rounded-lg border bg-card p-3">
                {servers.map((s) => (
                  <CheckRow
                    key={s}
                    checked={picked.includes(s)}
                    onChange={(on) =>
                      setPicked(
                        on
                          ? servers.filter((x) => x === s || picked.includes(x))
                          : picked.filter((x) => x !== s),
                      )
                    }
                  >
                    <span className="font-mono text-xs">{s}</span>
                  </CheckRow>
                ))}
              </div>
            </fieldset>
          )}
          {servers && servers.length > 0 && (
            <>
              <CheckRow checked={eula} onChange={setEula}>
                <span className="text-muted-foreground">
                  I accept{" "}
                  <a
                    className="text-brand underline-offset-4 hover:underline"
                    href="https://aka.ms/MinecraftEULA"
                    target="_blank"
                    rel="noreferrer"
                  >
                    Minecraft's EULA
                  </a>
                </span>
              </CheckRow>
              <p className="text-xs text-pretty text-muted-foreground">
                A blueprint brings plugins, which are code that runs on your computer. Make servers
                only from blueprints you trust.
              </p>
            </>
          )}
          {error && (
            <p role="alert" className="text-xs text-danger-text">
              {message(error)}
            </p>
          )}
        </form>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          {servers ? (
            <Button
              type="submit"
              form="from-blueprint"
              disabled={n === 0 || !eula || make.isPending}
            >
              {make.isPending ? "Making…" : `Make ${n} ${n === 1 ? "server" : "servers"}`}
            </Button>
          ) : (
            <Button type="submit" form="from-blueprint" disabled={!where.repo || find.isPending}>
              {find.isPending ? "Looking…" : "Find servers"}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
