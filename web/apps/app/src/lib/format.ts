import type { ServerState, ServerSummary } from "./types";

export function bytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

export function megabytes(mb: number): string {
  return mb >= 1024 ? `${(mb / 1024).toFixed(mb % 1024 === 0 ? 0 : 1)} GB` : `${Math.round(mb)} MB`;
}

const rtf = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });

/** "3 minutes ago", "yesterday". */
export function ago(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return "never";
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return iso;
  const s = Math.round((t - now) / 1000);
  const abs = Math.abs(s);
  if (abs < 45) return "just now";
  if (abs < 3600) return rtf.format(Math.round(s / 60), "minute");
  if (abs < 86400) return rtf.format(Math.round(s / 3600), "hour");
  if (abs < 86400 * 30) return rtf.format(Math.round(s / 86400), "day");
  return new Date(t).toLocaleDateString();
}

export function dateTime(iso: string | null | undefined): string {
  if (!iso) return "";
  const t = Date.parse(iso);
  return Number.isNaN(t) ? iso : new Date(t).toLocaleString();
}

export const stateLabel: Record<ServerState, string> = {
  installing: "Installing",
  install_failed: "Install failed",
  starting: "Starting",
  running: "Running",
  stopping: "Stopping",
  crashed: "Crashed",
  stopped: "Stopped",
};

export type Tone = "ok" | "warn" | "danger" | "idle";

export function stateTone(state: ServerState): Tone {
  switch (state) {
    case "running":
      return "ok";
    case "starting":
    case "stopping":
    case "installing":
      return "warn";
    case "crashed":
    case "install_failed":
      return "danger";
    default:
      return "idle";
  }
}

/** Whether a server can be started now (the engine's rule: stopped or crashed). */
export function canStart(state: ServerState): boolean {
  return state === "stopped" || state === "crashed";
}

export function isUp(state: ServerState): boolean {
  return state === "running" || state === "starting";
}

/** A server's game and version, as one line. */
export function gameLine(s: Pick<ServerSummary, "game" | "version">): string {
  return [s.game, s.version].filter(Boolean).join(" ");
}

/** "3/20", or "3" when the game doesn't say how many it takes (a max of 0). */
export function playerCount(p: { online: number; max: number }): string {
  return p.max > 0 ? `${p.online}/${p.max}` : `${p.online}`;
}

/** A terminal's text from its rows: a row the terminal wrapped joins the one before it,
 *  so a long line copies as one line. */
export function terminalText(
  length: number,
  row: (
    i: number,
  ) => { isWrapped: boolean; translateToString(trimRight?: boolean): string } | undefined,
): string {
  const lines: string[] = [];
  for (let i = 0; i < length; i++) {
    const line = row(i);
    // Spaces at the end of a row that goes on in the next are part of the line.
    const text = line?.translateToString(!row(i + 1)?.isWrapped) ?? "";
    if (line?.isWrapped && lines.length) lines[lines.length - 1] += text;
    else lines.push(text);
  }
  return lines.join("\n").trimEnd();
}
