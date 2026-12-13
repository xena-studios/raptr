// Java and the message in the server list (with colour codes and a live preview), and
// the game version: what's new, and moving to another one.
import { useQuery } from "@tanstack/react-query";
import { ArrowUpCircle, Boxes, MessageSquareText, Sparkles, Tag } from "lucide-react";
import { useRef, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { cn } from "@/lib/cn";
import { useMachine } from "@/lib/machine";
import { MOTD_COLORS, parseMotd } from "@/lib/motd";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Part, Row, type Settings, useChange } from "./shared";

export function JavaAndList({
  server,
  s,
  java: mayJava = true,
}: {
  server: ServerDetails;
  s: Settings;
  /** Whether Java is theirs to change here (not on a native server through Cloud). */
  java?: boolean;
}) {
  const change = useChange(server.id);
  const java = mayJava && !!s.java_choices?.length;
  return (
    <Part
      id="java"
      title={s.motd != null ? (java ? "Java and the server list" : "Server list") : "Java"}
    >
      <div className="divide-y rounded-lg border bg-card">
        {java && (
          <Row
            icon={<Boxes className="size-4" />}
            label="Java"
            help="Raptr downloads it if it's needed. Newer game versions need newer Java."
          >
            <Select
              aria-label="Java"
              value={s.java ?? ""}
              onChange={(e) => change.mutate({ java: Number(e.target.value) })}
              className="w-36"
            >
              {s.java == null && <option value="">Automatic</option>}
              {s.java_choices?.map((j) => (
                <option key={j} value={j}>
                  Java {j}
                </option>
              ))}
            </Select>
          </Row>
        )}
        {s.motd != null && (
          <Motd
            key={s.motd}
            motd={s.motd}
            name={s.name}
            saving={change.isPending}
            onSave={(motd) => change.mutate({ motd })}
          />
        )}
      </div>
    </Part>
  );
}

const STYLES: { code: string; label: string; className: string }[] = [
  { code: "l", label: "B", className: "font-bold" },
  { code: "o", label: "I", className: "italic" },
  { code: "n", label: "U", className: "underline" },
  { code: "m", label: "S", className: "line-through" },
  { code: "r", label: "↺", className: "" },
];

function Motd({
  motd,
  name,
  saving,
  onSave,
}: {
  motd: string;
  name: string;
  saving: boolean;
  onSave: (m: string) => void;
}) {
  const [text, setText] = useState(motd.replace(/\\n/g, "\n").replace(/\\u00a7/gi, "§"));
  const input = useRef<HTMLInputElement>(null);
  const saved = motd.replace(/\\n/g, "\n").replace(/\\u00a7/gi, "§");
  const lines = text.split("\n");
  const changed = text !== saved;

  /** Puts a § code where the cursor is (or around the selection, ending with §r). */
  function insert(code: string) {
    const el = input.current;
    const line = lines[0] ?? "";
    const start = el?.selectionStart ?? line.length;
    const end = el?.selectionEnd ?? line.length;
    const next =
      start === end
        ? `${line.slice(0, start)}§${code}${line.slice(start)}`
        : `${line.slice(0, start)}§${code}${line.slice(start, end)}§r${line.slice(end)}`;
    setText([next, ...lines.slice(1)].join("\n"));
    requestAnimationFrame(() => {
      el?.focus();
      const at = start + 2 + (end - start);
      el?.setSelectionRange(at, at);
    });
  }

  return (
    <form
      className="flex flex-col gap-3 px-4 py-3.5"
      onSubmit={(e) => {
        e.preventDefault();
        onSave(text.replace(/\n/g, "\\n"));
      }}
    >
      <div className="flex items-center gap-4">
        <span className="grid size-8 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
          <MessageSquareText className="size-4" />
        </span>
        <div className="flex-1">
          <div className="text-sm font-medium">Message in the server list</div>
          <div className="text-xs text-muted-foreground">
            What people see under the name in Multiplayer. Two lines at most.
          </div>
        </div>
      </div>
      <div className="flex flex-col gap-2">
        <Input
          ref={input}
          aria-label="First line"
          value={lines[0] ?? ""}
          onChange={(e) => setText([e.target.value, ...lines.slice(1)].join("\n"))}
          maxLength={90}
          className="font-mono"
        />
        <Input
          aria-label="Second line"
          placeholder="Second line (optional)"
          value={lines[1] ?? ""}
          onChange={(e) =>
            setText(e.target.value ? `${lines[0] ?? ""}\n${e.target.value}` : (lines[0] ?? ""))
          }
          maxLength={90}
          className="font-mono"
        />
        <div className="flex flex-wrap items-center gap-1">
          {Object.entries(MOTD_COLORS).map(([code, color]) => (
            <button
              key={code}
              type="button"
              onClick={() => insert(code)}
              title={`Colour §${code}`}
              aria-label={`Colour ${code}`}
              className="size-5 rounded-sm ring-1 ring-border hover:scale-110"
              style={{ background: color }}
            />
          ))}
          <span className="mx-1 h-4 w-px bg-border" />
          {STYLES.map((st) => (
            <button
              key={st.code}
              type="button"
              onClick={() => insert(st.code)}
              title={st.code === "r" ? "Back to plain (§r)" : `§${st.code}`}
              aria-label={st.code === "r" ? "Plain" : `Style ${st.code}`}
              className={cn(
                "grid size-5 place-items-center rounded-sm text-xs ring-1 ring-border hover:bg-muted",
                st.className,
              )}
            >
              {st.label}
            </button>
          ))}
        </div>
      </div>
      <Preview name={name} text={text} />
      {changed && (
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" size="sm" onClick={() => setText(saved)}>
            Undo
          </Button>
          <Button type="submit" size="sm" disabled={saving}>
            Save
          </Button>
        </div>
      )}
    </form>
  );
}

