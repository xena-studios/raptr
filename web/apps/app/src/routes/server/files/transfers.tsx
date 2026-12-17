// Bringing files in from elsewhere: a download from a link, or a copy from another
// server over SFTP (checking its key first). Both run in the engine; the strip shows
// each with its progress and a cancel, and the folder refreshes when one finishes.
import type { TransfersListResult } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { CheckCircle2, Link2, Loader2, Server, ShieldCheck, X, XCircle } from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { bytes } from "@/lib/format";
import { type Machine, useMachine } from "@/lib/machine";
import { refreshFiles } from "./model";

type Job = TransfersListResult[number];

const transfersKey = (id: string) => ["transfers", id] as const;
const watch = (machine: Machine, id: string) =>
  void machine.queryClient.invalidateQueries({ queryKey: transfersKey(id) });

/** The name a link's file would get: its last part, if it looks like a name. */
function nameFromUrl(url: string): string {
  try {
    const last = decodeURIComponent(new URL(url).pathname.split("/").at(-1) ?? "");
    return /^[^/\\]+\.[\w.-]+$/.test(last) ? last : "";
  } catch {
    return "";
  }
}

export function LinkDialog({
  id,
  dir,
  open,
  onClose,
}: {
  id: string;
  dir: string;
  open: boolean;
  onClose: () => void;
}) {
  const machine = useMachine();
  const { raptr } = machine;
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const edited = useRef(false);
  const [busy, setBusy] = useState(false);
  // Each time it opens: empty, the name following the address again.
  useEffect(() => {
    if (!open) return;
    setUrl("");
    setName("");
    edited.current = false;
  }, [open]);

  async function submit(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      await raptr.call("files_pull", { id, dir, url: url.trim(), name: name.trim() || null });
      watch(machine, id);
      onClose();
    } catch (err) {
      toast.error("Couldn't start the download", message(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={submit} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>Download from a link</DialogTitle>
            <DialogDescription>
              Into {dir || "the server's folder"}. Public http(s) addresses only, up to 10 GB.
            </DialogDescription>
          </DialogHeader>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="pull-url">Address</Label>
            <Input
              id="pull-url"
              autoFocus
              placeholder="https://…/plugin.jar"
              value={url}
              onChange={(e) => {
                setUrl(e.target.value);
                if (!edited.current) setName(nameFromUrl(e.target.value));
              }}
            />
          </div>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="pull-name">Save as</Label>
            <Input
              id="pull-name"
              placeholder="From the address"
              value={name}
              onChange={(e) => {
                edited.current = true;
                setName(e.target.value);
              }}
            />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={!url.trim() || busy}>
              Download
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

type SftpForm = {
  host: string;
  port: string;
  user: string;
  auth: "password" | "key";
  password: string;
  key: string;
  passphrase: string;
  remote: string;
};
const EMPTY: SftpForm = {
  host: "",
  port: "22",
  user: "",
  auth: "password",
  password: "",
  key: "",
  passphrase: "",
  remote: "",
};

export function SftpDialog({
  id,
  dir,
  open,
  onClose,
}: {
  id: string;
  dir: string;
  open: boolean;
  onClose: () => void;
}) {
  const machine = useMachine();
  const { raptr } = machine;
  const [form, setForm] = useState<SftpForm>(EMPTY);
  const [hostKey, setHostKey] = useState<{ algorithm: string; fingerprint: string } | null>(null);
  const [busy, setBusy] = useState(false);
  // Closing forgets everything typed, the password or key above all.
  useEffect(() => {
    if (open) return;
    setForm(EMPTY);
    setHostKey(null);
  }, [open]);
  const set = (change: Partial<SftpForm>) => {
    setForm((f) => ({ ...f, ...change }));
    if ("host" in change || "port" in change) setHostKey(null);
  };
  const port = Number(form.port) || 22;
  const ready =
    form.host.trim() &&
    form.user.trim() &&
    form.remote.trim() &&
    (form.auth === "password" ? form.password : form.key.trim());

  async function check(e: FormEvent) {
    e.preventDefault();
    setBusy(true);
    try {
      setHostKey(await raptr.call("sftp_host_key", { host: form.host.trim(), port }));
    } catch (err) {
      toast.error("Couldn't reach that server", message(err));
    } finally {
      setBusy(false);
    }
  }

  async function start() {
    if (!hostKey) return;
    setBusy(true);
    try {
      await raptr.call("files_sftp_import", {
        id,
        dir,
        host: form.host.trim(),
        port,
        user: form.user.trim(),
        password: form.auth === "password" ? form.password : null,
        private_key: form.auth === "key" ? form.key : null,
        passphrase: form.auth === "key" && form.passphrase ? form.passphrase : null,
        remote_path: form.remote.trim(),
        fingerprint: hostKey.fingerprint,
      });
      watch(machine, id);
      setForm(EMPTY);
      setHostKey(null);
      onClose();
    } catch (err) {
      toast.error("Couldn't start the import", message(err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <form onSubmit={check} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>Copy from another server (SFTP)</DialogTitle>
            <DialogDescription>
              Into {dir || "the server's folder"}. Files already here are never replaced. The
              password or key is used for this copy only and isn't saved.
            </DialogDescription>
          </DialogHeader>
          <div className="grid grid-cols-[1fr_6rem] gap-3">
            <Field label="Host" id="sftp-host">
              <Input
                id="sftp-host"
                autoFocus
                placeholder="play.example.com"
                value={form.host}
                onChange={(e) => set({ host: e.target.value })}
              />
            </Field>
            <Field label="Port" id="sftp-port">
              <Input
                id="sftp-port"
                inputMode="numeric"
                value={form.port}
                onChange={(e) => set({ port: e.target.value.replace(/\D/g, "") })}
              />
            </Field>
          </div>
          <Field label="User" id="sftp-user">
            <Input
              id="sftp-user"
              autoComplete="off"
              value={form.user}
              onChange={(e) => set({ user: e.target.value })}
            />
          </Field>
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1.5 text-sm font-medium">Sign in with</legend>
            <div className="flex gap-1 rounded-lg bg-muted p-1 text-sm">
              {(["password", "key"] as const).map((a) => (
                <label
                  key={a}
                  className={cn(
                    "flex-1 cursor-pointer rounded-md py-1 text-center has-focus-visible:ring-2 has-focus-visible:ring-ring",
                    form.auth === a && "bg-card shadow-sm",
                  )}
                >
                  <input
                    type="radio"
                    name="sftp-auth"
                    className="sr-only"
                    checked={form.auth === a}
                    onChange={() => set({ auth: a })}
                  />
                  {a === "password" ? "A password" : "A private key"}
                </label>
              ))}
            </div>
            {form.auth === "password" ? (
              <Input
                type="password"
                aria-label="Password"
                autoComplete="off"
                value={form.password}
                onChange={(e) => set({ password: e.target.value })}
              />
            ) : (
              <>
                <textarea
                  aria-label="Private key"
                  placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                  spellCheck={false}
                  value={form.key}
                  onChange={(e) => set({ key: e.target.value })}
                  className="h-24 resize-none rounded-lg border bg-transparent px-3 py-2 font-mono text-xs outline-none focus-visible:border-ring"
                />
                <Input
                  type="password"
                  aria-label="Key passphrase (if it has one)"
                  placeholder="Passphrase, if it has one"
                  value={form.passphrase}
                  onChange={(e) => set({ passphrase: e.target.value })}
                />
              </>
            )}
          </fieldset>
          <Field label="Folder or file to copy" id="sftp-remote">
            <Input
              id="sftp-remote"
              placeholder="/home/you/server/config"
              value={form.remote}
              onChange={(e) => set({ remote: e.target.value })}
            />
          </Field>

          {hostKey && (
            <div className="flex gap-3 rounded-lg border border-ok/40 bg-ok-wash p-3 text-sm">
              <ShieldCheck className="mt-0.5 size-4 shrink-0 text-ok" />
              <div className="min-w-0">
                <p>
                  {form.host.trim()} says its key is{" "}
                  <span className="text-muted-foreground">({hostKey.algorithm})</span>:
                </p>
                <p className="mt-1 font-mono text-xs break-all">{hostKey.fingerprint}</p>
                <p className="mt-1 text-xs text-muted-foreground">
                  If you can, check it matches the one your host shows. The copy stops if it
                  changes.
                </p>
              </div>
            </div>
          )}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            {hostKey ? (
              <Button type="button" onClick={() => void start()} disabled={!ready || busy}>
                It matches: copy
              </Button>
            ) : (
              <Button type="submit" disabled={!form.host.trim() || busy}>
                {busy && <Loader2 data-icon="inline-start" className="animate-spin" />} Check the
                server
              </Button>
            )}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Field({ label, id, children }: { label: string; id: string; children: React.ReactNode }) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      {children}
    </div>
  );
}

/** Downloads and imports under way (and just finished), above the list. */
export function TransfersStrip({ id }: { id: string }) {
  const machine = useMachine();
  const { raptr } = machine;
  const jobs = useQuery({
    queryKey: transfersKey(id),
    // Exports have their own dialog (Export server).
    queryFn: () =>
      raptr.call("transfers_list", { id }).then((list) => list.filter((j) => j.kind !== "export")),
    // Every second while one runs; otherwise only when asked (a new one starts).
    refetchInterval: (query) =>
      query.state.data?.some((j) => j.state === "running") ? 1000 : false,
  });
  const [hidden, setHidden] = useState<Set<number>>(new Set());
  const seen = useRef(new Map<number, Job["state"]>());

  // When one finishes: refresh the folders, and say so.
  useEffect(() => {
    for (const j of jobs.data ?? []) {
      const before = seen.current.get(j.job);
      seen.current.set(j.job, j.state);
      if (before !== "running" || j.state === "running") continue;
      refreshFiles(machine, id);
      if (j.state === "done")
        toast.success(
          j.kind === "link" ? `Downloaded ${j.path ?? j.current ?? "the file"}` : "Copied it in",
          j.skipped ? `${j.skipped} already here, left as they were` : undefined,
        );
      else if (j.state === "failed") toast.error("The transfer stopped", j.error ?? undefined);
    }
  }, [jobs.data, id, machine]);

  const shown = (jobs.data ?? []).filter((j) => !hidden.has(j.job));
  if (!shown.length) return null;
  return (
    <ul className="shrink-0 divide-y border-b bg-sunken/40">
      {shown.map((j) => (
        <TransferRow
          key={j.job}
          job={j}
          onCancel={() =>
            void raptr
              .call("transfer_cancel", { id, job: j.job })
              .then(() => watch(machine, id))
              .catch((e) => toast.error("Couldn't stop it", message(e)))
          }
          onHide={() => setHidden((h) => new Set(h).add(j.job))}
        />
      ))}
    </ul>
  );
}

function TransferRow({
  job: j,
  onCancel,
  onHide,
}: {
  job: Job;
  onCancel: () => void;
  onHide: () => void;
}) {
  const running = j.state === "running";
  const pct = j.total ? Math.min(100, Math.round((j.done / j.total) * 100)) : null;
  const Icon = j.kind === "link" ? Link2 : Server;
  const detail = running
    ? [
        j.files != null && `${j.files} files`,
        `${bytes(j.done)}${j.total ? ` of ${bytes(j.total)}` : ""}`,
        j.current,
      ]
        .filter(Boolean)
        .join(" · ")
    : j.state === "done"
      ? [j.path ?? "Done", j.skipped ? `${j.skipped} already here, skipped` : null]
          .filter(Boolean)
          .join(" · ")
      : j.state === "cancelled"
        ? "Stopped"
        : (j.error ?? "Failed");
  return (
    <li className="flex items-center gap-3 px-3 py-2 text-sm">
      {j.state === "done" ? (
        <CheckCircle2 className="size-4 shrink-0 text-ok" />
      ) : j.state === "failed" ? (
        <XCircle className="size-4 shrink-0 text-danger" />
      ) : (
        <Icon className="size-4 shrink-0 text-muted-foreground" />
      )}
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-mono text-xs">{j.label}</span>
          {running && pct !== null && (
            <span className="font-mono text-xs text-muted-foreground tabular-nums">{pct}%</span>
          )}
        </div>
        {running && (
          <div className="mt-1 h-1 overflow-hidden rounded-full bg-muted">
            <div
              className={cn(
                "h-full rounded-full bg-brand",
                pct === null
                  ? "w-1/3 animate-pulse"
                  : "w-full origin-left transition-transform duration-300 ease-out",
              )}
              style={pct !== null ? { transform: `scaleX(${pct / 100})` } : undefined}
            />
          </div>
        )}
        <p className="mt-0.5 truncate text-xs text-muted-foreground">{detail}</p>
      </div>
      {running ? (
        <Button size="xs" variant="outline" onClick={onCancel}>
          Stop
        </Button>
      ) : (
        <button
          type="button"
          aria-label="Hide"
          onClick={onHide}
          className="grid size-6 place-items-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground"
        >
          <X className="size-3.5" />
        </button>
      )}
    </li>
  );
}
