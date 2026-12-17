// Another machine's screens (`/m/$machine/…`): the same server pages, inside that
// machine's client and cache, under a quiet note while it can't be reached or needs an
// update. Never an error wall: what it last showed stays, greyed, while it reconnects.
import { isCloudMachine, isUsable } from "@raptr/protocol";
import { Outlet, useParams, useRouter } from "@tanstack/react-router";
import { LogIn, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { connectionText, openMachineSetup } from "@/components/machines";
import { Button } from "@/components/ui/button";
import { toast } from "@/components/ui/toast";
import { signInAgain, useCloudMachines } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { localLive } from "@/lib/live";
import { MachineProvider, machineFor, reconnect, useConnection, useMachine } from "@/lib/machine";
import { useCompat, useMachineList, useMachineName } from "@/lib/machine-list";
import { raptr } from "@/lib/raptr";
import { NotFound } from "@/routes/not-found";

export function MachineLayout() {
  const { machine } = useParams({ strict: false }) as { machine: string };
  const list = useMachineList();
  const cloud = useCloudMachines();
  // Once the list is known, a machine not in it (removed) has no screens.
  const gone = isCloudMachine(machine)
    ? cloud.ready && !cloud.list.some((m) => m.id === machine)
    : list.length > 0 && !list.some((m) => m.id === machine && !m.local);
  if (gone) return <NotFound />;
  return (
    <MachineProvider id={machine}>
      <div className="flex h-full flex-col">
        <MachineNotes id={machine} />
        <MachineBody id={machine} />
      </div>
    </MachineProvider>
  );
}

function MachineBody({ id }: { id: string }) {
  const state = useConnection(id);
  const { live } = useMachine();
  const router = useRouter();
  // The open server was deleted there (from its CLI, say): back to the overview.
  useEffect(
    () =>
      live.onServerDeleted((server) => {
        const open = router.state.matches.some(
          (m) => (m.params as { id?: string; machine?: string }).id === server,
        );
        if (open) void router.navigate({ to: "/" });
      }),
    [live, router],
  );
  const usable = isUsable(state) || state.state === "connecting";
  return (
    <div
      className={cn("min-h-0 flex-1", !usable && "pointer-events-none opacity-60")}
      inert={!usable}
    >
      <Outlet />
    </div>
  );
}

/** The machine's connection, when it's not simply connected, and its version note. */
function MachineNotes({ id }: { id: string }) {
  const name = useMachineName(id);
  const state = useConnection(id);
  const { compat, version } = useCompat(id);
  // The Cloud session ended: signing in again is the way back, not reconnecting.
  if (state.state === "offline" && /^Sign in/.test(state.reason))
    return (
      <Note>
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span> can't be reached right now.{" "}
          <span className="text-muted-foreground">{state.reason}</span>
        </span>
        <Button size="xs" variant="outline" onClick={signInAgain}>
          <LogIn data-icon="inline-start" /> Sign in again
        </Button>
      </Note>
    );
  if (state.state === "reconnecting" || state.state === "offline")
    return (
      <Note>
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span> can't be reached right now.{" "}
          <span className="text-muted-foreground">
            {state.state === "reconnecting" ? "Reconnecting…" : (state.reason ?? "")}
          </span>
        </span>
        <Button size="xs" variant="outline" onClick={() => void reconnect(id)}>
          <RefreshCw data-icon="inline-start" /> Reconnect now
        </Button>
      </Note>
    );
  if (state.state === "not_installed" || state.state === "not_running")
    return (
      <Note>
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span>: {connectionText(state).toLowerCase()}.
        </span>
        <Button size="xs" variant="outline" onClick={() => openMachineSetup(id)}>
          {state.state === "not_installed" ? "Install Raptr there" : "Start it"}
        </Button>
      </Note>
    );
  if (compat === "update_engine" && isCloudMachine(id))
    return (
      <Note>
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span> runs Raptr {version}; update it to use
          everything (<code>raptr update</code> there, or its app's update).
        </span>
      </Note>
    );
  if (compat === "update_engine") return <UpdateEngineNote id={id} name={name} version={version} />;
  if (compat === "update_app")
    return (
      <Note>
        <span className="min-w-0 flex-1">
          <span className="font-medium">{name}</span> runs a newer Raptr ({version}). Update this
          app to use everything there.
        </span>
      </Note>
    );
  return null;
}

/** "box runs Raptr 0.1.0; update it to use everything", with the update. */
function UpdateEngineNote({
  id,
  name,
  version,
}: {
  id: string;
  name: string;
  version: string | null;
}) {
  const [busy, setBusy] = useState(false);
  const [line, setLine] = useState("");
  const update = async () => {
    setBusy(true);
    const stop = localLive.onMachineOutput((m, l) => m === id && setLine(l));
    try {
      const r = await raptr.call("machine_update", { id });
      if (!r.ok) throw new Error(r.error ?? "It didn't finish.");
      await reconnect(id);
      void machineFor(id).queryClient.invalidateQueries();
      toast.success(`Updated Raptr on ${name}`);
    } catch (e) {
      toast.error(`Couldn't update ${name}`, message(e));
    } finally {
      stop();
      setBusy(false);
      setLine("");
    }
  };
  return (
    <Note>
      <span className="min-w-0 flex-1">
        <span className="font-medium">{name}</span> runs Raptr {version}; update it to use
        everything. {busy && line && <span className="text-muted-foreground">{line}</span>}
      </span>
      <Button size="xs" onClick={() => void update()} disabled={busy}>
        {busy ? "Updating…" : "Update"}
      </Button>
    </Note>
  );
}

function Note({ children }: { children: React.ReactNode }) {
  return (
    <div
      role="status"
      className="flex shrink-0 flex-wrap items-center gap-3 border-b bg-muted/40 px-6 py-2 text-sm max-md:px-4"
    >
      {children}
    </div>
  );
}
