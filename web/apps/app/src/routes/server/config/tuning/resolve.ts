// Planned settings against the server's own files: where each one lives here, what
// it is now, and the edits that make it so (keeping every file's comments and order).
import { parseProperties, setProperties } from "@/lib/properties";
import { type YamlValue, yamlCanSet, yamlGet, yamlSet } from "@/lib/yaml-lines";
import type { ConfigText } from "../use-config";
import type { Planned } from "./plan";
import {
  BY_ID,
  type ConfigPath,
  PAPER_WORLD,
  TUNING_FILES,
  type TuneSetting,
  type Where,
} from "./settings";

export type Texts = Partial<Record<ConfigPath, ConfigText | undefined>>;

export interface Row {
  setting: TuneSetting;
  planned: Planned;
  /** Where it lives on this server, or null if this server doesn't have it. */
  where: Where | null;
  /** What it is now (undefined: not written yet). */
  now: string | undefined;
}

/** Two values the same, as numbers when both are ("3" and "3.0"). */
export function same(a: string | undefined, b: string): boolean {
  if (a === undefined) return false;
  const x = Number(a);
  const y = Number(b);
  if (a.trim() !== "" && b.trim() !== "" && !Number.isNaN(x) && !Number.isNaN(y)) return x === y;
  return a.trim().toLowerCase() === b.trim().toLowerCase();
}

export const hasPaper = (texts: Texts) => texts[PAPER_WORLD]?.text != null;

function current(text: string, w: Where, despawn: boolean): string | undefined {
  if (w.file === "server.properties") return parseProperties(text).get(w.path);
  if (despawn) {
    const long = yamlGet(text, [`${w.path}.horizontal`]).get(`${w.path}.horizontal`);
    if (long !== undefined) return long;
  }
  return yamlGet(text, [w.path]).get(w.path);
}

/** Where a setting lives on this server, and its value there. */
export function locate(
  s: TuneSetting,
  texts: Texts,
): { where: Where | null; now: string | undefined } {
  const paper = hasPaper(texts);
  let fallback: { where: Where; now: string | undefined } | null = null;
  for (const w of s.where) {
    if (w.withoutPaper && paper) continue;
    const text = texts[w.file]?.text;
    if (text == null) continue;
    const now = current(text, w, s.kind.type === "despawn");
    if (w.file === "server.properties") return { where: w, now };
    if (now !== undefined) {
      if (w.defer?.includes(now)) {
        fallback ??= { where: w, now };
        continue;
      }
      return { where: w, now };
    }
    if (w.add && yamlCanSet(text, w.path)) return { where: w, now: undefined };
  }
  return fallback ?? { where: null, now: undefined };
}

export function resolve(planned: Planned[], texts: Texts): Row[] {
  return planned.flatMap((p) => {
    const setting = BY_ID.get(p.id);
    if (!setting) return [];
    return [{ setting, planned: p, ...locate(setting, texts) }];
  });
}

/** A despawn range as Paper reads it: the long form (sideways only) where Paper has it. */
function despawnValue(text: string, path: string, value: string): YamlValue {
  const vertical = yamlGet(text, [`${path}.vertical`]).get(`${path}.vertical`);
  if (vertical !== undefined) return { horizontal: value, vertical };
  const now = yamlGet(text, [path]).get(path);
  // Older Paper wrote plain numbers and has no long form.
  if (now !== undefined && now !== "default") return value;
  return value === "default" ? "default" : { horizontal: value, vertical: "default" };
}

/** Each file's new text, for these settings and values. */
export function edits(
  rows: { row: Row; value: string }[],
  texts: Texts,
): { file: ConfigPath; before: ConfigText; text: string; count: number }[] {
  const out: { file: ConfigPath; before: ConfigText; text: string; count: number }[] = [];
  for (const file of TUNING_FILES) {
    const mine = rows.filter((r) => r.row.where?.file === file);
    const before = texts[file];
    if (!mine.length || !before || before.text == null) continue;
    let text = before.text;
    if (file === "server.properties") {
      text = setProperties(
        text,
        Object.fromEntries(mine.map((r) => [r.row.where?.path ?? "", r.value])),
      );
    } else {
      const changes: Record<string, YamlValue> = {};
      for (const r of mine) {
        const path = r.row.where?.path ?? "";
        changes[path] =
          r.row.setting.kind.type === "despawn" ? despawnValue(text, path, r.value) : r.value;
      }
      text = yamlSet(text, changes).text;
    }
    out.push({ file, before, text, count: mine.length });
  }
  return out;
}
