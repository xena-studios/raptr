// How the server looks in Minecraft's multiplayer list: icon, name, description in its
// colours, players and signal. Live while it runs; from server.properties when it's stopped.
import { useQuery } from "@tanstack/react-query";
import { ArrowUpRight } from "lucide-react";
import { Section } from "@/components/page";
import { cn } from "@/lib/cn";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { parseMotd } from "@/lib/motd";
import type { ServerDetails } from "@/lib/types";

function Bars({ ms }: { ms: number | null }) {
  const level = ms == null ? 0 : ms < 150 ? 5 : ms < 300 ? 4 : ms < 600 ? 3 : ms < 1000 ? 2 : 1;
  return (
    <span className="flex h-3.5 items-end gap-px" title={ms == null ? "Offline" : `${ms} ms`}>
      {[1, 2, 3, 4, 5].map((i) => (
        <span
          key={i}
          className={cn(
            "w-[3px]",
            ms == null ? "bg-[#555]" : i <= level ? "bg-[#55FF55]" : "bg-[#2a2a2a]",
          )}
          style={{ height: `${i * 20}%` }}
        />
      ))}
    </span>
  );
}

export function ListPreview({ server, motd }: { server: ServerDetails; motd: string | null }) {
  const { q } = useMachine();
  const running = server.state === "running";
  const ping = useQuery(q.listPing(server.id, running));
  const live = running ? ping.data : undefined;
  const text = live?.motd ?? motd ?? "A Minecraft Server";
  const lines = parseMotd(text).slice(0, 2);
  return (
    <Section
      title="In the server list"
      description="What people see in Multiplayer before they join."
      actions={
        <Link
          to="/servers/$id/$tab"
          params={{ id: server.id, tab: "settings" }}
          className="inline-flex items-center gap-0.5 text-xs text-muted-foreground hover:text-foreground"
        >
          Change the description <ArrowUpRight className="size-3" />
        </Link>
      }
    >
      <div className="rounded-lg border bg-[#1e1e1e] p-3 [font-family:ui-monospace,Menlo,monospace]">
        <div className="flex gap-3 rounded-sm p-1 outline outline-[#ffffff20]">
          {live?.favicon ? (
            <img
              src={live.favicon}
              alt=""
              width={64}
              height={64}
              className="size-16 shrink-0 [image-rendering:pixelated]"
            />
          ) : (
            <span
              className="grid size-16 shrink-0 place-items-center bg-[linear-gradient(#5d9b3a_0_30%,#8b6a46_30%)] text-[0.55rem] text-white/60"
              title="No server-icon.png: the game shows its default"
            />
          )}
          <div className="min-w-0 flex-1 text-[13px] leading-[18px]">
            <div className="flex items-start gap-2">
              <span className="flex-1 truncate text-white">{server.name}</span>
              <span className="shrink-0 text-[#AAAAAA]">
                {live ? (
                  <>
                    {live.online}
                    <span className="text-[#555]">/</span>
                    {live.max}
                  </>
                ) : running ? (
                  "…"
                ) : (
                  <span className="text-[#555]">offline</span>
                )}
              </span>
              <Bars ms={live ? live.latency_ms : null} />
            </div>
            {lines.map((runs, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: lines have no identity besides order
              <div key={i} className="truncate whitespace-pre text-[#AAAAAA]">
                {runs.length === 0 ? " " : null}
                {runs.map((r, j) => (
                  <span
                    // biome-ignore lint/suspicious/noArrayIndexKey: runs have no identity besides order
                    key={j}
                    style={{ color: r.color ?? undefined }}
                    className={cn(
                      r.bold && "font-bold",
                      r.italic && "italic",
                      r.underline && "underline",
                      r.strike && "line-through",
                      r.obfuscated && "blur-[2px]",
                    )}
                  >
                    {r.text}
                  </span>
                ))}
              </div>
            ))}
          </div>
        </div>
      </div>
      <p className="text-xs text-muted-foreground">
        {running
          ? live
            ? `${live.version} · ${live.latency_ms} ms from this computer.`
            : "Asking the server…"
          : "Stopped: this is from its settings. Start it to see it live."}{" "}
        For an icon, put a 64×64 <span className="font-mono">server-icon.png</span> in the server
        folder.
      </p>
    </Section>
  );
}
