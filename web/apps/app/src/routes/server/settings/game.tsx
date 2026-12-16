// The game's own settings (from its egg): memory with advice for this computer, ports
// checked as you type, everything else in plain fields, each with its default one click
// away. Saved together; they apply at the next start, so the server must be stopped.
import { useQuery } from "@tanstack/react-query";
import {
  ArrowUpRight,
  ChevronDown,
  CircleAlert,
  CircleCheck,
  MemoryStick,
  RotateCcw,
  Square,
} from "lucide-react";
import { useState } from "react";
import { Select } from "@/components/form";
import { useAskIfPlaying } from "@/components/power";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { usePower } from "@/lib/actions";
import { cn } from "@/lib/cn";
import { useDebounced, useUncoverFocus } from "@/lib/hooks";
import { Link } from "@/lib/link";
import { useMachine } from "@/lib/machine";
import { toggleOf } from "@/lib/toggle";
import type { ServerDetails } from "@/lib/types";
import { has } from "../tabs";
import { Part, type Settings, useChange } from "./shared";

type Value = Settings["values"][number];

// Game rules a Minecraft server keeps in server.properties (shown in Config). An egg
// may repeat them as variables, which then disagree with the file; those are hidden.
const PROPERTY_KEYS =
  /^(DIFFICULTY|MAX_?PLAYERS|GAME_?MODE|LEVEL_?NAME|WORLD(_?NAME)?|MOTD|DESCRIPTION|ONLINE_?MODE|PVP|VIEW_?DISTANCE|SIMULATION_?DISTANCE|HARDCORE|WHITE_?LIST|SPAWN_?PROTECTION|LEVEL_?(SEED|TYPE)|SEED)$/i;

export function GameSettings({
  server,
  s,
  stopped,
}: {
  server: ServerDetails;
  s: Settings;
  stopped: boolean;
}) {
  const change = useChange(server.id, "Saved. It applies at the next start.");
  const power = usePower(server.id);
  const ask = useAskIfPlaying(server.players?.online);
  const [draft, setDraft] = useState<Record<string, string>>({});
  const [advanced, setAdvanced] = useState(false);
  const current = (v: Value) => draft[v.key] ?? v.value;
  const set = (v: Value, value: string) => {
    const next = { ...draft };
    if (value === v.value) delete next[v.key];
    else next[v.key] = value;
    setDraft(next);
  };
  const count = Object.keys(draft).length;
  useUncoverFocus(count > 0);
  const memory = s.values.find((v) => v.key === "MEMORY");
  // server.properties has its own tab (Config), so its keys aren't shown twice.
  const minecraft = has(server, "properties");
  const rest = s.values.filter((v) => v !== memory && !(minecraft && PROPERTY_KEYS.test(v.key)));
  const basic = rest.filter((v) => !v.advanced);
  const extra = rest.filter((v) => v.advanced);
  const changedExtra = extra.filter((v) => draft[v.key] !== undefined).length;

  const field = (v: Value) => (
    <SettingField
      key={v.key}
      server={server.id}
      v={v}
      value={current(v)}
      onChange={(x) => set(v, x)}
      disabled={!stopped}
    />
  );

  return (
    <Part
      id="game"
      title="Game settings"
      description="The game's own settings. They apply the next time it starts."
    >
      {!stopped && (
        <div className="flex flex-wrap items-center gap-3 rounded-lg border border-warn/40 bg-warn-wash px-4 py-2.5 text-sm">
          <CircleAlert className="size-4 text-warn-text" />
          <span className="flex-1">Stop the server to change these.</span>
          <Button
            size="sm"
            variant="outline"
            onClick={() => void ask("stop").then((ok) => ok && power.mutate("stop"))}
            disabled={power.isPending}
          >
            <Square data-icon="inline-start" /> Stop it
          </Button>
        </div>
      )}
      <div className="flex flex-col gap-5 rounded-lg border bg-card p-4">
        {memory && (
          <MemoryField
            v={memory}
            value={current(memory)}
            onChange={(x) => set(memory, x)}
            disabled={!stopped}
            advice={s.memory ?? null}
          />
        )}
        {basic.length > 0 && (
          <div className="grid gap-x-6 gap-y-4 sm:grid-cols-2">{basic.map(field)}</div>
        )}
        {extra.length > 0 && (
          <div className="border-t pt-3">
            <button
              type="button"
              className="flex items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
              onClick={() => setAdvanced(!advanced)}
              aria-expanded={advanced}
            >
              <ChevronDown
                className={cn("size-4 transition-transform", !advanced && "-rotate-90")}
              />
              Advanced · {extra.length}
              {changedExtra > 0 && !advanced && (
                <span className="text-xs text-brand">({changedExtra} changed)</span>
              )}
            </button>
            {advanced && (
              <div className="mt-4 grid gap-x-6 gap-y-4 sm:grid-cols-2">{extra.map(field)}</div>
            )}
          </div>
        )}
        {minecraft && (
          <p className="text-sm text-muted-foreground">
            Game rules like difficulty and max players are in{" "}
            <Link
              to="/servers/$id/$tab"
              params={{ id: server.id, tab: "config" }}
              className="inline-flex items-center gap-0.5 font-medium text-foreground underline-offset-2 hover:underline"
            >
              Config <ArrowUpRight className="size-3" />
            </Link>
            .
          </p>
        )}
      </div>
      {count > 0 && (
        <div
          role="status"
          className="sticky bottom-4 z-10 flex items-center gap-3 rounded-lg border border-brand/40 bg-raised px-4 py-2.5 shadow-lg"
        >
          <span className="size-1.5 rounded-full bg-brand" />
          <span className="flex-1 text-sm">
            {count === 1 ? "1 change" : `${count} changes`} not saved
          </span>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => setDraft({})}
            disabled={change.isPending}
          >
            Undo
          </Button>
          <Button
            size="sm"
            disabled={change.isPending || !stopped}
            onClick={() => change.mutate({ values: draft }, { onSuccess: () => setDraft({}) })}
          >
            {change.isPending ? "Saving…" : "Save"}
          </Button>
        </div>
      )}
    </Part>
  );
}

