// Raptr Cloud in the app's screens: signing in (a passkey on the web; the system browser
// from the desktop app), the account and its devices, the Cloud URL for self-hosters,
// which way to reach a machine that has both, adding a machine by its pairing code, and
// approving a desktop's sign-in. Settings → Raptr Cloud puts them together; the web app's
// /pair and /device pages use the code forms on their own.
import { type CloudDevice, looksLikeCode, normalizeCode, toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Cloud, Laptop, LogOut, Monitor, Smartphone } from "lucide-react";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  approveDevice,
  cancelDesktopSignIn,
  claimCode,
  cloudBackend,
  cloudQ,
  type DesktopSignIn,
  lookUpDevice,
  type PendingSignIn,
  revokeDevice,
  setCloudUrl,
  signIn,
  signOut,
  signUp,
  startDesktopSignIn,
  useCloudMe,
} from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { queryClient } from "@/lib/queries";
import { webBuild } from "@/lib/raptr";
import { type Prefer, setPrefer, usePrefer } from "@/lib/twins";
import { LinkThisComputer } from "./link-computer";
import { Organisations } from "./orgs";

/** How this app signs in: passkeys in a browser, the system browser from the desktop. */
function useBackendKind() {
  return useQuery(
    {
      queryKey: ["cloud", "backend"],
      queryFn: async () => {
        const b = await cloudBackend;
        return { kind: b.kind, canSetUrl: b.canSetUrl };
      },
      staleTime: Number.POSITIVE_INFINITY,
    },
    queryClient,
  ).data;
}

// Settings → Raptr Cloud ---------------------------------------------------------------------

export function CloudSettings() {
  const me = useQuery(cloudQ.me(), queryClient);
  return (
    <>
      <Section
        title="Raptr Cloud"
        description="Reach your machines from anywhere: in a browser at app.raptr.dev or on your phone, with no ports to open. It's optional; Raptr works fully without it."
      >
        {me.isPending ? (
          <Loading />
        ) : me.isError ? (
          <Failed error={me.error} retry={() => void me.refetch()} />
        ) : me.data ? (
          <Account name={me.data.user.name} email={me.data.user.email} />
        ) : (
          <SignIn />
        )}
      </Section>
      {me.data && <Organisations />}
      {me.data && !webBuild && <LinkThisComputer />}
      {me.data && <Devices />}
      {me.data && !webBuild && <PreferSetting />}
      <CloudUrl />
    </>
  );
}

function Account({ name, email }: { name: string; email: string | null }) {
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
    <div className="flex items-center gap-3 rounded-lg border bg-card p-4">
      <div className="grid size-9 shrink-0 place-items-center rounded-full bg-brand-wash text-brand">
        <Cloud className="size-4" aria-hidden="true" />
      </div>
      <div className="min-w-0 flex-1">
        <p className="truncate font-medium">Signed in as {name}</p>
        {email && <p className="truncate text-xs text-muted-foreground">{email}</p>}
      </div>
      <Button variant="outline" size="sm" onClick={() => void out()} disabled={busy}>
        <LogOut data-icon="inline-start" /> Sign out
      </Button>
    </div>
  );
}

/** Signing in: a passkey in a browser; on the desktop, a code approved in the browser. */
export function SignIn({ className }: { className?: string }) {
  const backend = useBackendKind();
  if (!backend) return <Loading />;
  return backend.kind === "desktop" ? (
    <DesktopSignInCard className={className} />
  ) : (
    <PasskeySignIn className={className} />
  );
}

