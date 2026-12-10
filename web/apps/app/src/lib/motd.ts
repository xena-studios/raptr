// Minecraft's § formatting codes, as runs of text with their colour and style, for
// showing a server's description the way the multiplayer list does.

export type MotdRun = {
  text: string;
  color: string | null;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strike: boolean;
  obfuscated: boolean;
};

/** The game's 16 colours, by code. */
export const MOTD_COLORS: Record<string, string> = {
  "0": "#000000",
  "1": "#0000AA",
  "2": "#00AA00",
  "3": "#00AAAA",
  "4": "#AA0000",
  "5": "#AA00AA",
  "6": "#FFAA00",
  "7": "#AAAAAA",
  "8": "#555555",
  "9": "#5555FF",
  a: "#55FF55",
  b: "#55FFFF",
  c: "#FF5555",
  d: "#FF55FF",
  e: "#FFFF55",
  f: "#FFFFFF",
};

/** server.properties writes § as § and new lines as \n; both mean the real thing here. */
function unescapeMotd(text: string): string {
  return text.replace(/\\u00a7/gi, "§").replace(/\\n/g, "\n");
}

/** Splits a description into lines of styled runs. Unknown codes are dropped. */
export function parseMotd(text: string): MotdRun[][] {
  const lines: MotdRun[][] = [[]];
  const plain = (): Omit<MotdRun, "text"> => ({
    color: null,
    bold: false,
    italic: false,
    underline: false,
    strike: false,
    obfuscated: false,
  });
  let style = plain();
  let buf = "";
  const flush = () => {
    if (buf) (lines.at(-1) as MotdRun[]).push({ text: buf, ...style });
    buf = "";
  };
  const src = unescapeMotd(text);
  for (let i = 0; i < src.length; i++) {
    const ch = src[i] as string;
    if (ch === "§") {
      const code = (src[i + 1] ?? "").toLowerCase();
      i++;
      flush();
      if (code in MOTD_COLORS) style = { ...plain(), color: MOTD_COLORS[code] ?? null };
      else if (code === "l") style = { ...style, bold: true };
      else if (code === "o") style = { ...style, italic: true };
      else if (code === "n") style = { ...style, underline: true };
      else if (code === "m") style = { ...style, strike: true };
      else if (code === "k") style = { ...style, obfuscated: true };
      else if (code === "r") style = plain();
      continue;
    }
    if (ch === "\n") {
      flush();
      lines.push([]);
      continue;
    }
    buf += ch;
  }
  flush();
  return lines;
}

/** The description without its codes. */
export function plainMotd(text: string): string {
  return parseMotd(text)
    .map((l) => l.map((r) => r.text).join(""))
    .join("\n");
}
