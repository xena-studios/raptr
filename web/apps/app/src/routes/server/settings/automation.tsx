// What the server does by itself: start with Raptr, come back after a crash, stop when
// nobody's on, update overnight; and where the rest lives (schedules, backups, router).
import { useQuery } from "@tanstack/react-query";
import {
  Archive,
  ArrowRight,
  CalendarClock,
  HeartPulse,
  Moon,
  Power,
  Router,
  Zap,
} from "lucide-react";
import type { ReactNode } from "react";
import { Select } from "@/components/form";
import { Switch } from "@/components/ui/switch";
import { reachWords } from "@/lib/backups";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { Part, Row, type Settings, useChange } from "./shared";

export function Automation({ server, s }: { server: ServerDetails; s: Settings }) {
  const { q } = useMachine();
  const id = server.id;
  const change = useChange(id);
  const schedules = useQuery(q.schedules(id)).data ?? [];
  const on = schedules.filter((x) => x.enabled);
  // How often comes from its backup schedule, as on the Backups tab.
  const backups = useQuery(q.backupsOverview(id)).data;
  const every = backups?.every_hours ?? null;
  const tab = (t: string) => ({ to: "/servers/$id/$tab" as const, params: { id, tab: t } });

  return (
    <Part id="automation" title="Automation" description="What it does by itself.">
      <div className="divide-y rounded-lg border bg-card">
        <Row
          icon={<Power className="size-4" />}
          label="Start when Raptr opens"
          help="After a restart of this computer too, if Raptr opens at login."
        >
          <Switch
            checked={s.autostart}
            onCheckedChange={(v) => change.mutate({ autostart: v })}
            aria-label="Start when Raptr opens"
          />
        </Row>
        <Row
          icon={<HeartPulse className="size-4" />}
          label="Restart after a crash"
          help="Up to 3 times in 10 minutes, then it waits for you."
        >
          <Switch
            checked={s.auto_restart}
            onCheckedChange={(v) => change.mutate({ auto_restart: v })}
            aria-label="Restart after a crash"
          />
        </Row>
        <Row
          icon={<Moon className="size-4" />}
          label="Stop when nobody's playing"
          help={
            s.counts_players
              ? "Saves power and memory. Start it again from here or the menu bar."
              : "Raptr can't count this game's players."
          }
        >
          {s.stop_when_empty_minutes != null && (
            <Select
              className="w-36"
              aria-label="Minutes with nobody on"
              value={s.stop_when_empty_minutes}
              onChange={(e) => change.mutate({ stop_when_empty_minutes: Number(e.target.value) })}
            >
              {[5, 10, 15, 30, 60, 120].map((m) => (
                <option key={m} value={m}>
                  after {m < 60 ? `${m} min` : `${m / 60} hour${m === 60 ? "" : "s"}`}
                </option>
              ))}
            </Select>
          )}
          <Switch
            checked={s.stop_when_empty_minutes != null}
            disabled={!s.counts_players}
            onCheckedChange={(v) => change.mutate({ stop_when_empty_minutes: v ? 30 : 0 })}
            aria-label="Stop when nobody's playing"
          />
        </Row>
        <Row
          icon={<Zap className="size-4" />}
          label="Install updates by itself"
          help="New builds of this version, overnight: backed up first, undone if it doesn't start."
        >
          <Switch
            checked={s.auto_update}
            onCheckedChange={(v) => change.mutate({ auto_update: v })}
            aria-label="Install updates by itself"
          />
        </Row>
      </div>
      <div className="grid gap-2 sm:grid-cols-3">
        <LinkCard
          {...tab("schedules")}
          icon={<CalendarClock className="size-4" />}
          title="Schedules"
          words={
            on.length
              ? `${on.length} on: ${on
                  .slice(0, 2)
                  .map((x) => x.name)
                  .join(", ")}${on.length > 2 ? "…" : ""}`
              : "None yet"
          }
        />
        <LinkCard
          {...tab("backups")}
          icon={<Archive className="size-4" />}
          title="Backups"
          words={
            !backups
              ? "…"
              : every
                ? `Every ${every === 1 ? "hour" : every === 24 ? "day" : `${every} hours`}, ${reachWords(backups.keep, every)}`
                : "Automatic backups off"
          }
        />
        <LinkCard
          {...tab("network")}
          icon={<Router className="size-4" />}
          title="Router"
          words={s.upnp ? "Forwards its ports while it runs" : "Ports not forwarded"}
        />
      </div>
    </Part>
  );
}

function LinkCard({
  to,
  params,
  icon,
  title,
  words,
}: {
  to: "/servers/$id/$tab";
  params: { id: string; tab: string };
  icon: ReactNode;
  title: string;
  words: string;
}) {
  return (
    <Link
      to={to}
      params={params}
      className="group flex items-center gap-3 rounded-lg border bg-card px-3 py-2.5 transition-colors hover:border-brand/50"
    >
      <span className="text-muted-foreground">{icon}</span>
      <span className="min-w-0 flex-1">
        <span className="block text-sm font-medium">{title}</span>
        <span className="block truncate text-xs text-muted-foreground">{words}</span>
      </span>
      <ArrowRight className="size-3.5 text-muted-foreground transition-transform group-hover:translate-x-0.5" />
    </Link>
  );
}