function PasskeySignIn({ className }: { className?: string }) {
  const [mode, setMode] = useState<"in" | "new">("in");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const run = async (e?: FormEvent) => {
    e?.preventDefault();
    setBusy(true);
    setError("");
    try {
      if (mode === "in") await signIn();
      else await signUp(name.trim());
    } catch (err) {
      const c = toCloudError(err);
      if (c.code !== "cancelled") setError(c.code === "network" ? c.message : message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form
      onSubmit={(e) => void run(e)}
      className={cn("flex flex-col gap-4 rounded-lg border bg-card p-4", className)}
    >
      {mode === "in" ? (
        <p className="text-sm text-muted-foreground">
          Sign in with the passkey you made for Raptr Cloud: your fingerprint, face or device PIN.
          No password.
        </p>
      ) : (
        <Field
          label="Your name"
          htmlFor="cloud-name"
          help="Shown to you, and to people you work with. A passkey is made on this device."
        >
          <Input
            id="cloud-name"
            autoFocus
            value={name}
            maxLength={100}
            onChange={(e) => setName(e.target.value)}
            autoComplete="name"
          />
        </Field>
      )}
      {error && (
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {error}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" disabled={busy || (mode === "new" && !name.trim())}>
          {busy
            ? "Waiting for your passkey…"
            : mode === "in"
              ? "Sign in with a passkey"
              : "Make my account"}
        </Button>
        <Button
          type="button"
          variant="ghost"
          onClick={() => {
            setMode(mode === "in" ? "new" : "in");
            setError("");
          }}
        >
          {mode === "in" ? "New here? Make an account" : "I have an account"}
        </Button>
      </div>
    </form>
  );
}

function DesktopSignInCard({ className }: { className?: string }) {
  const [code, setCode] = useState<DesktopSignIn | null>(null);
  const [busy, setBusy] = useState(false);
  const me = useCloudMe();
  // Stop waiting when the card goes away (Settings closed) before it's approved.
  useEffect(() => {
    if (me) setCode(null);
  }, [me]);
  useEffect(() => () => void cancelDesktopSignIn().catch(() => {}), []);
  const start = async () => {
    setBusy(true);
    try {
      setCode(await startDesktopSignIn());
    } catch (e) {
      toast.error("Couldn't start signing in", message(e));
    } finally {
      setBusy(false);
    }
  };
  if (code)
    return (
      <div className={cn("flex flex-col gap-3 rounded-lg border bg-card p-4", className)}>
        <p className="text-sm">
          Your browser opened Raptr Cloud. Check that it shows this code, then approve:
        </p>
        <p className="font-mono text-2xl font-semibold tracking-[0.2em] selectable">
          <span className="sr-only">Sign-in code: </span>
          {code.user_code}
        </p>
        <p className="text-xs text-muted-foreground">
          Didn't open? Go to{" "}
          <span className="font-mono selectable">{code.verification_uri_complete}</span>
        </p>
        <div>
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              setCode(null);
              void cancelDesktopSignIn();
            }}
          >
            Cancel
          </Button>
        </div>
      </div>
    );
  return (
    <div className={cn("flex flex-col gap-3 rounded-lg border bg-card p-4", className)}>
      <p className="text-sm text-muted-foreground">
        Sign in in your browser with your passkey. This computer stays signed in until you sign out
        or remove it from your devices.
      </p>
      <div>
        <Button onClick={() => void start()} disabled={busy}>
          {busy ? "Opening your browser…" : "Sign in with your browser"}
        </Button>
      </div>
    </div>
  );
}

// Devices ------------------------------------------------------------------------------------

function Devices() {
  const devices = useQuery(cloudQ.devices(), queryClient);
  return (
    <Section
      title="Your devices"
      description="Everything signed in to your account. Removing one signs it out at once and closes its connections."
    >
      {devices.isPending ? (
        <Loading />
      ) : devices.isError ? (
        <Failed error={devices.error} retry={() => void devices.refetch()} />
      ) : devices.data.length === 0 ? (
        <Empty title="No devices" />
      ) : (
        <ul aria-label="Devices" className="flex flex-col divide-y rounded-lg border bg-card">
          {devices.data.map((d) => (
            <DeviceRow key={d.id} device={d} />
          ))}
        </ul>
      )}
    </Section>
  );
}

function when(seconds: number | null): string {
  if (!seconds) return "never";
  const ago = Date.now() / 1000 - seconds;
  if (ago < 120) return "just now";
  if (ago < 3600) return `${Math.round(ago / 60)} minutes ago`;
  if (ago < 86_400) return `${Math.round(ago / 3600)} hours ago`;
  return new Date(seconds * 1000).toLocaleDateString();
}

function DeviceRow({ device: d }: { device: CloudDevice }) {
  const { confirm } = useConfirm();
  const Icon =
    d.kind === "desktop" ? Laptop : /iPhone|Android|phone/i.test(d.name) ? Smartphone : Monitor;
  const remove = async () => {
    const ok = await confirm({
      title: d.current ? "Sign out this device?" : `Remove ${d.name}?`,
      description: d.current
        ? "This device signs out of Raptr Cloud."
        : "It's signed out at once, and its open connections to your machines close.",
      confirm: d.current ? "Sign out" : "Remove",
    });
    if (!ok) return;
    try {
      await revokeDevice(d.id);
      toast.success(d.current ? "Signed out" : `Removed ${d.name}`);
    } catch (e) {
      toast.error("Couldn't remove it", message(e));
    }
  };
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <Icon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2 truncate font-medium">
          {d.name}
          {d.current && <Badge variant="secondary">This device</Badge>}
        </p>
        <p className="truncate text-xs text-muted-foreground">
          {d.kind === "desktop" ? "Desktop app" : "Browser"} · last used {when(d.last_used_at)}
        </p>
      </div>
      <Button
        size="xs"
        variant="outline"
        aria-label={`Remove ${d.name}`}
        onClick={() => void remove()}
      >
        {d.current ? "Sign out" : "Remove"}
      </Button>
    </li>
  );
}

// Which way, for a machine reachable both ways ------------------------------------------------

function PreferSetting() {
  const prefer = usePrefer();
  const choices: { id: Prefer; label: string; hint: string }[] = [
    { id: "ssh", label: "SSH", hint: "Direct, no relay. The usual choice." },
    { id: "cloud", label: "Raptr Cloud", hint: "Through Cloud even when SSH works." },
  ];
  return (
    <Section
      title="Machines you reach both ways"
      description="When a machine is added over SSH and linked to Raptr Cloud, Raptr shows it once and uses this way while it works, else the other."
    >
      <div className="grid gap-2 sm:grid-cols-2">
        {choices.map((c) => (
          <button
            key={c.id}
            type="button"
            aria-pressed={prefer === c.id}
            onClick={() => setPrefer(c.id)}
            className={cn(
              "rounded-lg border p-3 text-left text-sm transition-colors",
              prefer === c.id ? "border-brand bg-brand-wash" : "hover:bg-muted",
            )}
          >
            <span className="block font-medium">{c.label}</span>
            <span className="block text-xs text-muted-foreground">{c.hint}</span>
          </button>
        ))}
      </div>
    </Section>
  );
}

// The Cloud URL (self-hosting) ---------------------------------------------------------------

function CloudUrl() {
  const backend = useBackendKind();
  const url = useQuery(cloudQ.url(), queryClient).data ?? "";
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const value = draft ?? url;
  const valid = /^https?:\/\/[^\s/]+(\/[^\s]*)?$/.test(value.trim());
  const save = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    try {
      await setCloudUrl(value.trim().replace(/\/+$/, ""));
      setDraft(null);
      toast.success("Raptr Cloud's address changed");
    } catch (err) {
      toast.error("Couldn't change it", message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <details className="group rounded-lg border bg-card px-4 py-3">
      <summary className="cursor-pointer text-sm font-medium select-none">Advanced</summary>
      {backend?.canSetUrl ? (
        <form onSubmit={(e) => void save(e)} className="mt-3 flex flex-col gap-3">
          <Field
            label="Raptr Cloud's address"
            htmlFor="cloud-url"
            help="For running your own Raptr Cloud. Changing it signs you out of this one."
          >
            <Input
              id="cloud-url"
              value={value}
              onChange={(e) => setDraft(e.target.value)}
              placeholder="https://api.raptr.dev"
              autoCapitalize="off"
              autoCorrect="off"
              spellCheck={false}
              className="font-mono"
            />
          </Field>
          <div>
            <Button type="submit" size="sm" disabled={busy || !valid || value.trim() === url}>
              Save
            </Button>
          </div>
        </form>
      ) : (
        <p className="mt-3 text-sm text-muted-foreground">
          This app talks to <span className="font-mono selectable">{url}</span>. To use your own
          Raptr Cloud, build the web app for it (see "Running your own" in the docs).
        </p>
      )}
    </details>
  );
}

// Codes ------------------------------------------------------------------------------------

/** "Add a machine → With a code from Raptr Cloud", and the web app's /pair page. */
export function ClaimCodeForm({
  initialCode = "",
  onDone,
  footer,
}: {
  initialCode?: string;
  onDone: (machine: { id: string; name: string }) => void;
  footer?: (submit: ReactNode) => ReactNode;
}) {
  const [code, setCode] = useState(initialCode ? normalizeCode(initialCode) : "");
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const machine = await claimCode(normalizeCode(code), name.trim() || undefined);
      toast.success(`Added ${machine.name}`, "It's linked to your Raptr Cloud account.");
      onDone(machine);
    } catch (err) {
      const c = toCloudError(err);
      setError(
        c.code === "invalid_code"
          ? "That code is wrong or has expired. Check the machine for a fresh one."
          : c.code === "rate_limited"
            ? "Too many tries. Wait a few minutes, then try again."
            : message(err),
      );
    } finally {
      setBusy(false);
    }
  };
  const button = (
    <Button type="submit" disabled={busy || !looksLikeCode(code)}>
      {busy ? "Adding…" : "Add machine"}
    </Button>
  );
  return (
    <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-4">
      <Field
        label="Code"
        htmlFor="pair-code"
        help={
          <>
            On the machine, run <code>raptr link</code>, or use "Link to Raptr Cloud" in its Raptr
            app. It shows a code like ABCD-EFGH.
          </>
        }
      >
        <Input
          id="pair-code"
          autoFocus
          value={code}
          onChange={(e) => setCode(e.target.value.toUpperCase())}
          onBlur={() => setCode(normalizeCode(code))}
          placeholder="ABCD-EFGH"
          maxLength={11}
          autoCapitalize="characters"
          autoComplete="off"
          autoCorrect="off"
          spellCheck={false}
          className="font-mono tracking-[0.15em]"
        />
      </Field>
      <Field label="Name (optional)" htmlFor="pair-name">
        <Input
          id="pair-name"
          value={name}
          maxLength={100}
          onChange={(e) => setName(e.target.value)}
          placeholder="The machine's own name"
        />
      </Field>
      {error && (
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {error}
        </p>
      )}
      {footer ? footer(button) : <div>{button}</div>}
    </form>
  );
}

