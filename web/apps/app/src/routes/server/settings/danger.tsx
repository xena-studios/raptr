// How much room the server takes on its disk and taking it elsewhere (Export server),
// and the things that can't be undone easily: reinstalling and deleting.
import { useQuery } from "@tanstack/react-query";
import { FileArchive, Trash2, Wrench } from "lucide-react";
import { useConfirm } from "@/components/confirm";
import { openExport } from "@/components/export-server";
import { Button } from "@/components/ui/button";
import { useMayGuarded, useNativeLocked, usePerm } from "@/lib/caller";
import { bytes } from "@/lib/format";
import { useNavigate } from "@/lib/link";
import { useCan, useMachine } from "@/lib/machine";
import type { ServerDetails } from "@/lib/types";
import { useAction } from "@/lib/use-action";
import { Part, Row } from "./shared";

export function Storage({ server }: { server: ServerDetails }) {
  const machine = useMachine();
  const { q } = machine;
  const mayExport = useCan()("server_export", server.id);
  const disk = useQuery(q.diskUsage(server.id)).data;
  const total = disk ? disk.used + disk.free : 0;
  const share = disk && total ? disk.used / total : 0;
  return (
    <Part id="storage" title="Storage">
      <div className="flex flex-col gap-2.5 rounded-lg border bg-card p-4">
        {disk ? (
          <>
            <div className="flex items-baseline justify-between gap-4 text-sm">
              <span>
                <span className="font-semibold">{bytes(disk.used)}</span>{" "}
                <span className="text-muted-foreground">used by this server</span>
              </span>
              <span className="text-muted-foreground">{bytes(disk.free)} free on the disk</span>
            </div>
            <div aria-hidden="true" className="h-2 overflow-hidden rounded-full bg-sunken">
              <div
                className="h-full rounded-full bg-brand"
                style={{ width: `${Math.max(share * 100, 1)}%` }}
              />
            </div>
            {disk.free < 5 * 1024 ** 3 && (
              <p className="text-xs text-warn-text">
                The disk is nearly full. Backups and updates need room; delete old backups or move
                things off it.
              </p>
            )}
          </>
        ) : (
          <p className="text-sm text-muted-foreground">Measuring…</p>
        )}
      </div>
      {mayExport && (
        <div className="rounded-lg border bg-card">
          <Row
            label="Export server"
            help="One .zip with its folder and settings, to import on another computer."
          >
            <Button variant="outline" onClick={() => openExport(machine, server)}>
              <FileArchive data-icon="inline-start" /> Export…
            </Button>
          </Row>
        </div>
      )}
    </Part>
  );
}

export function Danger({ server, stopped }: { server: ServerDetails; stopped: boolean }) {
  const { raptr } = useMachine();
  const id = server.id;
  const navigate = useNavigate();
  const { confirm } = useConfirm();
  const reinstall = useAction({
    run: () => raptr.call("reinstall", { id }),
    done: (r) => r.message,
    failed: "Couldn't reinstall it",
  });
  const remove = useAction({
    run: () => raptr.call("delete_server", { id, confirm: true }),
    done: `Deleted ${server.name}`,
    failed: "Couldn't delete it",
    refresh: [["servers"]],
    onDone: () => void navigate({ to: "/" }),
  });
  const stopFirst = stopped ? undefined : "Stop the server first.";
  const may = usePerm();
  const guarded = useMayGuarded()(server);
  // Reinstalling changes what runs: not for non-admins through Cloud on a native server.
  const locked = useNativeLocked()(id);
  const mayReinstall = guarded && !locked;
  const mayDelete = may("delete", id) && guarded;
  if (!mayReinstall && !mayDelete) return null;

  return (
    <Part id="danger" title="Danger zone">
      <div className="divide-y rounded-lg border border-danger/30 bg-card">
        {mayReinstall && (
          <Row
            label="Reinstall"
            help={
              stopFirst ??
              "Downloads its files again, for when something's broken (a Steam game has Steam check every file). Worlds and settings stay."
            }
          >
            <Button
              variant="outline"
              disabled={!stopped || reinstall.isPending}
              onClick={async () => {
                const ok = await confirm({
                  title: `Reinstall ${server.name}?`,
                  confirm: "Reinstall",
                });
                if (ok) reinstall.mutate();
              }}
            >
              <Wrench data-icon="inline-start" /> Reinstall
            </Button>
          </Row>
        )}
        {mayDelete && (
          <Row
            label="Delete this server"
            help={stopFirst ?? "Its folder and worlds are deleted. Backups are kept."}
          >
            <Button
              variant="destructive"
              disabled={!stopped || remove.isPending}
              onClick={async () => {
                const ok = await confirm({
                  title: `Delete ${server.name}?`,
                  description:
                    "The server's folder, worlds included, is deleted. Its backups stay in Raptr's backups folder.",
                  confirm: "Delete it",
                  destructive: true,
                  typeToConfirm: server.name,
                });
                if (ok) remove.mutate();
              }}
            >
              <Trash2 data-icon="inline-start" /> Delete
            </Button>
          </Row>
        )}
      </div>
    </Part>
  );
}
