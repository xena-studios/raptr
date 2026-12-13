// The fake engine's network and activity pieces: a believable week of history, the
// step-by-step join check, DNS records for a domain and the activity summary.
import type { MethodName, Methods } from "../gen/protocol";

type Result<M extends MethodName> = Methods[M]["result"];
type Entry = Result<"activity_list">[number];
export type EntryIn = Pick<Entry, "time" | "kind" | "text"> & Partial<Entry>;

/** An activity entry with the fields it doesn't say left empty. */
export function fill(e: EntryIn): Entry {
  return { actor: null, by: null, detail: null, event: null, subject: null, tab: null, ...e };
}
type Step = Result<"network_check">["steps"][number];

const HOUR = 3_600_000;

/** A week of history for a Minecraft server that's been running: restarts, backups, people. */
export function fakeHistory(game: string, version: string, now = Date.now()): Entry[] {
  const out: Entry[] = [];
  const at = (ms: number) => new Date(ms).toISOString();
  const e = (time: number, rest: Omit<EntryIn, "time">) =>
    out.push(fill({ time: at(time), ...rest }));
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  const people = ["Steve", "Alex", "Notch", "jeb_", "Dinnerbone"];
  for (let d = 6; d >= 0; d--) {
    const day = midnight.getTime() - d * 24 * HOUR;
    // The nightly restart at 4:00, then backups every six hours.
    if (d !== 4 && d !== 6) {
      e(day + 4 * HOUR, {
        kind: "schedule",
        text: "Ran Nightly restart",
        actor: "schedule",
        event: "schedule",
        subject: "Nightly restart",
        tab: "schedules",
      });
      e(day + 4 * HOUR + 60_000, {
        kind: "power",
        text: "Stopped",
        actor: "schedule",
        event: "stop",
      });
      e(day + 4 * HOUR + 90_000, {
        kind: "power",
        text: "Started",
        actor: "schedule",
        event: "start",
      });
    }
    for (const h of [6, 12, 18])
      e(day + h * HOUR, {
        kind: "backup",
        text: "Backed up automatically",
        actor: "auto",
        event: "backup",
        tab: "backups",
      });
    // Evenings: people come and go.
    const evening = d % 3 === 0 ? 4 : d % 2 === 0 ? 3 : 2;
    for (let p = 0; p < evening; p++) {
      const name = people[(d + p) % people.length] as string;
      const join = day + (17 + p * 0.4) * HOUR + d * 300_000;
      e(join, {
        kind: "players",
        text: `${name} joined`,
        event: "join",
        subject: name,
        tab: "players",
      });
      e(join + (1.5 + p * 0.5) * HOUR, {
        kind: "players",
        text: `${name} left`,
        event: "leave",
        subject: name,
        tab: "players",
      });
    }
  }
  const day = (d: number) => midnight.getTime() - d * 24 * HOUR;
  // A crash four days ago, restarted automatically.
  e(day(4) + 21.2 * HOUR, {
    kind: "crash",
    text: "Crashed: ran out of memory",
    actor: "raptr",
    event: "crash",
    detail:
      "java.lang.OutOfMemoryError: Java heap space\nThe server needed more memory than the 2048 MB it has. Give it 3072 MB in Settings.",
    tab: "settings",
  });
  e(day(4) + 21.2 * HOUR + 20_000, {
    kind: "power",
    text: "Restarted after a crash",
    actor: "auto",
    event: "start",
  });
  e(day(5) + 15 * HOUR, {
    kind: "addons",
    text: "Installed EssentialsX 2.21.0",
    actor: "you",
    event: "install",
    subject: "EssentialsX",
    tab: "addons",
  });
  e(day(3) + 16 * HOUR, {
    kind: "settings",
    text: "Changed 2 settings",
    actor: "you",
    event: "settings",
    detail: "Max players: 20 → 30\nView distance: 10 → 8",
    tab: "settings",
  });
  e(day(3) + 16.1 * HOUR, {
    kind: "files",
    text: "Edited server.properties",
    actor: "you",
    event: "edit",
    subject: "server.properties",
    tab: "files",
  });
  e(day(2) + 19 * HOUR, {
    kind: "players",
    text: "Banned Griefer42",
    actor: "you",
    event: "ban",
    subject: "Griefer42",
    detail: "Burned down spawn",
    tab: "players",
  });
  e(day(2) + 19.05 * HOUR, {
    kind: "backup",
    text: "Restored a backup",
    actor: "you",
    event: "restore",
    subject: "Before cleanup",
    tab: "backups",
  });
  e(day(1) + 11 * HOUR, {
    kind: "network",
    text: "Forwarded port 25565 on the router",
    actor: "raptr",
    event: "forward",
    tab: "network",
  });
  e(day(1) + 13 * HOUR, {
    kind: "files",
    text: "Changed simulation-distance with an AI tool",
    actor: "ai",
    event: "edit",
    subject: "server.properties",
    detail: "simulation-distance: 10 → 6",
    tab: "files",
  });
  e(day(6) + 10 * HOUR, {
    kind: "install",
    text: `Installed ${game} ${version}`.trim(),
    actor: "you",
    event: "install",
  });
  return out
    .filter((x) => new Date(x.time).getTime() <= now)
    .sort((a, b) => b.time.localeCompare(a.time));
}

