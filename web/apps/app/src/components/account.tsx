// Settings → Account: signing in to Raptr Cloud (signed out), then the profile (a display
// name and a picture teammates see), sign-in and security, devices, and deleting the
// account.
import type { CloudMe, CloudProvider } from "@raptr/protocol";
import { toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ImageUp, LogOut, Trash2 } from "lucide-react";
import { type FormEvent, useRef, useState } from "react";
import { Avatar } from "@/components/avatar";
import { ProviderIcon } from "@/components/brand-icons";
import { CloudUrl, Devices, SignIn } from "@/components/cloud";
import { useConfirm } from "@/components/confirm";
import { Failed, Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Section } from "@/components/page";
import {
  ChangeEmail,
  ConfirmItsYou,
  failure,
  Security,
  SignInProviders,
} from "@/components/sign-in-methods";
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
import { toast } from "@/components/ui/toast";
import {
  canUploadPicture,
  cloudQ,
  deleteAccount,
  nameProblem,
  PROVIDER_LABEL,
  type Proof,
  pictureFromProvider,
  removePicture,
  setDisplayName,
  signOut,
  uploadPicture,
} from "@/lib/cloud";
import { message } from "@/lib/errors";
import { queryClient } from "@/lib/queries";
import { openSettings } from "@/lib/settings-modal";

/** The account, once it's known: `children` with it, or signing in. */
function WithMe({ children }: { children: (me: CloudMe) => React.ReactNode }) {
  const me = useQuery(cloudQ.me(), queryClient);
  if (me.isPending) return <Loading />;
  if (me.isError) return <Failed error={me.error} retry={() => void me.refetch()} />;
  if (!me.data) return <CloudSignedOut />;
  return children(me.data);
}

/** Settings → Raptr Cloud, signed out: what it is, and signing in. */
export function CloudSignedOut() {
  return (
    <>
      <Section
        title="Raptr Cloud"
        description="Reach your machines from anywhere, in a browser at cloud.raptr.dev or on your phone, and share them with friends or staff. No ports to open. It's optional: Raptr works fully without it."
      >
        <SignIn framed />
      </Section>
      <CloudUrl />
    </>
  );
}

// Profile ------------------------------------------------------------------------------------

/** Settings → Account → Profile. */
export function ProfileSettings() {
  return (
    <WithMe>
      {(me) => (
        <>
          <Section
            title="Profile"
            description="How people you share machines with see you: in member lists, invites and the audit log."
          >
            <div className="flex flex-col gap-5 rounded-lg border bg-card p-4 sm:p-5">
              <Picture me={me} />
              <DisplayName me={me} />
            </div>
          </Section>
          <SignOutRow me={me} />
          <DangerZone me={me} />
        </>
      )}
    </WithMe>
  );
}

