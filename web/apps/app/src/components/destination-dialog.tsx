// Adding or changing a place backups are copied to: a folder (an external drive, a NAS,
// a synced folder) or S3-compatible storage, with presets for the usual providers. It's
// checked before it's saved, and can encrypt backups with a password.
import type {
  BackupDestinationSaveParams,
  BackupDestinationsListResult,
  BackupDestinationTestResult,
} from "@raptr/protocol";
import {
  Check,
  Cloud,
  ExternalLink,
  FolderOpen,
  HardDrive,
  Lock,
  type LucideIcon,
  TriangleAlert,
} from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { Field } from "@/components/form";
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
import { Switch } from "@/components/ui/switch";
import { toast } from "@/components/ui/toast";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { useMachine } from "@/lib/machine";
import { canPick, pickPath } from "@/lib/pick";

export type Destination = BackupDestinationsListResult[number];

interface Provider {
  id: string;
  label: string;
  line: string;
  icon: LucideIcon;
  /** The endpoint for a region (or an account id, for R2). */
  endpoint?: (region: string) => string;
  regionLabel?: string;
  regionPlaceholder?: string;
  keyLabel: string;
  secretLabel: string;
  help?: { label: string; href: string };
  pathStyle?: boolean;
}

const PROVIDERS: Provider[] = [
  {
    id: "folder",
    label: "A folder",
    line: "An external drive, a NAS, or a folder that syncs (iCloud Drive, Dropbox).",
    icon: HardDrive,
    keyLabel: "",
    secretLabel: "",
  },
  {
    id: "b2",
    label: "Backblaze B2",
    line: "Cheap and simple; 10 GB free.",
    icon: Cloud,
    endpoint: (r) => `https://s3.${r}.backblazeb2.com`,
    regionLabel: "Region",
    regionPlaceholder: "us-west-004",
    keyLabel: "keyID",
    secretLabel: "applicationKey",
    help: {
      label: "Make a bucket and an application key",
      href: "https://www.backblaze.com/docs/cloud-storage-create-and-manage-app-keys",
    },
  },
  {
    id: "r2",
    label: "Cloudflare R2",
    line: "No fees to download; 10 GB free.",
    icon: Cloud,
    endpoint: (account) => `https://${account}.r2.cloudflarestorage.com`,
    regionLabel: "Account ID",
    regionPlaceholder: "the 32 characters in your R2 dashboard",
    keyLabel: "Access Key ID",
    secretLabel: "Secret Access Key",
    help: {
      label: "Make an R2 API token",
      href: "https://developers.cloudflare.com/r2/api/tokens/",
    },
  },
  {
    id: "aws",
    label: "Amazon S3",
    line: "AWS's storage.",
    icon: Cloud,
    endpoint: (r) => `https://s3.${r}.amazonaws.com`,
    regionLabel: "Region",
    regionPlaceholder: "us-east-1",
    keyLabel: "Access key ID",
    secretLabel: "Secret access key",
  },
  {
    id: "wasabi",
    label: "Wasabi",
    line: "Flat pricing, no download fees.",
    icon: Cloud,
    endpoint: (r) => `https://s3.${r}.wasabisys.com`,
    regionLabel: "Region",
    regionPlaceholder: "us-east-1",
    keyLabel: "Access key",
    secretLabel: "Secret key",
  },
  {
    id: "other",
    label: "Other S3-compatible",
    line: "MinIO, Garage, a NAS's S3 service, any other.",
    icon: Cloud,
    keyLabel: "Access key ID",
    secretLabel: "Secret access key",
    pathStyle: true,
  },
];

/** Which preset an existing destination was made from, by its endpoint. */
function providerOf(d: Destination): Provider {
  const pick = (id: string) => PROVIDERS.find((p) => p.id === id) as Provider;
  if (d.kind === "folder") return pick("folder");
  const e = d.s3?.endpoint ?? "";
  if (e.includes("backblazeb2.com")) return pick("b2");
  if (e.includes("r2.cloudflarestorage.com")) return pick("r2");
  if (e.includes("amazonaws.com")) return pick("aws");
  if (e.includes("wasabisys.com")) return pick("wasabi");
  return pick("other");
}

/** The region (or R2 account) back out of a preset's endpoint. */
function regionOf(p: Provider, endpoint: string): string {
  if (p.id === "r2") return endpoint.match(/^https:\/\/([^.]+)\.r2/)?.[1] ?? "";
  return endpoint.match(/s3\.([^.]+)\./)?.[1] ?? "";
}

