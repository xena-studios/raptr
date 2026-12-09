// Reading and changing single values in YAML config files (spigot.yml, bukkit.yml,
// Paper's configs) line by line, so comments, order and everything else stay exactly
// as they were. Only values that are already in the file are changed: these servers
// write every setting at their first start.

interface Found {
  line: number;
  /** Where the value starts and ends on its line (any comment after it stays). */
  start: number;
  end: number;
  value: string;
}

const KEY = /^(\s*)("[^"]*"|'[^']*'|[^\s#'"-][^:#]*?|-[^\s:#][^:#]*?):(?=\s|$)(\s*)/;

/** Every `a.b.c` key path with a plain value on its own line. */
function scan(lines: string[]): Map<string, Found> {
  const found = new Map<string, Found>();
  const stack: { indent: number; key: string }[] = [];
  lines.forEach((text, line) => {
    const m = KEY.exec(text);
    if (!m) return;
    const indent = m[1]?.length ?? 0;
    const key = (m[2] ?? "").replace(/^(["'])(.*)\1$/, "$2");
    while (stack.length && (stack.at(-1)?.indent ?? 0) >= indent) stack.pop();
    stack.push({ indent, key });
    const start = m[0].length;
    const rest = text.slice(start);
    if (!rest || rest.startsWith("#")) return;
    const end = start + valueLength(rest);
    found.set(stack.map((s) => s.key).join("."), {
      line,
      start,
      end,
      value: unquote(text.slice(start, end)),
    });
  });
  return found;
}

function valueLength(rest: string): number {
  const q = rest[0];
  if (q === '"' || q === "'") {
    for (let i = 1; i < rest.length; i++) {
      if (q === '"' && rest[i] === "\\") i++;
      else if (rest[i] === q) {
        if (q === "'" && rest[i + 1] === "'") i++;
        else return i + 1;
      }
    }
    return rest.length;
  }
  const comment = rest.search(/\s#/);
  return (comment === -1 ? rest : rest.slice(0, comment)).trimEnd().length;
}

function unquote(v: string): string {
  if (v.startsWith('"') && v.endsWith('"') && v.length > 1) {
    try {
      return JSON.parse(v) as string;
    } catch {
      return v.slice(1, -1);
    }
  }
  if (v.startsWith("'") && v.endsWith("'") && v.length > 1)
    return v.slice(1, -1).replace(/''/g, "'");
  return v;
}

function format(value: string): string {
  if (/^[A-Za-z0-9_.+-]+$/.test(value) && !/^(~|null|yes|no|on|off)$/i.test(value)) return value;
  return JSON.stringify(value);
}

/** The values at these key paths (`world-settings.default.mob-spawn-range`); a path
 *  that isn't in the file is left out. */
export function yamlGet(text: string, paths: string[]): Map<string, string> {
  const found = scan(text.split(/\r?\n/));
  const out = new Map<string, string>();
  for (const p of paths) {
    const f = found.get(p);
    if (f) out.set(p, f.value);
  }
  return out;
}

/** The text with these values set, and the paths it doesn't have (left out). */
export function yamlSet(
  text: string,
  changes: Record<string, string>,
): { text: string; missing: string[] } {
  const newline = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.split(/\r?\n/);
  const found = scan(lines);
  const missing: string[] = [];
  for (const [path, value] of Object.entries(changes)) {
    const f = found.get(path);
    if (!f) {
      missing.push(path);
      continue;
    }
    const line = lines[f.line] ?? "";
    lines[f.line] = `${line.slice(0, f.start)}${format(value)}${line.slice(f.end)}`;
  }
  return { text: lines.join(newline), missing };
}