function Picture({ me }: { me: CloudMe }) {
  const file = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const uploads = useQuery(
    { queryKey: ["cloud", "can-upload"], queryFn: canUploadPicture, staleTime: Infinity },
    queryClient,
  ).data;
  const fromProviders = me.identities.filter((i) => i.avatar_url);
  const run = async (what: string, work: () => Promise<void>, done: string) => {
    setBusy(what);
    try {
      await work();
      toast.success(done);
    } catch (e) {
      toast.error("Couldn't change your picture", message(e));
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-4">
      <Avatar id={me.user.id} name={me.user.name} url={me.user.avatar_url} size="lg" />
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div>
          <p className="truncate font-medium">Signed in as {me.user.name}</p>
          <p className="truncate text-xs text-muted-foreground">{me.user.email}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          {uploads && (
            <>
              <input
                ref={file}
                type="file"
                accept="image/png,image/jpeg,image/webp,image/gif,image/heic,image/avif"
                className="sr-only"
                tabIndex={-1}
                aria-hidden="true"
                onChange={(e) => {
                  const f = e.target.files?.[0];
                  e.target.value = "";
                  if (f) void run("upload", () => uploadPicture(f), "Picture changed");
                }}
              />
              <Button
                size="sm"
                variant="outline"
                disabled={busy !== null}
                onClick={() => file.current?.click()}
              >
                <ImageUp data-icon="inline-start" />
                {busy === "upload" ? "Uploading…" : "Upload a picture"}
              </Button>
            </>
          )}
          {fromProviders.map((i) => (
            <Button
              key={i.provider}
              size="sm"
              variant="outline"
              disabled={busy !== null}
              onClick={() =>
                void run(
                  i.provider,
                  () => pictureFromProvider(i.provider as CloudProvider),
                  `Using your ${PROVIDER_LABEL[i.provider]} picture`,
                )
              }
            >
              <ProviderIcon provider={i.provider} className="size-3.5" />
              Use my {PROVIDER_LABEL[i.provider]} picture
            </Button>
          ))}
          {me.user.avatar_url && (
            <Button
              size="sm"
              variant="ghost"
              disabled={busy !== null}
              onClick={() => void run("remove", removePicture, "Picture removed")}
            >
              Remove
            </Button>
          )}
        </div>
        {uploads === false && (
          <p className="text-xs text-muted-foreground">
            To upload a picture, open Raptr Cloud in your browser at cloud.raptr.dev.
          </p>
        )}
      </div>
    </div>
  );
}

function DisplayName({ me }: { me: CloudMe }) {
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const value = draft ?? me.user.name;
  const problem = draft === null ? null : nameProblem(value);
  const changed = value.trim() !== me.user.name;
  const save = async (e: FormEvent) => {
    e.preventDefault();
    if (problem || !changed) return;
    setBusy(true);
    try {
      await setDisplayName(value);
      setDraft(null);
      toast.success("Name saved");
    } catch (err) {
      toast.error("Couldn't save your name", message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={(e) => void save(e)} className="flex flex-col gap-2">
      <Field
        label="Display name"
        htmlFor="profile-name"
        error={problem}
        help="Your name or nickname, up to 60 characters."
      >
        <div className="flex gap-2">
          <Input
            id="profile-name"
            value={value}
            maxLength={60}
            autoComplete="nickname"
            aria-invalid={problem ? true : undefined}
            onChange={(e) => setDraft(e.target.value)}
            className="max-w-sm"
          />
          <Button type="submit" disabled={busy || !changed || Boolean(problem)}>
            {busy ? "Saving…" : "Save"}
          </Button>
        </div>
      </Field>
    </form>
  );
}

function SignOutRow({ me }: { me: CloudMe }) {
  const { confirm } = useConfirm();
  const [busy, setBusy] = useState(false);
  const out = async () => {
    const ok = await confirm({
      title: "Sign out of Raptr Cloud?",
      description:
        "Machines you reach through Raptr Cloud disappear from here until you sign in again. They keep running, and nothing on them changes.",
      confirm: "Sign out",
    });
    if (!ok) return;
    setBusy(true);
    try {
      await signOut();
    } catch (e) {
      toast.error("Couldn't sign out", message(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-wrap items-center gap-3 rounded-lg border bg-card px-4 py-3">
      <p className="min-w-0 flex-1 basis-56 text-sm">
        <span className="block font-medium">Sign out on this device</span>
        <span className="block text-xs text-muted-foreground">
          {me.user.email} stays signed in on your other devices.
        </span>
      </p>
      <Button variant="outline" size="sm" onClick={() => void out()} disabled={busy}>
        <LogOut data-icon="inline-start" /> Sign out
      </Button>
    </div>
  );
}

// Deleting the account -----------------------------------------------------------------------

function DangerZone({ me }: { me: CloudMe }) {
  const [open, setOpen] = useState(false);
  return (
    <Section title="Delete account">
      <div className="flex flex-wrap items-center gap-3 rounded-lg border border-danger/40 bg-danger-wash px-4 py-3">
        <p className="min-w-0 flex-1 basis-64 text-sm text-pretty">
          Your account, sign-ins and devices go for good, and your machines are unlinked. Servers
          keep running on them. This can't be undone.
        </p>
        <Button
          variant="outline"
          size="sm"
          className="text-danger-text hover:text-danger-text"
          onClick={() => setOpen(true)}
        >
          <Trash2 data-icon="inline-start" /> Delete account…
        </Button>
      </div>
      {open && <DeleteAccountDialog me={me} onClose={() => setOpen(false)} />}
    </Section>
  );
}

function DeleteAccountDialog({ me, onClose }: { me: CloudMe; onClose: () => void }) {
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [owner, setOwner] = useState(false);
  const [checking, setChecking] = useState(false);
  const matches = email.trim().toLowerCase() === me.user.email.toLowerCase();
  const go = async (proof?: Proof) => {
    setBusy(true);
    setError("");
    setOwner(false);
    try {
      await deleteAccount(email.trim(), proof);
      toast.success("Your account is deleted", "We emailed you to confirm.");
      onClose();
    } catch (e) {
      const c = toCloudError(e);
      if (c.code === "cancelled") return;
      setOwner(c.code === "sole_owner");
      setError(failure(e));
    } finally {
      setBusy(false);
    }
  };
  const submit = (e: FormEvent) => {
    e.preventDefault();
    if (!matches) return;
    if (me.two_factor) setChecking(true);
    else void go();
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Delete your Raptr Cloud account?</DialogTitle>
          <DialogDescription>
            Your sign-ins, passkeys, devices and personal organisation go, and its machines are
            unlinked (their servers keep running). Organisations you share stay with their other
            owners.
          </DialogDescription>
        </DialogHeader>
        {checking ? (
          <ConfirmItsYou
            me={me}
            action="delete your account"
            busy={busy}
            error={error}
            onProof={(proof) => void go(proof)}
            onCancel={() => {
              setChecking(false);
              setError("");
            }}
          />
        ) : (
          <form onSubmit={submit} className="flex flex-col gap-4">
            <Field label={`Type ${me.user.email} to confirm`} htmlFor="delete-email">
              <Input
                id="delete-email"
                type="email"
                autoFocus
                value={email}
                autoComplete="off"
                onChange={(e) => setEmail(e.target.value)}
              />
            </Field>
            {error && (
              <p
                role="alert"
                className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text"
              >
                {error}
              </p>
            )}
            <DialogFooter>
              {owner && (
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => {
                    onClose();
                    openSettings("team");
                  }}
                >
                  Go to Teams
                </Button>
              )}
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" variant="destructive" disabled={busy || !matches}>
                Delete account
              </Button>
            </DialogFooter>
          </form>
        )}
        {checking && owner && (
          <Button
            variant="outline"
            onClick={() => {
              onClose();
              openSettings("team");
            }}
          >
            Go to Teams
          </Button>
        )}
      </DialogContent>
    </Dialog>
  );
}

// Sign-in and security, devices --------------------------------------------------------------

/** Settings → Account → Sign-in & security. */
export function SecuritySettings() {
  return (
    <WithMe>
      {(me) => (
        <>
          <Section
            title="Email"
            description="Your account is its email: sign-in links go there, and it gets you back in if you lose everything else."
          >
            <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
              <p className="text-sm">
                <span className="font-medium selectable">{me.user.email}</span>
              </p>
              <ChangeEmail me={me} />
            </div>
          </Section>
          <SignInProviders me={me} />
          <Security me={me} />
        </>
      )}
    </WithMe>
  );
}

/** Settings → Account → Devices. */
export function DevicesSettings() {
  return <WithMe>{() => <Devices />}</WithMe>;
}