/**
 * The web app's /device page: approve a desktop's sign-in. The code is typed, never taken
 * from the link (a link someone sent you could carry their own desktop's code), and what's
 * asking (its name, when and where it started) is shown before Approve.
 */
export function DeviceApproval() {
  const [code, setCode] = useState("");
  const [pending, setPending] = useState<PendingSignIn | null>(null);
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<{ name: string; approved: boolean } | null>(null);
  const [error, setError] = useState("");
  const failed = (err: unknown) => {
    const c = toCloudError(err);
    setError(
      c.code === "invalid_code"
        ? "That code is wrong or has expired. Start signing in again in the app."
        : message(err),
    );
  };
  const look = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      setPending(await lookUpDevice(normalizeCode(code)));
    } catch (err) {
      failed(err);
    } finally {
      setBusy(false);
    }
  };
  const answer = async (deny: boolean) => {
    setBusy(true);
    setError("");
    try {
      setDone(await approveDevice(normalizeCode(code), deny));
    } catch (err) {
      failed(err);
    } finally {
      setBusy(false);
    }
  };
  if (done)
    return (
      <div role="status" className="rounded-lg border bg-card p-4 text-sm">
        {done.approved ? (
          <>
            <p className="font-medium">{done.name} is signed in.</p>
            <p className="mt-1 text-muted-foreground">You can go back to the Raptr app now.</p>
          </>
        ) : (
          <p className="font-medium">Declined. {done.name} isn't signed in.</p>
        )}
      </div>
    );
  if (pending)
    return (
      <div className="flex flex-col gap-4">
        <div className="rounded-lg border bg-card p-4 text-sm">
          <p className="font-medium">{pending.name} wants to sign in to your account</p>
          <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-muted-foreground">
            <dt>Code</dt>
            <dd className="font-mono text-foreground">{normalizeCode(code)}</dd>
            <dt>Started</dt>
            <dd>{new Date(pending.created_at * 1000).toLocaleString()}</dd>
            {(pending.location || pending.ip) && (
              <>
                <dt>From</dt>
                <dd>{[pending.location, pending.ip].filter(Boolean).join(" · ")}</dd>
              </>
            )}
          </dl>
          <p className="mt-3 text-xs text-muted-foreground">
            Approve only if this is your own computer and it shows this code right now. It gets full
            access to your machines.
          </p>
        </div>
        {error && (
          <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
            {error}
          </p>
        )}
        <div className="flex gap-2">
          <Button onClick={() => void answer(false)} disabled={busy}>
            Approve
          </Button>
          <Button variant="outline" onClick={() => void answer(true)} disabled={busy}>
            Decline
          </Button>
        </div>
      </div>
    );
  return (
    <form onSubmit={(e) => void look(e)} className="flex flex-col gap-4">
      <Field
        label="Code from the Raptr app"
        htmlFor="device-code"
        help="Type the code your Raptr app shows right now. Never one someone sent you."
      >
        <Input
          id="device-code"
          autoFocus
          value={code}
          onChange={(e) => setCode(e.target.value.toUpperCase())}
          onBlur={() => setCode(normalizeCode(code))}
          placeholder="ABCD-EFGH"
          maxLength={11}
          autoCapitalize="characters"
          autoComplete="off"
          spellCheck={false}
          className="font-mono tracking-[0.15em]"
        />
      </Field>
      {error && (
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {error}
        </p>
      )}
      <div>
        <Button type="submit" disabled={busy || !looksLikeCode(code)}>
          Continue
        </Button>
      </div>
    </form>
  );
}
