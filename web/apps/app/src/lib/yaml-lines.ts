// Reading and changing values in YAML config files (spigot.yml, bukkit.yml, Paper's
// configs) line by line, so comments, order and everything else stay exactly as they
// were. A value is changed where it is; a key that's missing is added under its parent
// when the parent is there (a map such as `entity-per-chunk-save-limit`), and a plain
// value can become a small map (`hard: default` → `hard: {horizontal, vertical}`).

interface Node {
  line: number;
  indent: number;
  /** Where the value starts and ends on its line (any comment after it stays). */
  start: number;
  end: number;
  /** The value, or null for a map (its children are on the lines below). */
  value: string | null;
  /** The last line that belongs to it (its children, for a map). */
  last: number;
}

/** A value to set: plain, or a map of plain values one level down. */
export type YamlValue = string | Record<string, string>;

const KEY = /^(\s*)("[^"]*"|'[^']*'|[^\s#'"-][^:#]*?|-[^\s:#][^:#]*?):(?=\s|$)(\s*)/;

/** Every `a.b.c` key path in the file. */
function scan(lines: string[]): Map<string, Node> {
  const found = new Map<string, Node>();
  const stack: { indent: number; key: string; node: Node }[] = [];
  let lastContent = -1;
  const close = (indent: number) => {
    while (stack.length && (stack.at(-1)?.indent ?? 0) >= indent) {
      const top = stack.pop();
      if (top) top.node.last = Math.max(top.node.line, lastContent);
    }
  };
  lines.forEach((text, line) => {
    const t = text.trimStart();
    if (!t || t.startsWith("#")) return;
    const m = KEY.exec(text);
    const indent = text.length - t.length;
    if (!m) {
      // A list item or a continuation: it belongs to whatever is open above.
      lastContent = line;
      return;
    }
    close(indent);
    const key = (m[2] ?? "").replace(/^(["'])(.*)\1$/, "$2");
    const start = m[0].length;
    const rest = text.slice(start);
    const mapping = !rest || rest.startsWith("#");
    const end = mapping ? start : start + valueLength(rest);
    const node: Node = {
      line,
      indent,
      start,
      end,
      value: mapping ? null : unquote(text.slice(start, end)),
      last: line,
    };
    stack.push({ indent, key, node });
    found.set(stack.map((s) => s.key).join("."), node);
    lastContent = line;
  });
  close(-1);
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
 *  that isn't in the file, or is a map, is left out. */
export function yamlGet(text: string, paths: string[]): Map<string, string> {
  const found = scan(text.split(/\r?\n/));
  const out = new Map<string, string>();
  for (const p of paths) {
    const v = found.get(p)?.value;
    if (v != null) out.set(p, v);
  }
  return out;
}

/** Whether the file has this path (a value or a map). */
export function yamlHas(text: string, path: string): boolean {
  return scan(text.split(/\r?\n/)).has(path);
}

/** Whether `path` could be set: it's there, or its parent map is. */
export function yamlCanSet(text: string, path: string): boolean {
  const found = scan(text.split(/\r?\n/));
  if (found.has(path)) return true;
  const parent = found.get(path.slice(0, path.lastIndexOf(".")));
  return parent !== undefined && (parent.value === null || parent.value === "{}");
}

/** The text with these values set, and the paths it couldn't set (left out). */
export function yamlSet(
  text: string,
  changes: Record<string, YamlValue>,
): { text: string; missing: string[] } {
  const newline = text.includes("\r\n") ? "\r\n" : "\n";
  let lines = text.split(/\r?\n/);
  const missing: string[] = [];
  for (const [path, value] of Object.entries(changes)) {
    const next = setOne(lines, path, value);
    if (next) lines = next;
    else missing.push(path);
  }
  return { text: lines.join(newline), missing };
}

/** The lines with one value set, or null if it can't be. */
function setOne(lines: string[], path: string, value: YamlValue): string[] | null {
  const found = scan(lines);
  const node = found.get(path);
  if (typeof value === "object") {
    // A map already there: set each of its values.
    if (node && node.value === null) {
      let out: string[] | null = lines;
      for (const [k, v] of Object.entries(value)) {
        out = out && setOne(out, `${path}.${k}`, v);
      }
      return out;
    }
    if (node) {
      // A plain value becomes a map.
      const line = lines[node.line] ?? "";
      const head = line.slice(0, node.start).trimEnd();
      const pad = " ".repeat(node.indent + 2);
      const children = Object.entries(value).map(([k, v]) => `${pad}${k}: ${format(v)}`);
      return [...lines.slice(0, node.line), head, ...children, ...lines.slice(node.line + 1)];
    }
  } else if (node && node.value !== null) {
    const line = lines[node.line] ?? "";
    const out = [...lines];
    out[node.line] = `${line.slice(0, node.start)}${format(value)}${line.slice(node.end)}`;
    return out;
  } else if (node) return null;

  // Missing: added under its parent, if its parent is a map.
  const dot = path.lastIndexOf(".");
  if (dot === -1) return null;
  const parent = found.get(path.slice(0, dot));
  if (!parent || (parent.value !== null && parent.value !== "{}")) return null;
  const key = path.slice(dot + 1);
  const out = [...lines];
  let indent = parent.indent + 2;
  if (parent.value === "{}") {
    // An empty map written inline: it opens up.
    const line = out[parent.line] ?? "";
    out[parent.line] = `${line.slice(0, parent.start).trimEnd()}${line.slice(parent.end)}`;
  } else {
    // Line up with its siblings.
    const sibling = [...found.entries()].find(
      ([p, n]) => p.startsWith(`${path.slice(0, dot)}.`) && !p.slice(dot + 1).includes(".") && n,
    );
    if (sibling) indent = sibling[1].indent;
  }
  const pad = " ".repeat(indent);
  const added =
    typeof value === "object"
      ? [`${pad}${key}:`, ...Object.entries(value).map(([k, v]) => `${pad}  ${k}: ${format(v)}`)]
      : [`${pad}${key}: ${format(value)}`];
  out.splice(parent.last + 1, 0, ...added);
  return out;
}