export function DestinationDialog({
  open,
  editing,
  onClose,
  onSaved,
}: {
  open: boolean;
  /** Null makes a new one. */
  editing: Destination | null;
  onClose: () => void;
  onSaved?: (d: Destination) => void;
}) {
  const { raptr, queryClient, remote } = useMachine();
  const [provider, setProvider] = useState<Provider | null>(null);
  const [name, setName] = useState("");
  const [folder, setFolder] = useState("");
  const [region, setRegion] = useState("");
  const [endpoint, setEndpoint] = useState("");
  const [bucket, setBucket] = useState("");
  const [prefix, setPrefix] = useState("raptr");
  const [keyId, setKeyId] = useState("");
  const [secret, setSecret] = useState("");
  const [pathStyle, setPathStyle] = useState(false);
  const [encrypt, setEncrypt] = useState(false);
  const [password, setPassword] = useState("");
  const [again, setAgain] = useState("");
  const [test, setTest] = useState<BackupDestinationTestResult | null>(null);
  const [busy, setBusy] = useState<"test" | "save" | null>(null);

  // Each time it opens: the destination being changed, or a blank one.
  useEffect(() => {
    if (!open) return;
    const p = editing ? providerOf(editing) : null;
    setProvider(p);
    setName(editing?.name ?? "");
    setFolder(editing?.folder ?? "");
    setEndpoint(editing?.s3?.endpoint ?? "");
    setRegion(p && editing?.s3 ? regionOf(p, editing.s3.endpoint) : "");
    setBucket(editing?.s3?.bucket ?? "");
    setPrefix(editing?.s3?.prefix ?? "raptr");
    setKeyId(editing?.s3?.access_key_id ?? "");
    setPathStyle(editing?.s3?.path_style ?? false);
    setSecret("");
    setEncrypt(false);
    setPassword("");
    setAgain("");
    setTest(null);
    setBusy(null);
  }, [open, editing]);

  const isFolder = provider?.id === "folder";
  const finalEndpoint =
    provider?.endpoint && region.trim() ? provider.endpoint(region.trim()) : endpoint.trim();
  const passwordProblem =
    encrypt && !editing
      ? password.length < 8
        ? "At least 8 characters."
        : password !== again
          ? "The two don't match."
          : null
      : null;
  const missing = !provider
    ? true
    : isFolder
      ? !folder.trim()
      : !finalEndpoint || !bucket.trim() || !keyId.trim() || (!editing && !secret);

  function input(): BackupDestinationSaveParams {
    return {
      id: editing?.id ?? null,
      name: name.trim() || provider?.label || "Backups",
      kind: isFolder ? "folder" : "s3",
      folder: isFolder ? folder.trim() : null,
      s3: isFolder
        ? null
        : {
            endpoint: finalEndpoint,
            region: provider?.id === "r2" ? "auto" : region.trim() || null,
            bucket: bucket.trim(),
            prefix: prefix.trim() || null,
            access_key_id: keyId.trim(),
            secret_access_key: secret || null,
            path_style: pathStyle,
          },
      password: encrypt && !editing ? password : null,
    };
  }

  async function check() {
    setBusy("test");
    try {
      setTest(await raptr.call("backup_destination_test", input()));
    } catch (e) {
      setTest({ ok: false, message: message(e), found: [] });
    } finally {
      setBusy(null);
    }
  }

  async function save(e: FormEvent) {
    e.preventDefault();
    if (missing || passwordProblem) return;
    setBusy("save");
    try {
      const saved = await raptr.call("backup_destination_save", input());
      void queryClient.invalidateQueries({ queryKey: ["destinations"] });
      toast.success(editing ? "Destination saved" : `Added ${saved.name}`);
      onSaved?.(saved);
      onClose();
    } catch (err) {
      setTest({ ok: false, message: message(err), found: [] });
    } finally {
      setBusy(null);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="flex max-h-[88vh] flex-col gap-0 p-0 sm:max-w-xl">
        {!provider ? (
          <div className="flex flex-col gap-4 overflow-y-auto p-6">
            <DialogHeader>
              <DialogTitle>Add a destination</DialogTitle>
              <DialogDescription>
                Where copies of your backups go, so they survive this computer failing. Only what
                changed since the last copy is sent.
              </DialogDescription>
            </DialogHeader>
            <div className="grid gap-2 sm:grid-cols-2">
              {PROVIDERS.map((p) => {
                const Icon = p.icon;
                return (
                  <button
                    key={p.id}
                    type="button"
                    onClick={() => {
                      setProvider(p);
                      setName(p.id === "folder" ? "" : p.label);
                      setPathStyle(Boolean(p.pathStyle));
                    }}
                    className="flex items-start gap-3 rounded-lg border bg-card p-3.5 text-left transition-colors hover:border-brand/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                  >
                    <span className="grid size-8 shrink-0 place-items-center rounded-md bg-sunken text-muted-foreground">
                      <Icon className="size-4" />
                    </span>
                    <span className="min-w-0">
                      <span className="block text-sm font-medium">{p.label}</span>
                      <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                        {p.line}
                      </span>
                    </span>
                  </button>
                );
              })}
            </div>
          </div>
        ) : (
          <form onSubmit={save} className="flex min-h-0 flex-1 flex-col">
            <div className="flex flex-col gap-4 overflow-y-auto p-6">
              <DialogHeader>
                <DialogTitle>{editing ? `Change ${editing.name}` : provider.label}</DialogTitle>
                <DialogDescription>
                  {isFolder
                    ? "Raptr makes a folder per server inside it."
                    : "Use a bucket just for this, and a key that can only reach that bucket."}
                  {provider.help && (
                    <>
                      {" "}
                      <a
                        href={provider.help.href}
                        target="_blank"
                        rel="noreferrer"
                        className="inline-flex items-center gap-0.5 text-brand-strong hover:underline"
                      >
                        {provider.help.label} <ExternalLink className="size-3" />
                      </a>
                    </>
                  )}
                </DialogDescription>
              </DialogHeader>

              <Field label="Name" htmlFor="dest-name" help="How it's shown in Raptr.">
                <Input
                  id="dest-name"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder={isFolder ? "External drive" : provider.label}
                  maxLength={60}
                />
              </Field>

              {isFolder ? (
                <Field label="Folder" htmlFor="dest-folder">
                  <div className="flex gap-2">
                    <Input
                      id="dest-folder"
                      value={folder}
                      onChange={(e) => setFolder(e.target.value)}
                      placeholder="/Volumes/Backup Drive/Raptr"
                      className="font-mono text-xs"
                    />
                    {canPick && !remote && (
                      <Button
                        type="button"
                        variant="outline"
                        onClick={async () => {
                          const [picked] = await pickPath({ folder: true, title: "Back up into…" });
                          if (picked) setFolder(picked);
                        }}
                      >
                        <FolderOpen data-icon="inline-start" /> Choose
                      </Button>
                    )}
                  </div>
                </Field>
              ) : (
                <div className="grid gap-4 sm:grid-cols-2">
                  {provider.endpoint ? (
                    <Field
                      label={provider.regionLabel}
                      htmlFor="dest-region"
                      help={
                        finalEndpoint ? (
                          <span className="font-mono">{finalEndpoint}</span>
                        ) : undefined
                      }
                    >
                      <Input
                        id="dest-region"
                        value={region}
                        onChange={(e) => setRegion(e.target.value)}
                        placeholder={provider.regionPlaceholder}
                        className="font-mono text-xs"
                        autoComplete="off"
                      />
                    </Field>
                  ) : (
                    <Field label="Endpoint" htmlFor="dest-endpoint">
                      <Input
                        id="dest-endpoint"
                        value={endpoint}
                        onChange={(e) => setEndpoint(e.target.value)}
                        placeholder="https://minio.home.lan:9000"
                        className="font-mono text-xs"
                      />
                    </Field>
                  )}
                  <Field label="Bucket" htmlFor="dest-bucket">
                    <Input
                      id="dest-bucket"
                      value={bucket}
                      onChange={(e) => setBucket(e.target.value)}
                      className="font-mono text-xs"
                      autoComplete="off"
                    />
                  </Field>
                  <Field label={provider.keyLabel} htmlFor="dest-key">
                    <Input
                      id="dest-key"
                      value={keyId}
                      onChange={(e) => setKeyId(e.target.value)}
                      className="font-mono text-xs"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  </Field>
                  <Field label={provider.secretLabel} htmlFor="dest-secret">
                    <Input
                      id="dest-secret"
                      type="password"
                      value={secret}
                      onChange={(e) => setSecret(e.target.value)}
                      placeholder={editing ? "Saved; type a new one to change it" : undefined}
                      className="font-mono text-xs"
                      autoComplete="new-password"
                    />
                  </Field>
                  <Field
                    label="Folder in the bucket"
                    htmlFor="dest-prefix"
                    help="Backups go under it, one folder per server."
                  >
                    <Input
                      id="dest-prefix"
                      value={prefix}
                      onChange={(e) => setPrefix(e.target.value)}
                      className="font-mono text-xs"
                    />
                  </Field>
                  {provider.id === "other" && (
                    <div className="flex items-center justify-between gap-3 self-end pb-2 text-sm">
                      <span id="dest-path-style">Path-style addresses</span>
                      <Switch
                        checked={pathStyle}
                        onCheckedChange={setPathStyle}
                        aria-labelledby="dest-path-style"
                      />
                    </div>
                  )}
                </div>
              )}

              {editing ? (
                editing.encrypted && (
                  <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                    <Lock className="size-3.5" /> Backups here are encrypted with the password set
                    when it was added.
                  </p>
                )
              ) : (
                <div className="rounded-lg border bg-sunken/40 p-3">
                  {/* biome-ignore lint/a11y/noLabelWithoutControl: the switch inside is the control */}
                  <label className="flex items-start justify-between gap-4">
                    <span>
                      <span className="flex items-center gap-1.5 text-sm font-medium">
                        <Lock className="size-3.5" /> Encrypt backups with a password
                      </span>
                      <span className="mt-0.5 block text-xs text-pretty text-muted-foreground">
                        Nobody with access to {isFolder ? "the folder" : "the bucket"} can read
                        them. You need the password to restore them on another computer.
                      </span>
                    </span>
                    <Switch checked={encrypt} onCheckedChange={setEncrypt} className="mt-0.5" />
                  </label>
                  {encrypt && (
                    <div className="mt-3 grid gap-3 sm:grid-cols-2">
                      <Field
                        label="Password"
                        htmlFor="dest-pass"
                        error={
                          password && passwordProblem === "At least 8 characters."
                            ? passwordProblem
                            : undefined
                        }
                      >
                        <Input
                          id="dest-pass"
                          type="password"
                          value={password}
                          onChange={(e) => setPassword(e.target.value)}
                          autoComplete="new-password"
                        />
                      </Field>
                      <Field
                        label="Again"
                        htmlFor="dest-again"
                        error={
                          again && passwordProblem === "The two don't match."
                            ? passwordProblem
                            : undefined
                        }
                      >
                        <Input
                          id="dest-again"
                          type="password"
                          value={again}
                          onChange={(e) => setAgain(e.target.value)}
                          autoComplete="new-password"
                        />
                      </Field>
                      <p className="flex items-start gap-1.5 text-xs text-pretty text-warn-text sm:col-span-2">
                        <TriangleAlert className="mt-px size-3.5 shrink-0" /> If it's lost, these
                        backups can't be opened by anyone, Raptr included. Keep it in a password
                        manager.
                      </p>
                    </div>
                  )}
                </div>
              )}

              {test && (
                <p
                  role="status"
                  className={cn(
                    "flex items-start gap-2 rounded-lg border px-3 py-2 text-sm text-pretty",
                    test.ok ? "border-ok/40 bg-ok-wash" : "border-danger/40 bg-danger-wash",
                  )}
                >
                  {test.ok ? (
                    <Check className="mt-0.5 size-4 shrink-0 text-ok" />
                  ) : (
                    <TriangleAlert className="mt-0.5 size-4 shrink-0 text-danger" />
                  )}
                  <span>
                    {test.message}
                    {test.found.length > 0 && (
                      <span className="block text-xs text-muted-foreground">
                        Backups already there for: {test.found.join(", ")}.
                      </span>
                    )}
                  </span>
                </p>
              )}
            </div>
            <DialogFooter className="m-0 px-6 py-3">
              {!editing && (
                <Button
                  type="button"
                  variant="ghost"
                  className="mr-auto"
                  onClick={() => setProvider(null)}
                >
                  Back
                </Button>
              )}
              <Button
                type="button"
                variant="outline"
                disabled={missing || busy !== null}
                onClick={() => void check()}
              >
                {busy === "test" ? "Checking…" : "Check it works"}
              </Button>
              <Button type="submit" disabled={missing || Boolean(passwordProblem) || busy !== null}>
                {busy === "save" ? "Checking and saving…" : editing ? "Save" : "Add"}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}
