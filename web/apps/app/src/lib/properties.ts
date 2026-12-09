// `.properties` files (server.properties): read into keys and values, and change values
// in place, keeping comments, order and every other line as it was. Values are
// unescaped the way Java reads them (`\:`, `§`) and escaped again when written.

/** Each key and its value, in the file's order. */
export function parseProperties(text: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const line of text.split(/\r?\n/)) {
    const kv = split(line);
    if (kv) out.set(kv[0], decode(kv[1]));
  }
  return out;
}

/** The text with `changes` set: lines with those keys are replaced where they are,
 *  and keys the file doesn't have yet are added at the end. */
export function setProperties(text: string, changes: Record<string, string>): string {
  const pending = new Map(Object.entries(changes));
  const newline = text.includes("\r\n") ? "\r\n" : "\n";
  const lines = text.length ? text.replace(/\r?\n$/, "").split(/\r?\n/) : [];
  const out = lines.map((line) => {
    const kv = split(line);
    if (!kv || !pending.has(kv[0])) return line;
    const value = pending.get(kv[0]) ?? "";
    pending.delete(kv[0]);
    return `${kv[0]}=${encode(value)}`;
  });
  for (const [key, value] of pending) out.push(`${key}=${encode(value)}`);
  return `${out.join(newline)}${newline}`;
}

function split(line: string): [string, string] | null {
  const t = line.trimStart();
  if (!t || t.startsWith("#") || t.startsWith("!")) return null;
  // The key ends at the first unescaped `=`, `:` or space.
  let i = 0;
  while (i < t.length) {
    const c = t[i];
    if (c === "\\") i += 2;
    else if (c === "=" || c === ":" || c === " " || c === "\t") break;
    else i++;
  }
  const key = t.slice(0, i);
  let rest = t.slice(i).replace(/^[ \t]*[=:]?[ \t]*/, "");
  // A plain separator of spaces only.
  if (rest === t.slice(i)) rest = rest.trimStart();
  return key ? [decode(key), rest] : null;
}

function decode(s: string): string {
  return s.replace(/\\(u[0-9a-fA-F]{4}|.)/g, (_, e: string) => {
    if (e.length === 5) return String.fromCharCode(Number.parseInt(e.slice(1), 16));
    return e === "n" ? "\n" : e === "t" ? "\t" : e === "r" ? "\r" : e;
  });
}

function encode(s: string): string {
  return s.replace(/[\\:=\n\r\t]|[^\x20-\x7e]/g, (c) => {
    if (c === "\n") return "\\n";
    if (c === "\r") return "\\r";
    if (c === "\t") return "\\t";
    if (c === "\\" || c === ":" || c === "=") return `\\${c}`;
    return `\\u${c.charCodeAt(0).toString(16).padStart(4, "0").toUpperCase()}`;
  });
}