export function filterActivity(
  all: Entry[],
  q: {
    limit?: number | null;
    before?: string | null;
    kinds?: string[] | null;
    search?: string | null;
  },
): Entry[] {
  const needle = q.search?.trim().toLowerCase();
  return all
    .filter((e) => !q.before || e.time < q.before)
    .filter((e) => !q.kinds?.length || q.kinds.includes(e.kind))
    .filter(
      (e) =>
        !needle || [e.text, e.detail, e.subject].some((t) => t?.toLowerCase().includes(needle)),
    )
    .slice(0, q.limit ?? 200);
}

/** Days of uptime, starts, crashes and backups worked out from the log, as the engine does. */
export function summarize(
  all: Entry[],
  running: boolean,
  days: number,
  peaks: (date: string) => number | null,
  now = Date.now(),
): Result<"activity_summary"> {
  const counts: Record<string, number> = {};
  for (const e of all) counts[e.kind] = (counts[e.kind] ?? 0) + 1;
  const asc = [...all].sort((a, b) => a.time.localeCompare(b.time));
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const out: Result<"activity_summary">["days"] = [];
  for (let d = days - 1; d >= 0; d--) {
    const start = new Date(today);
    start.setDate(start.getDate() - d);
    const end = new Date(start);
    end.setDate(end.getDate() + 1);
    const from = start.getTime();
    const to = Math.min(end.getTime(), now);
    const inDay = asc.filter((e) => {
      const t = new Date(e.time).getTime();
      return t >= from && t < end.getTime();
    });
    // Was it up when the day began? The last power event before tells.
    const before = asc.filter(
      (e) =>
        new Date(e.time).getTime() < from && ["start", "stop", "crash"].includes(e.event ?? ""),
    );
    const last = before.at(-1);
    let up = last ? last.event === "start" : false;
    let since = from;
    let secs = 0;
    for (const e of inDay) {
      const t = new Date(e.time).getTime();
      if (e.event === "start" && !up) {
        up = true;
        since = t;
      } else if ((e.event === "stop" || e.event === "crash") && up) {
        up = false;
        secs += (t - since) / 1000;
      }
    }
    if (up && (d > 0 || running)) secs += (to - since) / 1000;
    const date = `${start.getFullYear()}-${String(start.getMonth() + 1).padStart(2, "0")}-${String(start.getDate()).padStart(2, "0")}`;
    out.push({
      date,
      uptime_secs: Math.max(0, Math.round(secs)),
      starts: inDay.filter((e) => e.event === "start").length,
      crashes: inDay.filter((e) => e.kind === "crash").length,
      backups: inDay.filter((e) => e.kind === "backup" && e.event === "backup").length,
      peak_players: peaks(date),
    });
  }
  return { days: out, counts };
}

export function step(
  key: string,
  label: string,
  status: "ok" | "warn" | "fail" | "skipped",
  detail: string,
  fix: string | null = null,
): Step {
  return { key, label, status, detail, fix };
}

/** The records a domain needs, and what the fake DNS has for it. */
export function fakeDomain(
  domain: string,
  port: number,
  publicIp: string,
  playit: string | null,
): Result<"domain_check"> {
  const d = domain.trim().toLowerCase().replace(/\.$/, "");
  // The fake DNS: names that start with "play." have their A record already; nothing else.
  const hasA = d.startsWith("play.");
  const records: Result<"domain_check">["records"] = [];
  if (playit) {
    records.push({
      type: "CNAME",
      name: d,
      value: playit,
      found: null,
      status: "missing",
      optional: false,
    });
  } else {
    records.push({
      type: "A",
      name: d,
      value: publicIp,
      found: hasA ? publicIp : null,
      status: hasA ? "ok" : "missing",
      optional: false,
    });
  }
  const srv = port !== 25565;
  records.push({
    type: "SRV",
    name: `_minecraft._tcp.${d}`,
    value: `0 5 ${port} ${d}`,
    found: null,
    status: "missing",
    optional: !srv,
  });
  const works = records.every((r) => r.optional || r.status === "ok");
  return { domain: d, records, works, join_with: srv ? `${d}:${port}` : d };
}
