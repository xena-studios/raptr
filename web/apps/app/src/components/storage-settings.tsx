// Settings → Storage: where servers, their backups and the trash are kept, and moving
// them to another folder (an external drive) or back into the data folder. The engine
// stops running servers, copies and checks everything, switches, removes the old copy
// and starts them again; this page shows how far it is.
import type { StorageGetResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { FolderOpen, HardDrive } from "lucide-react";
import { useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Field } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { bytes } from "@/lib/format";
import { canPick, pickPath } from "@/lib/pick";
import { queryClient } from "@/lib/queries";
import { raptr } from "@/lib/raptr";
import { useAction } from "@/lib/use-action";

const KEY = ["storage"];

type Move = NonNullable<StorageGetResult["moving"]>;

function running(m: Move | null | undefined): m is Move {
  return Boolean(m && m.phase !== "done" && m.phase !== "failed");
}

export function StorageSettings() {
  const storage = useQuery({
    queryKey: KEY,
    queryFn: () => raptr.call("storage_get"),
    // While a move runs, its progress.
    refetchInterval: (q) => (running(q.state.data?.moving) ? 500 : false),
  });
  const s = storage.data;
  const open = useAction({
    run: (folder: "data" | "servers") => raptr.call("storage_open", { folder }),
    failed: "Couldn't open the folder",
  });
  if (!s) return null;
  const busy = running(s.moving);
  return (
    <>
      <Section
        title="Where servers are kept"
        description="Servers, their backups and the trash. Settings, keys and logs stay in the data folder."
      >
        <Field label="Servers folder" help={size(s)}>
          <p className="rounded-md border bg-sunken px-3 py-2 font-mono text-xs break-all selectable">
            {s.servers_dir}
          </p>
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => open.mutate("servers")}>
            <FolderOpen data-icon="inline-start" /> Open folder
          </Button>
          <Change current={s} disabled={busy} />
        </div>
        {s.moving && <MoveProgress move={s.moving} />}
      </Section>
      <Section title="Data folder" description="Settings, keys, secrets and logs.">
        <p className="rounded-md border bg-sunken px-3 py-2 font-mono text-xs break-all selectable">
          {s.data_dir}
        </p>
        <div>
          <Button variant="outline" size="sm" onClick={() => open.mutate("data")}>
            <FolderOpen data-icon="inline-start" /> Open folder
          </Button>
        </div>
      </Section>
    </>
  );
}

function size(s: StorageGetResult): string | undefined {
  const parts = [];
  if (s.size_bytes != null) parts.push(`${bytes(s.size_bytes)} used`);
  if (s.free_bytes != null) parts.push(`${bytes(s.free_bytes)} free on this disk`);
  return parts.length ? parts.join(", ") : undefined;
}

/** "Change…": the system's folder picker (or a typed path in a browser), then the move. */
function Change({ current, disabled }: { current: StorageGetResult; disabled: boolean }) {
  const { confirm } = useConfirm();
  const [typed, setTyped] = useState("");
  const move = useAction({
    run: (to: string) => raptr.call("storage_move", { to }),
    failed: "Couldn't move your servers",
    onDone: (r) => queryClient.setQueryData(KEY, r),
  });
  const start = async (to: string) => {
    const back = to === "";
    const ok = await confirm({
      title: back ? "Move servers back into the data folder?" : "Move servers here?",
      description: (
        <>
          {!back && <span className="block font-mono text-xs break-all">{to}</span>}
          <span className="mt-2 block">
            Running servers stop while everything is copied and checked, then start again. The old
            copy is removed once the new one is in place. Keep the drive connected while Raptr runs.
          </span>
        </>
      ),
      confirm: "Move",
    });
    if (ok) move.mutate(to);
  };
  const pick = async () => {
    const [folder] = await pickPath({ folder: true, title: "Pick an empty folder for servers" });
    if (folder) await start(folder);
  };
  const off = disabled || move.isPending;
  return (
    <>
      {canPick ? (
        <Button variant="outline" size="sm" disabled={off} onClick={() => void pick()}>
          <HardDrive data-icon="inline-start" /> Change…
        </Button>
      ) : (
        <form
          className="flex min-w-0 flex-1 gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            if (typed.trim()) void start(typed.trim());
          }}
        >
          <Input
            aria-label="An empty folder for servers"
            placeholder="/Volumes/Games/Raptr"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            className="h-8 min-w-0 flex-1 font-mono text-xs"
          />
          <Button variant="outline" size="sm" type="submit" disabled={off || !typed.trim()}>
            Move
          </Button>
        </form>
      )}
      {current.custom && (
        <Button variant="ghost" size="sm" disabled={off} onClick={() => void start("")}>
          Move back to the data folder
        </Button>
      )}
    </>
  );
}

const PHASE: Record<Move["phase"], string> = {
  stopping: "Stopping servers…",
  copying: "Copying and checking…",
  switching: "Switching over…",
  cleaning: "Removing the old copy…",
  done: "Moved. Servers that were running have started again.",
  failed: "Nothing was moved.",
};

function MoveProgress({ move }: { move: Move }) {
  const pct = move.total_bytes ? Math.round((move.done_bytes / move.total_bytes) * 100) : 0;
  return (
    <div className="flex flex-col gap-2 rounded-lg border bg-card p-3 text-sm" aria-live="polite">
      <div className="flex items-baseline justify-between gap-3">
        <span className={move.phase === "failed" ? "font-medium text-danger" : "font-medium"}>
          {PHASE[move.phase]}
        </span>
        {move.phase === "copying" && (
          <span className="tabular-nums text-muted-foreground">
            {bytes(move.done_bytes)} of {bytes(move.total_bytes)}
          </span>
        )}
      </div>
      {running(move) && (
        <span
          role="progressbar"
          aria-label={`Moving servers: ${pct}%`}
          aria-valuenow={pct}
          aria-valuemin={0}
          aria-valuemax={100}
          className="h-1 overflow-hidden rounded-full bg-muted"
        >
          <span
            className="block h-full bg-brand transition-[width] duration-300 ease-out"
            style={{ width: `${pct}%` }}
          />
        </span>
      )}
      {move.error && <p className="text-muted-foreground selectable">{move.error}</p>}
      {move.phase === "done" && (
        <p className="font-mono text-xs break-all text-muted-foreground">{move.to}</p>
      )}
    </div>
  );
}
