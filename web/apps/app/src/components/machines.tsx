// Machines in the sidebar and the dialogs for them: each machine's section (its state,
// version and right-click menu), the + menu once there are machines, and "Add a
// machine" with what comes after it (installing or starting Raptr there). The machines
// list lives in this computer's engine, so these all talk to it (`raptr`, not the
// screen's machine).
import { type ConnectionState, isCloudMachine, isUsable } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ChevronDown, Cloud, Database, Plus, Server, TerminalSquare } from "lucide-react";
import {
  type FormEvent,
  type ReactNode,
  Suspense,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import { ClaimCodeForm, SignIn } from "@/components/cloud";
import { useConfirm } from "@/components/confirm";
import { Section } from "@/components/page";
import { Tip } from "@/components/tip";
import { Button } from "@/components/ui/button";
import { ContextMenu, ContextMenuContent, ContextMenuTrigger } from "@/components/ui/context-menu";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { toast } from "@/components/ui/toast";
import { modKey } from "@/lib/chrome";
import { MoveMachineDialog } from "@/lib/chunks";
import { renameCloudMachine, unlinkCloudMachine, useCloudMe } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { Link, useNavigate } from "@/lib/link";
import { localLive } from "@/lib/live";
import { forgetMachine, LOCAL, reconnect, useConnection } from "@/lib/machine";
import {
  type MachineView,
  thisComputer,
  useCompat,
  useMachineList,
  useMachineName,
} from "@/lib/machine-list";
import { q, queryClient } from "@/lib/queries";
import { inDesktop, raptr, webBuild } from "@/lib/raptr";
import { useSshHosts } from "@/lib/ssh-hosts";
import { teamQ } from "@/lib/teams";

// The dialog, opened from the + menu, Settings or a machine's section --------------------

type DialogState =
  | { open: false }
  | { open: true; machine: string | null; way?: "ssh" | "code"; code?: string };
let dialog: DialogState = { open: false };
const dialogListeners = new Set<() => void>();
function setDialog(next: DialogState) {
  dialog = next;
  for (const l of dialogListeners) l();
}

/** Opens "Add a machine" (over SSH, or with a code from Raptr Cloud). */
export function openAddMachine(way?: "ssh" | "code", code?: string): void {
  setDialog({ open: true, machine: null, way, code });
}

/** Opens the steps to get Raptr going on a machine already added. */
export function openMachineSetup(machine: string): void {
  setDialog({ open: true, machine });
}

/** Where the machine dialog lives (once, in the window). */
export function MachineDialogs() {
  const state = useSyncExternalStore(
    (l) => {
      dialogListeners.add(l);
      return () => dialogListeners.delete(l);
    },
    () => dialog,
  );
  return (
    <AddMachineDialog
      open={state.open}
      machine={state.open ? state.machine : null}
      way={state.open ? state.way : undefined}
      code={state.open ? state.code : undefined}
      onClose={() => setDialog({ open: false })}
    />
  );
}

// The + menu ---------------------------------------------------------------------------

/** The sidebar's + once there are machines: a new server, or another machine. */
export function NewMenu() {
  return (
    <DropdownMenu>
      <Tip label="New server or machine">
        <DropdownMenuTrigger
          aria-label="New server or machine"
          className="grid size-8 shrink-0 place-items-center rounded-md text-sidebar-muted transition-colors hover:bg-sidebar-row-hover hover:text-sidebar-foreground data-popup-open:bg-sidebar-row-active"
        >
          <Plus className="size-4" />
        </DropdownMenuTrigger>
      </Tip>
      <DropdownMenuContent align="end" className="min-w-48">
        <DropdownMenuItem render={<Link to="/new" />}>
          <Plus /> New server
          <span className="ml-auto pl-4 text-xs text-muted-foreground">{modKey}N</span>
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => openAddMachine()}>
          <Server /> Add a machine…
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

// A machine's section in the sidebar ---------------------------------------------------

const dotTone: Record<ConnectionState["state"], string> = {
  connected: "bg-ok",
  update_needed: "bg-warn",
  connecting: "bg-warn animate-pulse",
  reconnecting: "bg-warn animate-pulse",
  offline: "bg-muted-foreground/50",
  not_installed: "bg-muted-foreground/50",
  not_running: "bg-muted-foreground/50",
};

/** How a machine's connection is doing, in a few words. */
export function connectionText(state: ConnectionState): string {
  switch (state.state) {
    case "connected":
      return "Connected";
    case "update_needed":
      return "Needs an update";
    case "connecting":
      return "Connecting…";
    case "reconnecting":
      return "Reconnecting…";
    case "offline":
      return "Offline";
    case "not_installed":
      return "Raptr isn't installed there";
    case "not_running":
      return "Raptr isn't running there";
  }
}

export function MachineDot({ state }: { state: ConnectionState }) {
  return (
    <span
      aria-hidden="true"
      className={cn("inline-block size-2 shrink-0 rounded-full", dotTone[state.state])}
    />
  );
}

function useFoldedMachine(id: string): [boolean, () => void] {
  const key = `raptr.sidebar.machine.${id}`;
  const [folded, setFolded] = useState(() => {
    try {
      return localStorage.getItem(key) === "folded";
    } catch {
      return false;
    }
  });
  return [
    folded,
    () => {
      setFolded(!folded);
      try {
        localStorage.setItem(key, folded ? "open" : "folded");
      } catch {
        // Not remembered.
      }
    },
  ];
}

/** A machine's servers under its name, its connection's dot and its Raptr's version.
 *  While it can't be reached, its last-known servers stay, greyed. */
export function MachineSection({ id, children }: { id: string; children: ReactNode }) {
  const name = useMachineName(id);
  const shown = id === LOCAL ? thisComputer() : name;
  const state = useConnection(id);
  const { version, compat } = useCompat(id);
  const localVersion = useQuery(q.hello(), queryClient).data?.version;
  const [folded, toggle] = useFoldedMachine(id);
  const usable = isUsable(state);
  const v = id === LOCAL ? localVersion : version;
  const header = (
    <button
      type="button"
      aria-expanded={!folded}
      onClick={toggle}
      title={
        state.state === "offline" || state.state === "reconnecting"
          ? `${shown}: ${connectionText(state)}${state.reason ? ` (${state.reason})` : ""}`
          : `${shown}: ${connectionText(state)}`
      }
      className="flex h-8 w-full items-center gap-2 rounded-md px-2 text-[0.8rem] font-semibold text-sidebar-foreground transition-colors hover:bg-sidebar-row-hover"
    >
      <MachineDot state={state} />
      <span className="truncate">{shown}</span>
      {isCloudMachine(id) && !webBuild && (
        <Cloud className="size-3 shrink-0 text-sidebar-muted" aria-label="through Raptr Cloud" />
      )}
      <span className="ml-auto flex shrink-0 items-center gap-1.5 text-xs font-normal text-sidebar-muted">
        {!usable ? (
          <span>{connectionText(state)}</span>
        ) : (
          <>
            <span className="sr-only">{connectionText(state)}, Raptr</span>
            {v && <span className={cn(compat !== "ok" && "text-warn-text")}>{v}</span>}
          </>
        )}
        <ChevronDown className={cn("size-3 transition-transform", folded && "-rotate-90")} />
      </span>
    </button>
  );
  return (
    <section aria-label={shown} className="mt-3 first:mt-0">
      {id === LOCAL ? header : <MachineContextMenu id={id}>{header}</MachineContextMenu>}
      {!folded && (
        <div className="pl-1">
          {(state.state === "not_installed" || state.state === "not_running") && (
            <button
              type="button"
              onClick={() => openMachineSetup(id)}
              className="mx-2 mt-1 mb-1 block text-left text-xs text-sidebar-muted underline-offset-2 hover:text-sidebar-foreground hover:underline"
            >
              {state.state === "not_installed" ? "Install Raptr there…" : "Start Raptr there…"}
            </button>
          )}
          <div className={cn(!usable && "opacity-50")}>{children}</div>
        </div>
      )}
    </section>
  );
}

/** A machine's right-click menu: rename, remove, reconnect, a terminal there. */
function MachineContextMenu({ id, children }: { id: string; children: ReactNode }) {
  const name = useMachineName(id);
  const { confirm, prompt } = useConfirm();
  const navigate = useNavigate();
  const terminal = useQuery(q.settings(), queryClient).data?.settings.preferred_terminal;

  const cloud = isCloudMachine(id);
  const view = useMachineList().find((m) => m.id === id);
  const role = view?.cloud?.role;
  // Through Raptr Cloud, renaming, unlinking and the machine's databases are an owner's or
  // admin's; moving it to another organisation is an owner's, when they have another.
  const cloudAdmin = !cloud || role === "owner" || role === "admin";
  const me = useCloudMe();
  const orgs = useQuery(
    { ...teamQ.orgs(), enabled: Boolean(me) && role === "owner" },
    queryClient,
  ).data;
  const canMove =
    role === "owner" &&
    Boolean(orgs?.some((o) => o.role === "owner" && o.id !== view?.cloud?.org_id));
  const [moving, setMoving] = useState(false);

  const rename = async () => {
    const next = (
      await prompt({ title: "Rename machine", label: "Name", initial: name, confirm: "Rename" })
    )?.trim();
    if (!next || next === name) return;
    try {
      if (cloud) await renameCloudMachine(id, next);
      else {
        await raptr.call("machine_rename", { id, name: next });
        void queryClient.invalidateQueries({ queryKey: ["machines"] });
      }
    } catch (e) {
      toast.error("Couldn't rename it", message(e));
    }
  };

  const remove = async () => {
    const ok = await confirm(
      cloud
        ? {
            title: `Unlink ${name}?`,
            description:
              "It leaves your Raptr Cloud account, and forgets its link. Its servers keep running there; link it again with a new code whenever you like.",
            confirm: "Unlink",
          }
        : {
            title: `Remove ${name}?`,
            description:
              "Raptr forgets this machine. Nothing on it changes: its servers keep running there, and you can add it again.",
            confirm: "Remove",
          },
    );
    if (!ok) return;
    try {
      if (cloud) await unlinkCloudMachine(id);
      else {
        await raptr.call("machine_remove", { id });
        forgetMachine(id);
        await queryClient.invalidateQueries({ queryKey: ["machines"] });
      }
      const { router } = await import("@/router");
      if (router.state.location.pathname.startsWith(`/m/${id}/`)) void navigate({ to: "/" });
    } catch (e) {
      toast.error("Couldn't remove it", message(e));
    }
  };

  return (
    <ContextMenu>
      <ContextMenuTrigger className="block">{children}</ContextMenuTrigger>
      <ContextMenuContent className="min-w-48">
        {cloudAdmin && (
          <DropdownMenuItem
            onClick={() =>
              void navigate({ to: "/m/$machine/databases", params: { machine: id } } as never)
            }
          >
            <Database /> Databases
          </DropdownMenuItem>
        )}
        <DropdownMenuItem onClick={() => void reconnect(id)}>Reconnect</DropdownMenuItem>
        {Boolean(terminal) && !cloud && (
          <DropdownMenuItem onClick={() => void openMachineTerminal(id)}>
            <TerminalSquare /> Open a terminal there
          </DropdownMenuItem>
        )}
        {cloudAdmin && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem onClick={() => void rename()}>Rename…</DropdownMenuItem>
            {canMove && (
              <DropdownMenuItem onClick={() => setMoving(true)}>
                Move to organisation…
              </DropdownMenuItem>
            )}
            <DropdownMenuItem variant="destructive" onClick={() => void remove()}>
              {cloud ? "Unlink…" : "Remove…"}
            </DropdownMenuItem>
          </>
        )}
      </ContextMenuContent>
      {moving && view?.cloud && (
        <Suspense fallback={null}>
          <MoveMachineDialog
            machine={id}
            name={name}
            from={view.cloud.org_id}
            onClose={() => setMoving(false)}
          />
        </Suspense>
      )}
    </ContextMenu>
  );
}

/** Opens your terminal signed in to the machine (`ssh box`). */
export async function openMachineTerminal(machine: string): Promise<void> {
  if (!inDesktop) {
    toast.success("A terminal would open here", `ssh ${machine}`);
    return;
  }
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("machine_terminal", { machine });
  } catch (e) {
    toast.error("Couldn't open a terminal", message(e));
  }
}

