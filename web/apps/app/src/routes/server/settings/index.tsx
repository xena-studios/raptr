// A server's settings, as one page with a list of its parts down the side: the server
// (name, group, folder), its game settings (memory with advice, ports checked as you
// type), what it does by itself, Java and the server-list message, its version,
// storage, and the dangerous things.
import { useQuery } from "@tanstack/react-query";
import {
  AlertTriangle,
  Boxes,
  Cog,
  Gauge,
  HardDrive,
  Layers,
  type LucideIcon,
  MessageSquareText,
  Server,
  ShieldCheck,
  Tag,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Failed } from "@/components/empty";
import { NativeNotice } from "@/components/native-notice";
import { TabSkeleton } from "@/components/skeleton";
import { useMayGuarded, useNativeLocked, usePerm } from "@/lib/caller";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { Automation } from "./automation";
import { BlueprintPart } from "./blueprint";
import { Danger, Storage } from "./danger";
import { GameSettings } from "./game";
import { Identity } from "./identity";
import { Protection } from "./protection";
import { JavaAndList, VersionPart } from "./version";

export type Part = { id: string; label: string; icon: LucideIcon };

export default function SettingsTab({ server }: { server: ServerDetails }) {
  const { q } = useMachine();
  const settings = useQuery(q.serverSettings(server.id));
  // Protecting a server is an owner's or admin's call.
  const admin = usePerm()("admin");
  const mayGuarded = useMayGuarded()(server);
  // On a server on the computer itself, what changes what runs is for admins.
  const locked = useNativeLocked()(server.id);
  if (settings.isPending) return <TabSkeleton tab="settings" />;
  if (settings.isError)
    return (
      <div className="p-6">
        <Failed error={settings.error} retry={() => void settings.refetch()} />
      </div>
    );
  const s = settings.data;
  const stopped =
    server.state === "stopped" || server.state === "crashed" || server.state === "install_failed";

  const parts: Part[] = [
    { id: "server", label: "Server", icon: Server },
    ...(s.values.length && !locked ? [{ id: "game", label: "Game settings", icon: Cog }] : []),
    { id: "automation", label: "Automation", icon: Gauge },
    { id: "blueprint", label: "Blueprint", icon: Layers },
    ...((s.java_choices?.length && !locked) || s.motd != null
      ? [
          {
            id: "java",
            label:
              s.motd != null
                ? s.java_choices?.length && !locked
                  ? "Java & server list"
                  : "Server list"
                : "Java",
            icon: s.motd != null ? MessageSquareText : Boxes,
          },
        ]
      : []),
    ...(s.has_versions && s.runtime === "native" && mayGuarded && !locked
      ? [{ id: "version", label: "Version", icon: Tag }]
      : []),
    ...(admin ? [{ id: "protection", label: "Protection", icon: ShieldCheck }] : []),
    { id: "storage", label: "Storage", icon: HardDrive },
    { id: "danger", label: "Danger zone", icon: AlertTriangle },
  ];

  return (
    <div className="mx-auto flex max-w-5xl gap-10 p-6">
      <Nav parts={parts} />
      <div className="flex min-w-0 flex-1 flex-col gap-10">
        <Identity server={server} s={s} />
        {locked && <NativeNotice />}
        {s.values.length > 0 && !locked && <GameSettings server={server} s={s} stopped={stopped} />}
        <Automation server={server} s={s} />
        <BlueprintPart server={server} />
        {((s.java_choices?.length && !locked) || s.motd != null) && (
          <JavaAndList server={server} s={s} java={!locked} />
        )}
        {s.has_versions && s.runtime === "native" && mayGuarded && !locked && (
          <VersionPart server={server} s={s} stopped={stopped} />
        )}
        {admin && <Protection server={server} s={s} />}
        <Storage server={server} />
        <Danger server={server} stopped={stopped} />
      </div>
    </div>
  );
}

/** The parts down the side; the one in view is marked, and a click goes to it. */
function Nav({ parts }: { parts: Part[] }) {
  const [current, setCurrent] = useState(parts[0]?.id);
  // After a click, the clicked part stays marked while the page scrolls to it (the last
  // parts may never reach the top).
  const held = useRef(0);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the parts are known by their ids
  useEffect(() => {
    const seen = new Map<string, boolean>();
    const observer = new IntersectionObserver(
      (entries) => {
        for (const e of entries) seen.set(e.target.id, e.isIntersecting);
        const first = parts.find((p) => seen.get(p.id));
        if (first && Date.now() > held.current) setCurrent(first.id);
      },
      { rootMargin: "-10% 0px -60% 0px" },
    );
    for (const p of parts) {
      const el = document.getElementById(p.id);
      if (el) observer.observe(el);
    }
    return () => observer.disconnect();
  }, [parts.map((p) => p.id).join()]);

  return (
    <nav aria-label="Settings" className="sticky top-6 hidden h-fit w-44 shrink-0 md:block">
      <ul className="flex flex-col gap-0.5">
        {parts.map((p) => (
          <li key={p.id}>
            <button
              type="button"
              aria-current={current === p.id ? "location" : undefined}
              onClick={() => {
                document
                  .getElementById(p.id)
                  ?.scrollIntoView({ behavior: "smooth", block: "start" });
                setCurrent(p.id);
              }}
              className={cn(
                "flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-sm transition-colors",
                current === p.id
                  ? "bg-muted font-medium text-foreground"
                  : "text-muted-foreground hover:text-foreground",
                p.id === "danger" && current !== p.id && "text-danger-text/80",
              )}
            >
              <p.icon className="size-4" />
              {p.label}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}
