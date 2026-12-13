// The server itself: its name, the sidebar group it's filed under, and its folder.
import { useQuery } from "@tanstack/react-query";
import { Copy, Folder, FolderTree, Pencil } from "lucide-react";
import { type FormEvent, type ReactNode, useState } from "react";
import { Select } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { copyText } from "@/lib/hooks";
import { useMachine } from "@/lib/machine";
import { openWith } from "@/lib/open";
import type { ServerDetails } from "@/lib/types";
import { OpenMenu } from "../open-menu";
import { Part, Row, type Settings, useChange } from "./shared";

export function Identity({ server, s }: { server: ServerDetails; s: Settings }) {
  const machine = useMachine();
  const { q } = machine;
  const change = useChange(server.id);
  const tools = useQuery({ ...q.tools(), enabled: !machine.remote }).data;
  return (
    <Part id="server" title="Server">
      <div className="divide-y rounded-lg border bg-card">
        <NameRow
          name={s.name}
          onSave={(name) => change.mutate({ name })}
          saving={change.isPending}
        />
        <GroupRow group={s.group ?? null} onSave={(group) => change.mutate({ group })} />
        <Row
          icon={<Folder className="size-4" />}
          label="Folder"
          help={<span className="font-mono break-all selectable">{server.folder}</span>}
        >
          {!machine.remote && (
            <Button
              variant="outline"
              size="sm"
              onClick={() => void openWith(machine, server.id, "", "reveal")}
            >
              Show in {tools?.file_manager ?? "Finder"}
            </Button>
          )}
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Copy the folder's path"
            onClick={() => void copyText(server.folder, "Copied the path")}
          >
            <Copy />
          </Button>
          <OpenMenu id={server.id} />
        </Row>
        <dl className="grid grid-cols-2 gap-x-6 gap-y-1 px-4 py-3 text-xs sm:grid-cols-4">
          <Fact label="Game">{server.game}</Fact>
          <Fact label="Version">{s.version || "—"}</Fact>
          <Fact label="Runs">
            {s.runtime === "container" ? "In a container" : "On this computer"}
          </Fact>
          <Fact label="ID">
            <span className="font-mono selectable">{s.id}</span>
          </Fact>
        </dl>
      </div>
    </Part>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="min-w-0">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="truncate">{children}</dd>
    </div>
  );
}

function NameRow({
  name,
  onSave,
  saving,
}: {
  name: string;
  onSave: (n: string) => void;
  saving: boolean;
}) {
  const [text, setText] = useState(name);
  // Renamed elsewhere (an AI tool, the CLI) while the field is untouched: follow it.
  const [shown, setShown] = useState(name);
  if (name !== shown) {
    setShown(name);
    if (text === shown) setText(name);
  }
  const changed = text.trim() !== name && text.trim() !== "";
  function submit(e: FormEvent) {
    e.preventDefault();
    if (changed) onSave(text.trim());
  }
  return (
    <form onSubmit={submit}>
      <Row
        icon={<Pencil className="size-4" />}
        label="Name"
        help="Shown in the sidebar and the menu bar."
      >
        <Input
          aria-label="Name"
          value={text}
          onChange={(e) => setText(e.target.value)}
          maxLength={60}
          className="w-64"
        />
        {changed && (
          <>
            <Button type="button" variant="ghost" size="sm" onClick={() => setText(name)}>
              Undo
            </Button>
            <Button type="submit" size="sm" disabled={saving}>
              Save
            </Button>
          </>
        )}
      </Row>
    </form>
  );
}

const NEW = "\u0000new";

function GroupRow({ group, onSave }: { group: string | null; onSave: (g: string) => void }) {
  const { q } = useMachine();
  const servers = useQuery(q.servers()).data ?? [];
  const groups = [...new Set(servers.map((s) => s.group).filter((g): g is string => !!g))].sort();
  const [adding, setAdding] = useState(false);
  const [text, setText] = useState("");
  return (
    <Row
      icon={<FolderTree className="size-4" />}
      label="Group"
      help="Files it under a heading in the sidebar."
    >
      {adding ? (
        <form
          className="flex items-center gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (!text.trim()) return;
            onSave(text.trim());
            setAdding(false);
            setText("");
          }}
        >
          <Input
            aria-label="New group"
            placeholder="Survival"
            value={text}
            onChange={(e) => setText(e.target.value)}
            maxLength={40}
            className="w-44"
            autoFocus
          />
          <Button type="button" variant="ghost" size="sm" onClick={() => setAdding(false)}>
            Cancel
          </Button>
          <Button type="submit" size="sm" disabled={!text.trim()}>
            Add
          </Button>
        </form>
      ) : (
        <Select
          aria-label="Group"
          value={group ?? ""}
          onChange={(e) => {
            if (e.target.value === NEW) setAdding(true);
            else onSave(e.target.value);
          }}
          className="w-52"
        >
          <option value="">No group</option>
          {[...new Set([...groups, ...(group ? [group] : [])])].map((g) => (
            <option key={g} value={g}>
              {g}
            </option>
          ))}
          <option value={NEW}>New group…</option>
        </Select>
      )}
    </Row>
  );
}
