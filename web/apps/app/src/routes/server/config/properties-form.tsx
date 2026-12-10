// server.properties as a form: each setting with its words and the right control, the
// changes kept as a draft until Save. The Config tab shows every setting, grouped and
// searchable; Players and Worlds show the few that belong to them.
import { Link } from "@tanstack/react-router";
import { ArrowUpRight, Eye, EyeOff, TriangleAlert } from "lucide-react";
import { type ReactNode, useState } from "react";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/cn";
import { useUncoverFocus } from "@/lib/hooks";
import type { ServerDetails } from "@/lib/types";
import { describeValue, type Setting } from "./catalog";

export type Draft = Record<string, string>;

/** A draft of server.properties changes and what it takes to save or drop them. */
export function useDraft(values: Map<string, string> | null) {
  const [draft, setDraft] = useState<Draft>({});
  // Only what's really different from the file.
  const changes = Object.fromEntries(
    Object.entries(draft).filter(([k, v]) => (values?.get(k) ?? "") !== v),
  );
  return {
    value: (key: string) => draft[key] ?? values?.get(key) ?? "",
    set: (key: string, v: string) => setDraft((d) => ({ ...d, [key]: v })),
    changed: (key: string) => key in changes,
    changes,
    count: Object.keys(changes).length,
    reset: () => setDraft({}),
  };
}

export type DraftApi = ReturnType<typeof useDraft>;

/** One setting: its words on the left, its control on the right (or under, for long text). */
export function PropertyRow({
  server,
  setting,
  draft,
  showKey = false,
}: {
  server: ServerDetails;
  setting: Setting;
  draft: DraftApi;
  /** Show the setting's name in server.properties under it (the Config tab does). */
  showKey?: boolean;
}) {
  const id = `prop-${setting.key}`;
  const value = draft.value(setting.key);
  const wide =
    setting.kind.type === "text" &&
    !setting.kind.secret &&
    (setting.key === "motd" ||
      value.length > 28 ||
      setting.key.includes("resource-pack") ||
      setting.key === "generator-settings");
  const changed = draft.changed(setting.key);
  const label = (
    <span className="min-w-0">
      <label htmlFor={id} className="flex items-center gap-1.5 text-sm font-medium">
        {changed && (
          <span
            className="size-1.5 shrink-0 rounded-full bg-brand"
            title="Changed, not saved yet"
          />
        )}
        {setting.label}
      </label>
      {setting.help && (
        <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
          {setting.help}
        </span>
      )}
      {setting.caution && (setting.kind.type !== "bool" || value === "false") && (
        <span className="mt-1 flex items-start gap-1 text-xs text-pretty text-warn-text">
          <TriangleAlert className="mt-px size-3 shrink-0" /> {setting.caution}
        </span>
      )}
      {showKey && (
        <span className="mt-0.5 block font-mono text-[0.65rem] text-muted-foreground selectable">
          {setting.key}
        </span>
      )}
    </span>
  );

  if (setting.managed)
    return (
      <div className="flex items-start justify-between gap-6 py-3">
        {label}
        <span className="flex shrink-0 flex-col items-end gap-1">
          <span className="text-sm">{describeValue(setting, value)}</span>
          <Link
            to="/servers/$id/$tab"
            params={{ id: server.id, tab: setting.managed.tab }}
            className="inline-flex items-center gap-0.5 text-xs text-muted-foreground hover:text-foreground"
          >
            {setting.managed.label} <ArrowUpRight className="size-3" />
          </Link>
        </span>
      </div>
    );

  return (
    <div
      className={cn("flex gap-x-6 gap-y-2 py-3", wide ? "flex-col" : "items-start justify-between")}
    >
      {label}
      <div
        className={cn(
          "shrink-0",
          wide ? "w-full" : "w-48 max-w-[45%]",
          setting.kind.type === "bool" && "w-auto",
        )}
      >
        <Control
          id={id}
          setting={setting}
          value={value}
          onChange={(v) => draft.set(setting.key, v)}
        />
      </div>
    </div>
  );
}

function Control({
  id,
  setting,
  value,
  onChange,
}: {
  id: string;
  setting: Setting;
  value: string;
  onChange: (v: string) => void;
}) {
  const [show, setShow] = useState(false);
  const k = setting.kind;
  if (k.type === "bool")
    return (
      <Switch
        id={id}
        checked={value === "true"}
        onCheckedChange={(on) => onChange(on ? "true" : "false")}
        className="mt-0.5"
      />
    );
  if (k.type === "choice") {
    const known = k.options.some(([v]) => v === value);
    return (
      <Select id={id} value={value} onChange={(e) => onChange(e.target.value)}>
        {!known && <option value={value}>{value || "—"}</option>}
        {k.options.map(([v, label]) => (
          <option key={v} value={v}>
            {label}
          </option>
        ))}
      </Select>
    );
  }
  if (k.type === "number")
    return (
      <div className="relative">
        <Input
          id={id}
          type="number"
          inputMode="numeric"
          min={k.min}
          max={k.max}
          value={value}
          onChange={(e) => onChange(e.target.value)}
          className={cn("tabular-nums", k.unit && "pr-16")}
        />
        {k.unit && (
          <span className="pointer-events-none absolute inset-y-0 right-2.5 flex items-center text-xs text-muted-foreground">
            {k.unit}
          </span>
        )}
      </div>
    );
  return (
    <div className="relative">
      <Input
        id={id}
        type={k.secret && !show ? "password" : "text"}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        className={cn(setting.key !== "motd" && "font-mono text-xs", k.secret && "pr-8")}
        spellCheck={setting.key === "motd"}
        autoComplete="off"
      />
      {k.secret && (
        <button
          type="button"
          className="absolute inset-y-0 right-2 text-muted-foreground hover:text-foreground"
          onClick={() => setShow(!show)}
          aria-label={show ? "Hide it" : "Show it"}
        >
          {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
        </button>
      )}
    </div>
  );
}

/** The bar with the unsaved changes: how many, Undo and Save. */
export function SaveBar({
  draft,
  saving,
  onSave,
  sticky,
  note,
}: {
  draft: DraftApi;
  saving: boolean;
  onSave: () => void;
  sticky?: boolean;
  note?: ReactNode;
}) {
  useUncoverFocus(draft.count > 0);
  if (!draft.count) return null;
  return (
    <div
      className={cn(
        "flex items-center gap-3 rounded-lg border border-brand/40 bg-raised px-4 py-2.5 shadow-lg",
        sticky && "sticky bottom-4 z-10",
      )}
      role="status"
    >
      <span className="size-1.5 rounded-full bg-brand" />
      <span className="flex-1 text-sm">
        {draft.count === 1 ? "1 change" : `${draft.count} changes`} not saved
        {note && <span className="ml-2 text-xs text-muted-foreground">{note}</span>}
      </span>
      <Button variant="ghost" size="sm" onClick={draft.reset} disabled={saving}>
        Undo
      </Button>
      <Button size="sm" onClick={onSave} disabled={saving}>
        {saving ? "Saving…" : "Save"}
      </Button>
    </div>
  );
}