/** The entry as Minecraft's multiplayer list draws it. */
function Preview({ name, text }: { name: string; text: string }) {
  const lines = parseMotd(text || "A Minecraft Server").slice(0, 2);
  return (
    <figure
      aria-label="Preview"
      className="m-0 rounded-md bg-[#1e1e1e] p-2.5 [font-family:ui-monospace,Menlo,monospace]"
    >
      <div className="flex gap-3">
        <span className="grid size-12 shrink-0 place-items-center rounded-sm bg-[#3a3a3a] text-[#aaaaaa]">
          ?
        </span>
        <div className="min-w-0 text-[13px] leading-5">
          <div className="text-white">{name}</div>
          {lines.map((runs, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: lines have no ids
            <div key={i} className="truncate">
              {runs.map((r, j) => (
                <span
                  // biome-ignore lint/suspicious/noArrayIndexKey: runs have no ids
                  key={j}
                  style={{ color: r.color ?? "#AAAAAA" }}
                  className={cn(
                    r.bold && "font-bold",
                    r.italic && "italic",
                    r.underline && "underline",
                    r.strike && "line-through",
                  )}
                >
                  {r.text}
                </span>
              ))}
            </div>
          ))}
        </div>
      </div>
    </figure>
  );
}

export function VersionPart({
  server,
  s,
  stopped,
}: {
  server: ServerDetails;
  s: Settings;
  stopped: boolean;
}) {
  const { raptr, q } = useMachine();
  const id = server.id;
  const { confirm } = useConfirm();
  const [unstable, setUnstable] = useState(false);
  const [version, setVersion] = useState("");
  const versions = useQuery(q.versions(server.recipe, unstable));
  const check = useQuery(q.updateCheck(id));
  const move = useAction({
    run: (v: string) => raptr.call("change_version", { id, version: v }),
    done: (r) => r.message,
    failed: "Couldn't change the version",
  });
  const update = useAction({
    run: () => raptr.call("update_server", { id }),
    done: (r) => r.message ?? "Updating",
    failed: "Couldn't update it",
  });
  const c = check.data;
  const picked = version || s.version;

  async function moveTo(v: string) {
    const ok = await confirm({
      title: `Move to ${v}?`,
      description:
        "Raptr backs the server up, then installs the new version. Going back to an older version can break worlds; the backup is there if it does.",
      confirm: "Change version",
    });
    if (ok) move.mutate(v);
  }

  return (
    <Part id="version" title="Version" description="Changing it backs the server up first.">
      <div className="divide-y rounded-lg border bg-card">
        <Row
          icon={<Tag className="size-4" />}
          label={
            <span className="flex items-center gap-2">
              {server.game} <span className="font-mono">{s.version}</span>
              {c?.build && (
                <span className="text-xs font-normal text-muted-foreground">
                  {/^\d/.test(c.build) ? `build ${c.build}` : c.build}
                </span>
              )}
            </span>
          }
          help={
            c ? (c.new_build || c.new_version ? undefined : "Up to date.") : "Checking for updates…"
          }
        />
        {c?.new_build && (
          <Row
            icon={<ArrowUpCircle className="size-4 text-brand" />}
            label={`A new build is out: ${c.new_build}`}
            help="Same version, fixes and speed-ups. Backed up first, undone if it doesn't start."
          >
            <Button size="sm" onClick={() => update.mutate()} disabled={update.isPending}>
              {update.isPending ? "Updating…" : "Update"}
            </Button>
          </Row>
        )}
        {c?.new_version && (
          <Row
            icon={<Sparkles className="size-4 text-brand" />}
            label={`${c.new_version} is out`}
            help="A new game version. Add-ons may need updates too; players need the same version."
          >
            <Button
              size="sm"
              variant="outline"
              disabled={!stopped || move.isPending}
              title={stopped ? undefined : "Stop the server first"}
              onClick={() => c.new_version && void moveTo(c.new_version)}
            >
              Move to {c.new_version}
            </Button>
          </Row>
        )}
        <div className="flex flex-wrap items-center gap-2 px-4 py-3.5">
          <span className="text-sm">Another version</span>
          <Select
            aria-label="Version"
            value={picked}
            onChange={(e) => setVersion(e.target.value)}
            disabled={!stopped}
            className="w-44"
          >
            {!versions.data?.some((v) => v.id === s.version) && (
              <option value={s.version}>{s.version}</option>
            )}
            {versions.data?.map((v) => (
              <option key={v.id} value={v.id}>
                {v.id}
              </option>
            ))}
          </Select>
          <label className="flex items-center gap-1.5 text-xs text-muted-foreground">
            <input
              type="checkbox"
              checked={unstable}
              onChange={(e) => setUnstable(e.target.checked)}
              className="accent-brand"
            />
            Snapshots and betas
          </label>
          <Button
            variant="outline"
            size="sm"
            className="ml-auto"
            disabled={!stopped || picked === s.version || move.isPending}
            onClick={() => void moveTo(picked)}
          >
            Change
          </Button>
          {!stopped && (
            <p className="basis-full text-xs text-muted-foreground">
              Stop the server to change it.
            </p>
          )}
        </div>
      </div>
    </Part>
  );
}
