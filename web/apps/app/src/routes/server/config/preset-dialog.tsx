// A preset's preview: every setting it changes, from what it is now to what it'll be,
// file by file, and what it can't change on this server. Apply saves them all.
import { ArrowRight } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { parseProperties, setProperties } from "@/lib/properties";
import type { ServerDetails } from "@/lib/types";
import { yamlGet, yamlSet } from "@/lib/yaml-lines";
import {
  type ConfigPath,
  PRESET_FILES,
  type Preset,
  same,
  TUNABLES,
  type Tunable,
} from "./presets";
import { type ConfigText, saveConfig, saveFailed } from "./use-config";

export type Texts = Partial<Record<ConfigPath, ConfigText | undefined>>;

interface Row {
  tunable: Tunable;
  now: string | undefined;
  next: string;
}

/** What each of the preset's settings is now, for the ones this server has. */
function rows(preset: Preset, texts: Texts): { rows: Row[]; skipped: ConfigPath[] } {
  const out: Row[] = [];
  const skipped: ConfigPath[] = [];
  for (const file of PRESET_FILES) {
    const text = texts[file]?.text;
    const mine = TUNABLES.filter((t) => t.file === file && preset.values[t.id] !== undefined);
    if (text == null) {
      if (mine.length) skipped.push(file);
      continue;
    }
    const values =
      file === "server.properties"
        ? parseProperties(text)
        : yamlGet(
            text,
            mine.map((t) => t.key),
          );
    for (const t of mine) {
      const now = values.get(t.key);
      // YAML settings the file doesn't have can't be set by a line edit.
      if (now === undefined && file !== "server.properties") continue;
      out.push({ tunable: t, now, next: preset.values[t.id] ?? "" });
    }
  }
  return { rows: out, skipped };
}

export function presetState(preset: Preset, texts: Texts) {
  const r = rows(preset, texts);
  return { inUse: r.rows.length > 0 && r.rows.every((x) => same(x.now, x.next)) };
}

const FILE_WORDS: Record<ConfigPath, string> = {
  "server.properties": "server.properties",
  "spigot.yml": "spigot.yml (Spigot and Paper)",
  "bukkit.yml": "bukkit.yml (Spigot and Paper)",
  "config/paper-world-defaults.yml": "paper-world-defaults.yml (Paper)",
};

export function PresetDialog({
  server,
  preset,
  texts,
  onClose,
}: {
  server: ServerDetails;
  preset: Preset | null;
  texts: Texts;
  onClose: () => void;
}) {
  const [applying, setApplying] = useState(false);
  const r = preset ? rows(preset, texts) : { rows: [], skipped: [] };
  const changes = r.rows.filter((x) => !same(x.now, x.next));
  const running = server.state === "running" || server.state === "starting";

  async function apply() {
    if (!preset) return;
    setApplying(true);
    let saved = 0;
    try {
      for (const file of PRESET_FILES) {
        const mine = changes.filter((x) => x.tunable.file === file);
        const before = texts[file];
        if (!mine.length || !before || before.text == null) continue;
        const set = Object.fromEntries(mine.map((x) => [x.tunable.key, x.next]));
        const text =
          file === "server.properties"
            ? setProperties(before.text, set)
            : yamlSet(before.text, set).text;
        try {
          await saveConfig(server, file, before, text);
          saved += mine.length;
        } catch (e) {
          saveFailed(server, file, e);
          return;
        }
      }
      toast.success(
        `${preset.name} is set`,
        `${saved} ${saved === 1 ? "setting" : "settings"} changed${running ? "; restart the server to use them" : ""}.`,
      );
      onClose();
    } finally {
      setApplying(false);
    }
  }

  const byFile = PRESET_FILES.map((f) => ({
    file: f,
    rows: r.rows.filter((x) => x.tunable.file === f),
  })).filter((g) => g.rows.length);

  return (
    <Dialog open={preset !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-2xl">
        <DialogHeader>
          <DialogTitle>{preset?.name}</DialogTitle>
          <DialogDescription>
            {preset?.summary}{" "}
            {changes.length === 0
              ? "Everything it sets is already so."
              : `${changes.length} ${changes.length === 1 ? "setting changes" : "settings change"}; the rest are already so.`}
          </DialogDescription>
        </DialogHeader>
        <div className="-mx-1 flex max-h-[55vh] flex-col gap-4 overflow-y-auto px-1">
          {byFile.map((g) => (
            <section key={g.file}>
              <h3 className="mb-1 font-mono text-[0.65rem] tracking-[0.18em] text-muted-foreground uppercase">
                {FILE_WORDS[g.file]}
              </h3>
              <ul className="divide-y rounded-lg border bg-card">
                {g.rows.map((x) => {
                  const changing = !same(x.now, x.next);
                  return (
                    <li
                      key={x.tunable.id}
                      className={cn(
                        "flex items-center gap-3 px-3 py-1.5 text-sm",
                        !changing && "text-muted-foreground",
                      )}
                    >
                      <span className="min-w-0 flex-1 truncate" title={x.tunable.key}>
                        {x.tunable.label}
                      </span>
                      <span className="flex shrink-0 items-center gap-1.5 font-mono text-xs tabular-nums">
                        {changing ? (
                          <>
                            <span className="text-muted-foreground line-through decoration-muted-foreground/50">
                              {x.now ?? "unset"}
                            </span>
                            <ArrowRight className="size-3 text-muted-foreground" />
                            <span className="font-semibold text-brand">{x.next}</span>
                          </>
                        ) : (
                          <span>{x.next}</span>
                        )}
                      </span>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))}
          {r.skipped.length > 0 && (
            <p className="text-xs text-pretty text-muted-foreground">
              Not on this server, so left out: {r.skipped.map((f) => FILE_WORDS[f]).join(", ")}.{" "}
              {r.skipped.includes("server.properties")
                ? "The server makes its files at its first start; come back after it."
                : "They come with Paper; a Paper server gets every setting here."}
            </p>
          )}
        </div>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            {changes.length ? "Cancel" : "Close"}
          </Button>
          {changes.length > 0 && (
            <Button onClick={() => void apply()} disabled={applying}>
              {applying
                ? "Saving…"
                : `Apply ${changes.length} ${changes.length === 1 ? "change" : "changes"}`}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
