// The server's ports: each one with what it's for, whether it's free, whether the router
// forwards it, and a way to change it (with a free one suggested when it's taken).
import type { NetworkInfoResult, UpnpMappingsResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Wand2 } from "lucide-react";
import { useEffect, useState } from "react";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/cn";
import { canStart } from "@/lib/format";
import { raptr } from "@/lib/raptr";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";

type Port = NetworkInfoResult["ports"][number];

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => setV(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return v;
}

export function PortsSection({
  server,
  net,
  mappings,
}: {
  server: ServerDetails;
  net: NetworkInfoResult;
  mappings: UpnpMappingsResult | undefined;
}) {
  const id = server.id;
  const [draft, setDraft] = useState<Record<string, string>>({});
  const stopped = canStart(server.state);
  const changes = Object.fromEntries(
    Object.entries(draft).filter(
      ([k, v]) => net.ports.find((p) => p.key === k)?.port !== Number(v),
    ),
  );
  const count = Object.keys(changes).length;
  const save = useAction({
    run: () => raptr.call("server_settings_set", { id, values: changes }),
    done: count === 1 ? "Port changed" : "Ports changed",
    failed: "Couldn't change the port",
    refresh: [["network", id], ["server-settings", id], ["server", id], ["servers"]],
    onDone: () => setDraft({}),
  });

  return (
    <Section
      title="Ports"
      description="The doors the server listens on. Each server on this computer needs its own."
    >
      <div id="ports" className="scroll-mt-6 overflow-hidden rounded-lg border bg-card">
        {net.ports.length === 0 && (
          <p className="px-4 py-3 text-sm text-muted-foreground">This server has no ports.</p>
        )}
        <ul className="divide-y">
          {net.ports.map((p, i) => (
            <PortRow
              key={p.key}
              server={server}
              port={p}
              main={i === 0}
              value={draft[p.key] ?? String(p.port)}
              onChange={(v) => setDraft((d) => ({ ...d, [p.key]: v }))}
              editable={stopped}
              forwarded={mappings?.some(
                (m) =>
                  m.this_computer &&
                  m.external_port === p.port &&
                  (p.protocol === "both" || m.protocol === p.protocol),
              )}
            />
          ))}
        </ul>
        {!stopped && net.ports.length > 0 && (
          <p className="border-t bg-muted/30 px-4 py-2 text-xs text-muted-foreground">
            Stop the server to change its ports.
          </p>
        )}
        {count > 0 && (
          <div className="flex items-center gap-3 border-t bg-raised px-4 py-2.5" role="status">
            <span className="size-1.5 rounded-full bg-brand" />
            <span className="flex-1 text-sm">
              {count === 1 ? "1 port" : `${count} ports`} changed, not saved. Tell people the new
              address afterwards.
            </span>
            <Button variant="ghost" size="sm" onClick={() => setDraft({})}>
              Undo
            </Button>
            <Button size="sm" onClick={() => save.mutate()} disabled={save.isPending}>
              {save.isPending ? "Saving…" : "Save"}
            </Button>
          </div>
        )}
      </div>
    </Section>
  );
}

function PortRow({
  server,
  port,
  main,
  value,
  onChange,
  editable,
  forwarded,
}: {
  server: ServerDetails;
  port: Port;
  main: boolean;
  value: string;
  onChange: (v: string) => void;
  editable: boolean;
  forwarded: boolean | undefined;
}) {
  const n = Number(value);
  const valid = Number.isInteger(n) && n >= 1 && n <= 65535;
  const asked = useDebounced(n, 300);
  const check = useQuery({
    queryKey: ["port-check", server.id, port.key, asked],
    queryFn: () => raptr.call("port_check", { id: server.id, port: asked, key: port.key }),
    enabled: valid && asked === n,
    staleTime: 10_000,
  });
  const c = check.data;
  const inputId = `port-${port.key}`;
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-4 py-3">
      <div className="min-w-0 flex-1">
        <label htmlFor={inputId} className="flex items-center gap-2 text-sm font-medium">
          {port.label}
          {main && <Badge variant="secondary">Main</Badge>}
        </label>
        <span className="mt-0.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
          <span className="font-mono uppercase">
            {port.protocol === "both" ? "TCP + UDP" : port.protocol}
          </span>
          {forwarded && <span className="text-ok-text">Forwarded on the router</span>}
          {!valid && <span className="text-danger-text">Use a number from 1 to 65535.</span>}
          {valid && c && !c.free && (
            <span className="text-danger-text">In use by {c.used_by ?? "something else"}</span>
          )}
          {valid && c?.free && Number(value) !== port.port && (
            <span className="text-ok-text">Free</span>
          )}
        </span>
      </div>
      {valid && c && !c.free && c.suggestion != null && editable && (
        <Button size="xs" variant="outline" onClick={() => onChange(String(c.suggestion))}>
          <Wand2 data-icon="inline-start" /> Use {c.suggestion}
        </Button>
      )}
      <Input
        id={inputId}
        type="number"
        inputMode="numeric"
        min={1}
        max={65535}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        disabled={!editable}
        className={cn(
          "w-28 font-mono tabular-nums",
          ((valid && c && !c.free) || !valid) && "border-danger/60",
        )}
      />
    </li>
  );
}