function Label({ v, changed, onReset }: { v: Value; changed: boolean; onReset?: () => void }) {
  return (
    <div className="flex items-center gap-2">
      <label htmlFor={`sv-${v.key}`} className="text-sm font-medium">
        {v.label}
      </label>
      {changed && <span className="size-1.5 rounded-full bg-brand" title="Changed" />}
      {onReset && (
        <button
          type="button"
          onClick={onReset}
          className="ml-auto inline-flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground"
          title={`Back to the default: ${v.default || "empty"}`}
        >
          <RotateCcw className="size-3" /> Default
        </button>
      )}
    </div>
  );
}

function SettingField({
  server,
  v,
  value,
  onChange,
  disabled,
}: {
  server: string;
  v: Value;
  value: string;
  onChange: (x: string) => void;
  disabled: boolean;
}) {
  const changed = value !== v.value;
  return (
    <div className="flex flex-col gap-1.5">
      <Label
        v={v}
        changed={changed}
        onReset={!disabled && value !== v.default ? () => onChange(v.default) : undefined}
      />
      {toggleOf(v.options) ? (
        <ToggleField v={v} value={value} onChange={onChange} disabled={disabled} />
      ) : v.options?.length ? (
        <Select
          id={`sv-${v.key}`}
          disabled={disabled}
          value={value}
          onChange={(e) => onChange(e.target.value)}
        >
          {[...new Set([...v.options, value])].map((o) => (
            <option key={o}>{o}</option>
          ))}
        </Select>
      ) : (
        <Input
          id={`sv-${v.key}`}
          disabled={disabled}
          type={v.kind === "text" ? "text" : "number"}
          min={v.min ?? (v.kind === "port" ? 1 : undefined)}
          max={v.max ?? (v.kind === "port" ? 65535 : undefined)}
          placeholder={v.default}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className={cn(v.kind !== "text" && "font-mono")}
        />
      )}
      {v.kind === "port" && changed ? (
        <PortCheck
          server={server}
          keyName={v.key}
          port={Number(value)}
          onUse={(p) => onChange(String(p))}
        />
      ) : (
        v.help && <p className="text-xs text-pretty text-muted-foreground">{v.help}</p>
      )}
    </div>
  );
}

/** A yes/no setting (`true`/`false`, `1`/`0`) as a switch. */
function ToggleField({
  v,
  value,
  onChange,
  disabled,
}: {
  v: Value;
  value: string;
  onChange: (x: string) => void;
  disabled: boolean;
}) {
  const toggle = toggleOf(v.options);
  if (!toggle) return null;
  return (
    <Switch
      id={`sv-${v.key}`}
      aria-label={v.label}
      disabled={disabled}
      checked={value.toLowerCase() === toggle.on}
      onCheckedChange={(on) => onChange(on ? toggle.on : toggle.off)}
    />
  );
}

