// A database host's health on its page: how it's doing (uptime, CPU, memory, connections
// and disk, with their recent history while the page is open) and what happened to it
// lately (starts, stops, backups, alerts). The numbers come as events while the page
// is open; asking for them every half minute keeps the host watched.
import { useQuery } from "@tanstack/react-query";
import {
  Archive,
  Clock,
  Cpu,
  Database as DatabaseIcon,
  HardDrive,
  MemoryStick,
  Plug,
  Power,
  TriangleAlert,
} from "lucide-react";
import { Failed, Loading } from "@/components/empty";
import { Section } from "@/components/page";
import { Stat } from "@/components/stat";
import { cn } from "@/lib/cn";
import { ago, bytes, dateTime, megabytes } from "@/lib/format";
import { useDbStats, useMachine } from "@/lib/machine";
import type { DbHost } from "./shared";

/** "3 d 4 h", "2 h 14 min", "5 min". */
export function uptime(since: string, now = Date.now()): string {
  const s = Math.max(0, Math.floor((now - Date.parse(since)) / 1000));
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const m = Math.floor((s % 3600) / 60);
  if (d > 0) return `${d} d ${h} h`;
  if (h > 0) return `${h} h ${m} min`;
  return `${m} min`;
}

/** Nearly full or near the most, as the engine's alerts see it. */
export function nearly(used: number, of: number): boolean {
  return of > 0 && used / of >= 0.9;
}

export function HostHealth({ host: h }: { host: DbHost }) {
  const { q } = useMachine();
  const running = h.state === "running";
  const metrics = useQuery(q.dbMetrics(h.id));
  const samples = useDbStats(h.id);
  const m = metrics.data;
  const on = running && m?.state === "running";
  const dash = "—";
  const cpu = on && m.cpu_percent != null ? `${Math.round(m.cpu_percent * 10) / 10}%` : dash;
  const memory =
    on && m.memory_mb != null
      ? `${megabytes(m.memory_mb)} of ${megabytes(m.memory_limit_mb)}`
      : dash;
  const connections =
    on && m.connections != null && m.max_connections != null
      ? `${m.connections} of ${m.max_connections}`
      : dash;
  const freeDisk =
    on && m.disk_free_bytes != null && m.disk_total_bytes != null
      ? { free: m.disk_free_bytes, total: m.disk_total_bytes }
      : null;
  const warnings: string[] = [];
  if (freeDisk && nearly(freeDisk.total - freeDisk.free, freeDisk.total))
    warnings.push("The disk its data is on is nearly full.");
  if (
    on &&
    m.connections != null &&
    m.max_connections != null &&
    nearly(m.connections, m.max_connections)
  )
    warnings.push("Its connections are near the most it takes.");

  return (
    <Section
      title="Health"
      description={running ? "Live while this page is open." : "Its numbers show while it runs."}
    >
      {metrics.isPending ? (
        <Loading />
      ) : metrics.isError ? (
        <Failed error={metrics.error} retry={() => void metrics.refetch()} />
      ) : (
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3">
          <Stat
            icon={Clock}
            label="Up for"
            value={on && m.started_at ? uptime(m.started_at) : "Not running"}
            hint={on && m.started_at ? `Since ${dateTime(m.started_at)}` : undefined}
          />
          <Stat icon={Cpu} label="CPU" value={cpu} line={samples.map((s) => s.cpu)} />
          <Stat
            icon={MemoryStick}
            label="Memory"
            value={memory}
            line={samples.map((s) => s.memory)}
          />
          <Stat
            icon={Plug}
            label="Connections"
            value={connections}
            line={samples.map((s) => s.connections)}
            hint="Open connections, against the most it takes (more memory, more connections)."
          />
          <Stat
            icon={DatabaseIcon}
            label="Data"
            value={on && m.volume_bytes != null ? bytes(m.volume_bytes) : dash}
            hint="What its data takes on disk, every database and the engine's own files."
          />
          <Stat
            icon={HardDrive}
            label="Disk free"
            value={freeDisk ? `${bytes(freeDisk.free)} of ${bytes(freeDisk.total)}` : dash}
            hint="Free space on the container engine's disk, where its data is."
          />
        </div>
      )}
      {warnings.map((w) => (
        <p key={w} className="flex items-center gap-2 text-sm text-warn" role="status">
          <TriangleAlert className="size-4 shrink-0" aria-hidden="true" /> {w}
        </p>
      ))}
    </Section>
  );
}

const ICONS: Record<string, typeof Power> = {
  power: Power,
  crash: TriangleAlert,
  backup: Archive,
  alert: TriangleAlert,
};

/** What happened to the host lately, and a backup under way. */
export function HostActivity({ host: h }: { host: DbHost }) {
  const { q } = useMachine();
  const activity = useQuery(q.dbActivity(h.id));
  const jobs = useQuery(q.dbJobs(h.id));
  const backing = jobs.data?.find((j) => j.state === "running");
  return (
    <Section title="Activity" description="Starts, stops, backups and alerts, newest first.">
      {backing && (
        <p className="flex items-center gap-2 text-sm" role="status">
          <Archive className="size-4 animate-pulse text-muted-foreground" aria-hidden="true" />
          {backing.step}
        </p>
      )}
      {activity.isPending ? (
        <Loading />
      ) : activity.isError ? (
        <Failed error={activity.error} retry={() => void activity.refetch()} />
      ) : activity.data.length === 0 ? (
        <p className="text-sm text-muted-foreground">Nothing yet.</p>
      ) : (
        <ul className="divide-y rounded-lg border bg-card" aria-label={`${h.name}'s activity`}>
          {activity.data.slice(0, 12).map((e) => {
            const Icon = ICONS[e.kind] ?? Clock;
            const bad =
              e.kind === "crash" ||
              (e.kind === "alert" && e.event === "alert") ||
              e.event === "backup_failed";
            return (
              <li key={`${e.time}-${e.text}`} className="flex items-start gap-3 px-3 py-2.5">
                <Icon
                  className={cn(
                    "mt-0.5 size-4 shrink-0",
                    bad ? "text-danger" : "text-muted-foreground",
                  )}
                  aria-hidden="true"
                />
                <span
                  className={cn("min-w-0 flex-1 text-sm selectable", bad && "text-danger-text")}
                >
                  {e.text}
                </span>
                <span className="shrink-0 text-xs text-muted-foreground" title={dateTime(e.time)}>
                  {ago(e.time)}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </Section>
  );
}
