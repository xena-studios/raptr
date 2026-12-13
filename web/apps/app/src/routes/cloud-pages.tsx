// The web app's own pages (app.raptr.dev): its home (the account's machines, or signing
// in), the sign-in page, `/pair?code=` (a machine's pairing code, from its QR or link) and
// `/device?code=` (approving a desktop app's sign-in). They work in the desktop app too,
// where /pair and /device are reached from Settings instead.
import { isUsable } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate, useSearch } from "@tanstack/react-router";
import { Cloud, Plus, Server } from "lucide-react";
import type { ReactNode } from "react";
import { ClaimCodeForm, DeviceApproval, SignIn } from "@/components/cloud";
import { Failed, Loading } from "@/components/empty";
import { connectionText, MachineDot, openAddMachine } from "@/components/machines";
import { ScreenHeader } from "@/components/page";
import { Button, buttonVariants } from "@/components/ui/button";
import { cloudQ, useCloudMachines, useCloudMe } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { isUp } from "@/lib/format";
import { machineFor, useConnection } from "@/lib/machine";
import { queryClient } from "@/lib/queries";

/** A narrow page with a title, for the account pages. */
function Page({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader title={title} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-md flex-col gap-4 px-4 pt-6 pb-12 sm:px-6">
          {children}
        </div>
      </div>
    </div>
  );
}

/** Cloud couldn't be asked who's signed in: say so, with a retry. */
function Unreachable() {
  const me = useQuery(cloudQ.me(), queryClient);
  return <Failed error={me.error} retry={() => void me.refetch()} />;
}

/** Sign in first, then `children`. */
function SignedIn({ why, children }: { why: string; children: ReactNode }) {
  const me = useCloudMe();
  const failed = useQuery(cloudQ.me(), queryClient).isError;
  if (failed) return <Unreachable />;
  if (me === undefined) return <Loading />;
  if (me === null)
    return (
      <>
        <p className="text-sm text-muted-foreground">{why}</p>
        <SignIn />
      </>
    );
  return children;
}

export function SignInPage() {
  const me = useCloudMe();
  if (me) return <Navigate to="/" replace />;
  return (
    <Page title="Sign in to Raptr Cloud">
      <p className="text-sm text-muted-foreground">
        Your servers, from any browser or your phone. Machines connect out to Raptr Cloud, and
        everything between you and them is end-to-end encrypted.
      </p>
      <SignIn />
    </Page>
  );
}

export function PairPage() {
  const { code } = useSearch({ from: "/pair" });
  const navigate = useNavigate();
  return (
    <Page title="Add a machine">
      <SignedIn why="Sign in to add this machine to your account.">
        <ClaimCodeForm initialCode={code} onDone={() => void navigate({ to: "/" })} />
      </SignedIn>
    </Page>
  );
}

export function DevicePage() {
  const { code } = useSearch({ from: "/device" });
  return (
    <Page title="Sign in the Raptr app">
      <SignedIn why="Sign in here first, then approve the app.">
        <DeviceApproval initialCode={code} />
      </SignedIn>
    </Page>
  );
}

/** The web app's home: the account's machines and their servers, or signing in. */
export function WebHome() {
  const me = useCloudMe();
  const failed = useQuery(cloudQ.me(), queryClient).isError;
  const { list, ready } = useCloudMachines();
  if (failed)
    return (
      <Page title="Raptr">
        <Unreachable />
      </Page>
    );
  if (me === undefined || (me && !ready))
    return (
      <div className="p-8">
        <Loading />
      </div>
    );
  if (me === null)
    return (
      <Page title="Raptr">
        <div className="flex flex-col gap-2 rounded-lg border bg-card p-4">
          <Cloud className="size-5 text-brand" aria-hidden="true" />
          <p className="font-medium">Your servers, wherever you are</p>
          <p className="text-sm text-muted-foreground">
            Sign in to Raptr Cloud to reach the machines you've linked: start and stop servers,
            watch their consoles, edit files and more.
          </p>
        </div>
        <SignIn />
      </Page>
    );
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title="Machines"
        actions={
          <Button onClick={() => openAddMachine("code")}>
            <Plus data-icon="inline-start" /> Add a machine
          </Button>
        }
      >
        {list.length === 1 ? "1 machine" : `${list.length} machines`} on Raptr Cloud
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex max-w-6xl flex-col gap-4 px-4 pt-6 pb-12 sm:px-6">
          {list.length === 0 ? (
            <div className="rounded-lg border border-dashed p-6 text-sm text-muted-foreground">
              No machines yet. On a computer running Raptr, use "Link this computer" in its Settings
              → Raptr Cloud, or run <code>raptr link</code> on a server, then add it here with the
              code it shows.
            </div>
          ) : (
            <ul className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
              {list.map((m) => (
                <MachineCard key={m.id} id={m.id} name={m.name} online={m.online} />
              ))}
            </ul>
          )}
        </div>
      </div>
    </div>
  );
}

function MachineCard({ id, name, online }: { id: string; name: string; online: boolean }) {
  const state = useConnection(id);
  const machine = machineFor(id);
  const servers = useQuery({ ...machine.q.servers(), enabled: online }, machine.queryClient).data;
  const running = servers?.filter((s) => isUp(s.state)).length ?? 0;
  return (
    <li className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <div className="flex items-center gap-2">
        <MachineDot state={online ? state : { state: "offline", reason: "" }} />
        <p className="min-w-0 flex-1 truncate font-medium">{name}</p>
        <span className="text-xs text-muted-foreground">
          {online ? connectionText(state) : "Offline"}
        </span>
      </div>
      {servers && servers.length > 0 ? (
        <ul className="flex flex-col gap-1">
          {servers.map((s) => (
            <li key={s.id}>
              <Link
                to="/m/$machine/servers/$id"
                params={{ machine: id, id: s.id }}
                className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-muted"
              >
                <Server className="size-3.5 text-muted-foreground" aria-hidden="true" />
                <span className="min-w-0 flex-1 truncate">{s.name}</span>
                <span
                  className={cn(
                    "text-xs",
                    isUp(s.state) ? "text-ok-text" : "text-muted-foreground",
                  )}
                >
                  {isUp(s.state) ? "Running" : "Stopped"}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      ) : (
        <p className="text-sm text-muted-foreground">
          {!online
            ? "It isn't connected to Raptr Cloud right now."
            : servers
              ? "No servers yet."
              : isUsable(state)
                ? "Loading…"
                : "Connecting…"}
        </p>
      )}
      {servers && (
        <p className="text-xs text-muted-foreground">
          {running} of {servers.length} running
        </p>
      )}
      <Link
        to="/new"
        search={{ machine: id }}
        className={cn(buttonVariants({ variant: "outline", size: "sm" }), "self-start")}
      >
        <Plus data-icon="inline-start" /> New server
      </Link>
    </li>
  );
}