// Adding a machine -----------------------------------------------------------------------

type Step =
  | { kind: "form" }
  | { kind: "not_installed"; id: string; name: string }
  | { kind: "not_running"; id: string; name: string }
  | { kind: "running"; id: string; name: string; what: "install" | "start" }
  | { kind: "failed"; id: string; name: string; what: "install" | "start"; error: string }
  /** SSH signs in as root there: offer to make a user for Raptr. */
  | { kind: "root"; id: string; name: string }
  /** Running, with one thing left to do by hand. */
  | { kind: "warning"; id: string; name: string; warning: string };

/** The user Raptr makes for itself on a machine reached as root. */
const SERVICE_USER = "raptr";

function AddMachineDialog({
  open,
  machine,
  way,
  code,
  onClose,
}: {
  open: boolean;
  /** A machine already added, to get Raptr going there. */
  machine: string | null;
  /** Over SSH (the default) or with a code from Raptr Cloud. */
  way?: "ssh" | "code";
  /** A pairing code to fill in. */
  code?: string;
  onClose: () => void;
}) {
  const list = useMachineList();
  const [mode, setMode] = useState<"ssh" | "code">("ssh");
  useEffect(() => {
    if (open) setMode(webBuild ? "code" : (way ?? "ssh"));
  }, [open, way]);
  const hosts = useSshHosts();
  const [host, setHost] = useState("");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [step, setStep] = useState<Step>({ kind: "form" });
  const [lines, setLines] = useState<string[]>([]);
  const output = useRef<HTMLPreElement>(null);

  // Each time it opens: a fresh form, or the machine's next step.
  useEffect(() => {
    if (!open) return;
    setHost("");
    setName("");
    setError("");
    setLines([]);
    setBusy(false);
    if (!machine) setStep({ kind: "form" });
  }, [open, machine]);

  const known = list.find((m) => m.id === machine);
  const setupState = useConnection(machine ?? LOCAL);
  useEffect(() => {
    if (!open || !machine || !known) return;
    setStep((s) => {
      if (s.kind !== "not_installed" && s.kind !== "not_running" && s.kind !== "form") return s;
      return setupState.state === "not_running"
        ? { kind: "not_running", id: machine, name: known.name }
        : { kind: "not_installed", id: machine, name: known.name };
    });
  }, [open, machine, known, setupState.state]);

  // The command's output, as it comes.
  const runningId = step.kind === "running" ? step.id : null;
  useEffect(() => {
    if (!runningId) return;
    return localLive.onMachineOutput((m, line) => {
      if (m === runningId) setLines((l) => [...l.slice(-200), line]);
    });
  }, [runningId]);
  useEffect(() => {
    if (lines.length) output.current?.scrollTo({ top: output.current.scrollHeight });
  }, [lines]);

  const unused = hosts.filter((h) => !list.some((m) => m.ssh?.host === h));

  async function add(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const r = await raptr.call("machine_add", {
        host: host.trim(),
        name: name.trim() || null,
      });
      await queryClient.invalidateQueries({ queryKey: ["machines"] });
      const { id, name: added } = r.machine;
      if (r.status === "ready") {
        toast.success(`Added ${added}`, r.version ? `It runs Raptr ${r.version}.` : undefined);
        onClose();
      } else setStep({ kind: r.status, id, name: added });
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  }

  async function run(what: "install" | "start", id: string, label: string, user?: string) {
    setLines([]);
    setStep({ kind: "running", id, name: label, what });
    try {
      const r =
        what === "install"
          ? await raptr.call("machine_install", user ? { id, user } : { id })
          : await raptr.call("machine_start", { id });
      if (r.root) {
        setStep({ kind: "root", id, name: label });
        return;
      }
      if (!r.ok) throw new Error(r.error ?? "It didn't finish.");
      if (user) await queryClient.invalidateQueries({ queryKey: ["machines"] });
      await reconnect(id);
      if (r.warning) {
        setStep({ kind: "warning", id, name: label, warning: r.warning });
        return;
      }
      toast.success(`Raptr is running on ${label}`);
      onClose();
    } catch (err) {
      setStep({ kind: "failed", id, name: label, what, error: message(err) });
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && step.kind !== "running" && onClose()}>
      <DialogContent className="sm:max-w-lg">
        {step.kind === "form" && mode === "code" ? (
          <div className="flex flex-col gap-4">
            <DialogHeader>
              <DialogTitle>Add a machine</DialogTitle>
              <DialogDescription>
                Link a machine with the code it shows, and reach its servers through Raptr Cloud
                from anywhere. Nothing opens on its router.
              </DialogDescription>
            </DialogHeader>
            {!webBuild && <WayTabs mode={mode} setMode={setMode} />}
            <CodeWay code={code} onClose={onClose} />
          </div>
        ) : step.kind === "form" ? (
          <form onSubmit={add} className="flex flex-col gap-4">
            <DialogHeader>
              <DialogTitle>Add a machine</DialogTitle>
              <DialogDescription>
                Run servers on another computer, like a spare PC or a rented box, and manage them
                here. Raptr signs in with your SSH keys, like <code>ssh</code> in a terminal.
              </DialogDescription>
            </DialogHeader>
            <WayTabs mode={mode} setMode={setMode} />
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="machine-host">SSH host</Label>
              <Input
                id="machine-host"
                autoFocus
                list="machine-hosts"
                placeholder="box, or me@192.168.1.20"
                value={host}
                onChange={(e) => setHost(e.target.value)}
                autoCapitalize="off"
                autoCorrect="off"
                spellCheck={false}
              />
              <datalist id="machine-hosts">
                {unused.map((h) => (
                  <option key={h} value={h} />
                ))}
              </datalist>
              {unused.length > 0 && (
                <p className="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
                  From your SSH config:
                  {unused.slice(0, 8).map((h) => (
                    <button
                      key={h}
                      type="button"
                      onClick={() => setHost(h)}
                      className="rounded border px-1.5 py-0.5 font-mono text-foreground/80 hover:bg-muted"
                    >
                      {h}
                    </button>
                  ))}
                </p>
              )}
            </div>
            <div className="flex flex-col gap-1.5">
              <Label htmlFor="machine-name">Name (optional)</Label>
              <Input
                id="machine-name"
                placeholder={host.trim() || "The host"}
                value={name}
                maxLength={40}
                onChange={(e) => setName(e.target.value)}
              />
            </div>
            {error && (
              <p
                role="alert"
                className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text"
              >
                {error}
              </p>
            )}
            <p className="text-xs text-muted-foreground">
              It needs to sign in without a password prompt. Linux and macOS machines work.
            </p>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={!host.trim() || busy}>
                {busy ? "Checking…" : "Add machine"}
              </Button>
            </DialogFooter>
          </form>
        ) : (
          <div className="flex flex-col gap-4">
            <DialogHeader>
              <DialogTitle>
                {step.kind === "not_installed"
                  ? `Raptr isn't on ${step.name} yet`
                  : step.kind === "root"
                    ? `Make a user for Raptr on ${step.name}?`
                    : step.kind === "warning"
                      ? `Raptr is running on ${step.name}`
                      : step.kind === "not_running"
                        ? `Raptr isn't running on ${step.name}`
                        : step.kind === "running"
                          ? step.what === "install"
                            ? `Installing Raptr on ${step.name}…`
                            : `Starting Raptr on ${step.name}…`
                          : step.what === "install"
                            ? "The install didn't finish"
                            : "Raptr didn't start"}
              </DialogTitle>
              <DialogDescription>
                {step.kind === "not_installed"
                  ? "SSH works. Raptr can install itself there and start with the machine, so your servers keep running when you're away."
                  : step.kind === "root"
                    ? "This computer signs in there as root, and Raptr runs game servers as a normal user. Raptr can set one up for you."
                    : step.kind === "warning"
                      ? "One thing is left to do there by hand."
                      : step.kind === "not_running"
                        ? "Raptr is installed there but isn't running. Start it, and it keeps running in the background."
                        : step.kind === "running"
                          ? "This takes a minute."
                          : step.error}
              </DialogDescription>
            </DialogHeader>
            {step.kind === "root" && (
              <ul className="flex list-disc flex-col gap-1 pl-5 text-sm text-muted-foreground">
                <li>
                  Make a user called <code>{SERVICE_USER}</code> there.
                </li>
                <li>
                  Let the SSH keys that sign in as root sign in as <code>{SERVICE_USER}</code> too.
                </li>
                <li>Keep its services running when nobody is logged in.</li>
                <li>
                  Install Raptr for <code>{SERVICE_USER}</code>, and sign in as{" "}
                  <code>{SERVICE_USER}</code> from now on.
                </li>
              </ul>
            )}
            {step.kind === "warning" && (
              <p
                role="status"
                className="rounded-md border border-warn/40 bg-warn-wash px-3 py-2 text-sm text-foreground selectable"
              >
                {step.warning}
              </p>
            )}
            {(step.kind === "running" || step.kind === "failed") && (
              <pre
                ref={output}
                role="log"
                aria-label="Output"
                className="max-h-48 min-h-20 overflow-auto rounded-md bg-terminal p-3 font-mono text-xs text-terminal-text selectable"
              >
                {lines.join("\n") || "…"}
              </pre>
            )}
            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                onClick={onClose}
                disabled={step.kind === "running"}
              >
                {step.kind === "running" ? "Working…" : step.kind === "warning" ? "Done" : "Later"}
              </Button>
              {step.kind === "not_installed" && (
                <Button onClick={() => void run("install", step.id, step.name)}>
                  Install Raptr there
                </Button>
              )}
              {step.kind === "not_running" && (
                <Button onClick={() => void run("start", step.id, step.name)}>Start it</Button>
              )}
              {step.kind === "failed" && (
                <Button onClick={() => void run(step.what, step.id, step.name)}>Try again</Button>
              )}
              {step.kind === "root" && (
                <Button onClick={() => void run("install", step.id, step.name, SERVICE_USER)}>
                  Make the user and install
                </Button>
              )}
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}

/** Over SSH, or with a code from Raptr Cloud. */
function WayTabs({
  mode,
  setMode,
}: {
  mode: "ssh" | "code";
  setMode: (m: "ssh" | "code") => void;
}) {
  const tab = (id: "ssh" | "code", label: string) => (
    <button
      type="button"
      role="tab"
      aria-selected={mode === id}
      onClick={() => setMode(id)}
      className={cn(
        "flex-1 rounded-md px-3 py-1.5 text-sm transition-colors",
        mode === id
          ? "bg-background font-medium text-foreground shadow-sm"
          : "text-muted-foreground hover:text-foreground",
      )}
    >
      {label}
    </button>
  );
  return (
    <div role="tablist" aria-label="How to reach it" className="flex gap-1 rounded-lg bg-muted p-1">
      {tab("ssh", "Over SSH")}
      {tab("code", "With a code from Raptr Cloud")}
    </div>
  );
}

/** Claiming a pairing code; signing in to Raptr Cloud first if need be. */
function CodeWay({ code, onClose }: { code?: string; onClose: () => void }) {
  const me = useCloudMe();
  if (me === undefined) return <p className="text-sm text-muted-foreground">Checking…</p>;
  if (me === null)
    return (
      <div className="flex flex-col gap-3">
        <p className="text-sm">Sign in to Raptr Cloud first.</p>
        <SignIn />
      </div>
    );
  return (
    <ClaimCodeForm
      initialCode={code}
      onDone={onClose}
      footer={(submit) => (
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            Cancel
          </Button>
          {submit}
        </DialogFooter>
      )}
    />
  );
}

// Settings → Machines ---------------------------------------------------------------------

/** The machines added, and adding another. */
export function MachinesSettings() {
  const list = useMachineList().filter((m) => !m.local);
  return (
    <Section
      title="Your servers on other machines"
      description={
        <>
          Run servers on a spare PC or a rented Linux box and manage them from here. Raptr signs in
          with your SSH keys, like <code>ssh</code> in a terminal, so there's nothing to open on
          your router and no password to give Raptr.
        </>
      }
      actions={
        <Button size="sm" onClick={() => openAddMachine()}>
          <Plus data-icon="inline-start" /> Add a machine
        </Button>
      }
    >
      {list.length === 0 ? (
        <p className="rounded-lg border border-dashed p-4 text-sm text-muted-foreground">
          No machines yet. Your servers run on this computer.
        </p>
      ) : (
        <ul className="flex flex-col divide-y rounded-lg border bg-card">
          {list.map((m) => (
            <MachineRow
              key={m.id}
              id={m.id}
              name={m.name}
              host={m.kind === "cloud" ? "Raptr Cloud" : sshText(m.ssh)}
            />
          ))}
        </ul>
      )}
    </Section>
  );
}

/** `me@box:2222`, as typed into ssh. */
function sshText(ssh: MachineView["ssh"]): string {
  if (!ssh) return "";
  return `${ssh.user ? `${ssh.user}@` : ""}${ssh.host}${ssh.port ? `:${ssh.port}` : ""}`;
}

function MachineRow({ id, name, host }: { id: string; name: string; host: string }) {
  const state = useConnection(id);
  const { version } = useCompat(id);
  return (
    <li>
      <MachineContextMenu id={id}>
        <div className="flex items-center gap-3 px-4 py-3">
          <MachineDot state={state} />
          <div className="min-w-0 flex-1">
            <p className="truncate font-medium">{name}</p>
            <p className="truncate font-mono text-xs text-muted-foreground">{host}</p>
          </div>
          <span className="text-xs text-muted-foreground">
            {isUsable(state) && version ? `Raptr ${version}` : connectionText(state)}
          </span>
          {(state.state === "not_installed" || state.state === "not_running") && (
            <Button size="xs" variant="outline" onClick={() => openMachineSetup(id)}>
              {state.state === "not_installed" ? "Install" : "Start"}
            </Button>
          )}
        </div>
      </MachineContextMenu>
    </li>
  );
}