/** Whether a changed port is free here, and a free one when it isn't. */
function PortCheck({
  server,
  keyName,
  port,
  onUse,
}: {
  server: string;
  keyName: string;
  port: number;
  onUse: (p: number) => void;
}) {
  const { raptr } = useMachine();
  const settled = useDebounced(port, 300);
  const valid = Number.isInteger(settled) && settled >= 1 && settled <= 65535;
  const check = useQuery({
    queryKey: ["port-check", server, keyName, settled],
    queryFn: () => raptr.call("port_check", { id: server, port: settled, key: keyName }),
    enabled: valid,
    staleTime: 10_000,
  });
  if (!valid) return <p className="text-xs text-danger-text">Pick a port from 1 to 65535.</p>;
  const c = check.data;
  if (!c) return <p className="text-xs text-muted-foreground">Checking the port…</p>;
  if (c.free)
    return (
      <p className="inline-flex items-center gap-1 text-xs text-ok-text">
        <CircleCheck className="size-3" /> Free on this computer.
      </p>
    );
  return (
    <p className="flex flex-wrap items-center gap-1 text-xs text-danger-text">
      <CircleAlert className="size-3" />
      In use{c.used_by ? ` by ${c.used_by}` : ""}.
      {c.suggestion != null && (
        <button
          type="button"
          className="font-medium text-brand underline underline-offset-2"
          onClick={() => onUse(c.suggestion as number)}
        >
          Use {c.suggestion}
        </button>
      )}
    </p>
  );
}

const gb = (mb: number) => {
  const g = mb / 1024;
  return `${Number.isInteger(g) ? g : g.toFixed(1)} GB`;
};

/** Memory as a slider in half-gigabyte steps, with what Raptr suggests and a warning
 * before the running servers would take too much of this computer. */
function MemoryField({
  v,
  value,
  onChange,
  disabled,
  advice,
}: {
  v: Value;
  value: string;
  onChange: (x: string) => void;
  disabled: boolean;
  advice: Settings["memory"] | null;
}) {
  const mb = Number(value) || Number(v.default) || 1024;
  const min = Math.max(512, v.min ?? 512);
  const ceiling = advice ? Math.max(advice.total_mb - 1024, min) : 32768;
  const max = Math.max(Math.min(v.max ?? 65536, ceiling), mb);
  const step = 512;
  const share = advice ? (mb + advice.others_mb) / advice.total_mb : 0;
  const tooMuch = advice != null && share > 0.75;
  const low = advice != null && mb < advice.recommended_mb / 2;
  const pct = (x: number) => `${((x - min) / (max - min)) * 100}%`;
  return (
    <div className="flex flex-col gap-2">
      <Label
        v={{ ...v, label: "Memory" }}
        changed={value !== v.value}
        onReset={
          !disabled && advice && mb !== advice.recommended_mb
            ? () => onChange(String(advice.recommended_mb))
            : undefined
        }
      />
      <div className="flex items-center gap-4">
        <MemoryStick className="size-5 shrink-0 text-muted-foreground" />
        <div className="relative flex-1 pt-1">
          <input
            id={`sv-${v.key}`}
            type="range"
            min={min}
            max={max}
            step={step}
            value={mb}
            disabled={disabled}
            onChange={(e) => onChange(e.target.value)}
            aria-valuetext={gb(mb)}
            className="w-full accent-brand disabled:opacity-50"
          />
          {advice && advice.recommended_mb >= min && advice.recommended_mb <= max && (
            <span
              className="pointer-events-none absolute top-6 -translate-x-1/2 text-[0.6875rem] whitespace-nowrap text-muted-foreground"
              style={{ left: pct(advice.recommended_mb) }}
            >
              ▲ suggested
            </span>
          )}
        </div>
        <span className="w-20 shrink-0 text-right font-mono text-lg font-semibold tabular-nums">
          {gb(mb)}
        </span>
      </div>
      <p
        className={cn(
          "mt-3 text-xs text-pretty",
          tooMuch ? "text-danger-text" : low ? "text-warn-text" : "text-muted-foreground",
        )}
      >
        {advice ? (
          <>
            {tooMuch
              ? `With the other running servers that's ${gb(mb + advice.others_mb)} of this computer's ${gb(advice.total_mb)}: it may slow down or crash. `
              : low
                ? "That's little for this game: it may lag or run out of memory. "
                : ""}
            Raptr suggests {gb(advice.recommended_mb)}. This computer has {gb(advice.total_mb)}
            {advice.others_mb > 0 ? `; other running servers use ${gb(advice.others_mb)}` : ""}.
          </>
        ) : (
          v.help
        )}
      </p>
    </div>
  );
}
