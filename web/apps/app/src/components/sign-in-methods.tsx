// Signing in to an email-based Raptr Cloud account, and keeping it safe: the web sign-in
// card (an emailed link first, then GitHub, Google and Discord as this Cloud offers them,
// then a passkey), the second step (a passkey, an authenticator code or a recovery code),
// and Settings → Sign-in & security: the email, connected providers and two-factor
// authentication (passkeys, the authenticator app, recovery codes).
import type { CloudMe, CloudProvider, CloudSecondStep } from "@raptr/protocol";
import { toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  Copy,
  Download,
  ExternalLink,
  KeyRound,
  Loader2,
  Mail,
  MailCheck,
  ShieldCheck,
} from "lucide-react";
import { type FormEvent, type ReactNode, useEffect, useState } from "react";
import { encode } from "uqr";
import { ProviderIcon } from "@/components/brand-icons";
import { Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Section } from "@/components/page";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import {
  addPasskey,
  changeEmail,
  cloudBackend,
  cloudQ,
  disableTotp,
  disconnectProvider,
  enableTotp,
  openCloudInBrowser,
  PROVIDER_LABEL,
  type Proof,
  removePasskey,
  renewRecoveryCodes,
  secondStepOptions,
  sendSignInLink,
  setUpTotp,
  signIn,
  startOAuth,
  verifySecondStep,
} from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { queryClient } from "@/lib/queries";
import { saveText } from "@/lib/save";

const PROVIDERS: CloudProvider[] = ["github", "google", "discord"];
const looksLikeEmail = (s: string) => /^\S+@\S+\.\S+$/.test(s.trim());

/** What an `?error=` from a provider sign-in, or an API error code, means, in words. */
export function signInErrorText(code: string): string {
  switch (code) {
    case "cancelled":
      return "Signing in was cancelled.";
    case "expired":
    case "wrong_browser":
      return "That sign-in took too long, or finished in a different browser from the one it started in. Try again.";
    case "provider_failed":
      return "The provider didn't let Raptr Cloud sign you in. Try again in a moment.";
    case "email_unverified":
      return "Your account there has no verified email, and a Raptr Cloud account is its email. Verify it there, or continue with email here.";
    case "identity_in_use":
      return "That account is connected to another Raptr Cloud account already.";
    case "already_linked":
      return "Another account there is connected already. Disconnect it first.";
    case "email_in_use":
      return "That email is another Raptr Cloud account's.";
    case "email_not_configured":
      return "This Raptr Cloud can't send email yet. Its owner needs to set up a sender.";
    case "email_unavailable":
      return "We can't send email right now. Try again soon, or use another sign-in method.";
    case "rate_limited":
      return "Too many tries. Wait a little and try again.";
    case "not_enabled":
      return "That way of signing in isn't set up on this Raptr Cloud.";
    default:
      return "Signing in didn't work. Try again.";
  }
}

const wrongCodeText =
  "That code isn't right, or it was used already. Check your authenticator app (and its clock) and try again.";

/** An API error in words, for these screens. */
export function failure(err: unknown): string {
  const c = toCloudError(err);
  if (c.code === "wrong_code") return wrongCodeText;
  if (c.code === "webauthn_failed") return "That passkey didn't check out. Try again.";
  if (
    [
      "email_unverified",
      "email_in_use",
      "email_not_configured",
      "email_unavailable",
      "rate_limited",
      "not_enabled",
    ].includes(c.code)
  )
    return signInErrorText(c.code);
  return message(err);
}

function ErrorLine({ text }: { text: string }) {
  if (!text) return null;
  return (
    <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
      {text}
    </p>
  );
}

function useMethods() {
  return useQuery(cloudQ.methods(), queryClient).data;
}

function useBackendKind() {
  return useQuery(
    {
      queryKey: ["cloud", "backend"],
      queryFn: async () => (await cloudBackend).kind,
      staleTime: Number.POSITIVE_INFINITY,
    },
    queryClient,
  ).data;
}

// The web sign-in card ---------------------------------------------------------------------

/** Signing in on the web: an emailed link (which makes the account the first time), then
 *  the providers this Cloud offers, then a passkey on its own. */
export function WebSignIn({ className }: { className?: string }) {
  const q = useQuery(cloudQ.methods(), queryClient);
  const methods = q.data;
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState("");
  const providers = PROVIDERS.filter((p) => methods?.[p]);
  const run = async (what: string, work: () => Promise<void>) => {
    setBusy(what);
    setError("");
    try {
      await work();
    } catch (err) {
      const c = toCloudError(err);
      if (c.code !== "cancelled") setError(c.code === "network" ? c.message : failure(err));
    } finally {
      setBusy(null);
    }
  };
  // Whole, or not yet: buttons moving under a pointer is how a click lands on the wrong one.
  if (q.isPending) return <Loading />;
  return (
    <div className={cn("flex flex-col gap-4", className)}>
      {(!methods || methods.email) && <EmailLinkForm />}
      <ErrorLine text={error} />
      <div className="flex items-center gap-3 text-xs text-muted-foreground">
        <span className="h-px flex-1 bg-border" />
        or
        <span className="h-px flex-1 bg-border" />
      </div>
      <div className="flex flex-col gap-2">
        {providers.map((p) => (
          <Button
            key={p}
            size="lg"
            variant="outline"
            className="w-full"
            disabled={busy !== null}
            onClick={() => void run(p, () => startOAuth(p, "login"))}
          >
            {busy === p ? (
              <Loader2 className="animate-spin" aria-hidden="true" />
            ) : (
              <ProviderIcon provider={p} />
            )}
            Continue with {PROVIDER_LABEL[p]}
          </Button>
        ))}
        <Button
          size="lg"
          variant="outline"
          className="w-full"
          disabled={busy !== null}
          onClick={() => void run("passkey", signIn)}
        >
          {busy === "passkey" ? (
            <Loader2 className="animate-spin" aria-hidden="true" />
          ) : (
            <KeyRound aria-hidden="true" />
          )}
          {busy === "passkey" ? "Waiting for your passkey…" : "Sign in with a passkey"}
        </Button>
      </div>
    </div>
  );
}

function EmailLinkForm() {
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState<string | null>(null);
  const [error, setError] = useState("");
  if (sent)
    return (
      <div role="status" className="flex flex-col items-center gap-2 py-2 text-center text-sm">
        <span className="grid size-10 place-items-center rounded-full bg-brand-wash text-brand">
          <MailCheck className="size-5" aria-hidden="true" />
        </span>
        <p className="font-medium">Check your email</p>
        <p className="text-pretty text-muted-foreground">
          We sent a link to <span className="font-medium text-foreground">{sent}</span>. It works
          once, for 15 minutes. The first time, it makes your account.
        </p>
        <p className="text-xs text-pretty text-muted-foreground">
          Didn't get it? Check spam, wait a minute and try again, or contact{" "}
          <a className="underline underline-offset-2" href="mailto:support@raptr.dev">
            support@raptr.dev
          </a>
          .
        </p>
        <Button variant="ghost" size="sm" onClick={() => setSent(null)}>
          Use another address
        </Button>
      </div>
    );
  const send = async (e: FormEvent) => {
    e.preventDefault();
    if (!looksLikeEmail(email)) {
      setError("Enter your email address, like you@example.com.");
      return;
    }
    setBusy(true);
    setError("");
    try {
      await sendSignInLink(email.trim());
      setSent(email.trim());
    } catch (err) {
      setError(failure(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={(e) => void send(e)} className="flex flex-col gap-3">
      <Field
        label="Email"
        htmlFor="signin-email"
        help="We email you a link to sign in. No password needed."
      >
        <Input
          id="signin-email"
          type="email"
          value={email}
          maxLength={254}
          onChange={(e) => setEmail(e.target.value)}
          autoComplete="email"
          placeholder="you@example.com"
          className="h-10"
        />
      </Field>
      <ErrorLine text={error} />
      <Button type="submit" size="lg" className="w-full" disabled={busy}>
        {busy ? (
          <Loader2 className="animate-spin" aria-hidden="true" />
        ) : (
          <Mail aria-hidden="true" />
        )}
        {busy ? "Sending…" : "Continue with email"}
      </Button>
    </form>
  );
}

// The second step ---------------------------------------------------------------------------

/** The second step of an email-link or provider sign-in: the account's passkey, a code from
 *  its authenticator app, or a recovery code, showing only what the account has. */
export function SecondStepForm({ flowId, onDone }: { flowId: string; onDone: () => void }) {
  const [step, setStep] = useState<CloudSecondStep | null>(null);
  const [recovery, setRecovery] = useState(false);
  const [code, setCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [expired, setExpired] = useState(false);
  useEffect(() => {
    secondStepOptions(flowId).then(
      (s) => {
        setStep(s);
        setRecovery(!s.totp && s.recovery && !s.passkey);
      },
      (err) => {
        setExpired(true);
        setError(failure(err));
      },
    );
  }, [flowId]);
  const go = async (with_: { code: string } | { passkeyOptions: unknown }) => {
    setBusy(true);
    setError("");
    try {
      await verifySecondStep(flowId, with_);
      onDone();
    } catch (err) {
      const c = toCloudError(err);
      if (c.code === "cancelled") return;
      if (c.code === "mfa_expired") {
        setExpired(true);
        setError("This sign-in expired or had too many wrong tries. Start signing in again.");
      } else setError(failure(err));
    } finally {
      setBusy(false);
    }
  };
  if (!step && !expired) return <Loading />;
  if (!step) return <ErrorLine text={error} />;
  const valid = recovery
    ? code.replace(/[\s-]/g, "").length === 12
    : /^\d{6}$/.test(code.replace(/\s/g, ""));
  const codes = step.totp || step.recovery;
  return (
    <div className="flex flex-col gap-4 rounded-lg border bg-card p-4">
      {step.passkey && (
        <Button
          disabled={busy || expired}
          onClick={() => void go({ passkeyOptions: step.options })}
        >
          <KeyRound data-icon="inline-start" /> Use your passkey
        </Button>
      )}
      {codes && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void go({ code: code.trim() });
          }}
          className={cn("flex flex-col gap-3", step.passkey && "border-t pt-4")}
        >
          {recovery ? (
            <Field
              label="Recovery code"
              htmlFor="mfa-code"
              help="One of the codes you saved when you turned on two-factor authentication. Each works once."
            >
              <Input
                id="mfa-code"
                value={code}
                maxLength={20}
                onChange={(e) => setCode(e.target.value)}
                autoComplete="off"
                autoCapitalize="off"
                spellCheck={false}
                placeholder="xxxx-xxxx-xxxx"
                className="font-mono"
              />
            </Field>
          ) : (
            <Field label="Code from your authenticator app" htmlFor="mfa-code">
              <Input
                id="mfa-code"
                value={code}
                maxLength={7}
                inputMode="numeric"
                onChange={(e) => setCode(e.target.value)}
                autoComplete="one-time-code"
                placeholder="123456"
                className="font-mono tracking-[0.08em]"
              />
            </Field>
          )}
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="submit"
              variant={step.passkey ? "outline" : "default"}
              disabled={busy || !valid || expired}
            >
              {busy ? "Checking…" : "Sign in"}
            </Button>
            {step.totp && step.recovery && (
              <Button
                type="button"
                variant="ghost"
                onClick={() => {
                  setRecovery(!recovery);
                  setCode("");
                  setError("");
                }}
              >
                {recovery ? "Enter a code from your app" : "Use a recovery code"}
              </Button>
            )}
          </div>
        </form>
      )}
      <ErrorLine text={error} />
    </div>
  );
}

// Confirming it's you -----------------------------------------------------------------------

/** A fresh check before a sensitive change: the account's passkey, or a code from its
 *  authenticator app or a recovery code. */
export function ConfirmItsYou({
  me,
  action,
  busy,
  error,
  onProof,
  onCancel,
}: {
  me: CloudMe;
  action: string;
  busy: boolean;
  error: string;
  onProof: (proof: Proof) => void;
  onCancel: () => void;
}) {
  const [code, setCode] = useState("");
  const kind = useBackendKind();
  // The desktop app's window can't show a passkey prompt for Cloud: codes only there.
  const passkey = me.passkeys.length > 0 && kind !== "desktop";
  const codes = me.totp || me.recovery_codes_left > 0;
  // A passkey alone, on the desktop: nothing here can confirm it, so the browser does it.
  const browserOnly = !passkey && !codes && me.passkeys.length > 0;
  return (
    <div className="flex flex-col gap-3 rounded-md border p-3">
      <p className="text-sm">Confirm it's you to {action}.</p>
      {passkey && (
        <Button size="sm" className="self-start" disabled={busy} onClick={() => onProof("passkey")}>
          <KeyRound data-icon="inline-start" /> Use your passkey
        </Button>
      )}
      {codes && (
        <form
          onSubmit={(e) => {
            e.preventDefault();
            onProof({ code: code.trim() });
          }}
          className="flex flex-col gap-2"
        >
          <Field
            label={
              me.totp ? "Code from your authenticator app, or a recovery code" : "Recovery code"
            }
            htmlFor="confirm-code"
          >
            <Input
              id="confirm-code"
              value={code}
              maxLength={20}
              autoComplete="one-time-code"
              onChange={(e) => setCode(e.target.value)}
              className="font-mono"
            />
          </Field>
          <div className="flex gap-2">
            <Button type="submit" size="sm" variant="outline" disabled={busy || !code.trim()}>
              Confirm
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={onCancel}>
              Cancel
            </Button>
          </div>
        </form>
      )}
      {browserOnly && (
        <p className="text-sm text-muted-foreground">
          Your passkey works in your browser, not in this app. Do this from Raptr Cloud in your
          browser, or set up an authenticator app there to confirm here next time.
        </p>
      )}
      {!codes && (
        <div className="flex gap-2">
          {browserOnly && (
            <Button size="sm" variant="outline" onClick={() => void openCloudInBrowser()}>
              <ExternalLink data-icon="inline-start" /> Open in your browser
            </Button>
          )}
          <Button size="sm" variant="ghost" className="self-start" onClick={onCancel}>
            Cancel
          </Button>
        </div>
      )}
      <ErrorLine text={error} />
    </div>
  );
}

// Settings → Sign-in & security: the account's email ------------------------------------------

/** Changing the account's email: a link to the new address, which changes it once opened
 *  (and tells the old one). With 2FA on, a fresh check first. */
export function ChangeEmail({ me }: { me: CloudMe }) {
  const methods = useMethods();
  const [open, setOpen] = useState(false);
  const [email, setEmail] = useState("");
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState<string | null>(null);
  const [error, setError] = useState("");
  if (methods && !methods.email) return null;
  const send = async (proof?: Proof) => {
    setBusy(true);
    setError("");
    try {
      await changeEmail(email.trim(), proof);
      setSent(email.trim());
      setOpen(false);
      setConfirming(false);
    } catch (err) {
      const c = toCloudError(err);
      if (c.code !== "cancelled") setError(failure(err));
    } finally {
      setBusy(false);
    }
  };
  if (sent && !open)
    return (
      <p role="status" className="text-xs text-muted-foreground">
        We sent a link to {sent}. Your email changes when you open it in a browser signed in here.
      </p>
    );
  if (!open)
    return (
      <Button size="sm" variant="outline" className="self-start" onClick={() => setOpen(true)}>
        Change email
      </Button>
    );
  if (confirming)
    return (
      <ConfirmItsYou
        me={me}
        action={`change your email to ${email.trim()}`}
        busy={busy}
        error={error}
        onProof={(proof) => void send(proof)}
        onCancel={() => setConfirming(false)}
      />
    );
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (me.two_factor) setConfirming(true);
        else void send();
      }}
      className="flex flex-col gap-3"
    >
      <Field
        label="New email"
        htmlFor="account-email"
        help="We send a link there. Your email changes once you open it, and we tell the old address."
      >
        <Input
          id="account-email"
          type="email"
          value={email}
          maxLength={254}
          onChange={(e) => setEmail(e.target.value)}
          autoComplete="email"
        />
      </Field>
      <ErrorLine text={error} />
      <div className="flex gap-2">
        <Button type="submit" size="sm" disabled={busy || !looksLikeEmail(email)}>
          Send the link
        </Button>
        <Button type="button" size="sm" variant="ghost" onClick={() => setOpen(false)}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

// Settings → Sign-in & security: connected providers ------------------------------------------

function when(seconds: number | null): string {
  if (!seconds) return "never";
  return new Date(seconds * 1000).toLocaleDateString();
}

/** GitHub, Google and Discord accounts that sign in to this one. Hidden when this Cloud
 *  offers none and none is connected. */
export function SignInProviders({ me }: { me: CloudMe }) {
  const methods = useMethods();
  const kind = useBackendKind();
  const [busy, setBusy] = useState(false);
  // With 2FA on, connecting and disconnecting take a fresh check first.
  const [pending, setPending] = useState<{
    provider: CloudProvider;
    connect: boolean;
  } | null>(null);
  const [error, setError] = useState("");
  const providers = PROVIDERS.filter(
    (p) => methods?.[p] || me.identities.some((i) => i.provider === p),
  );
  if (providers.length === 0) return null;
  const run = async (work: () => Promise<unknown>, done: string, failed: string) => {
    setBusy(true);
    try {
      await work();
      if (done) toast.success(done);
    } catch (e) {
      toast.error(failed, failure(e));
    } finally {
      setBusy(false);
    }
  };
  const connect = (p: CloudProvider, proof?: Proof) =>
    run(() => startOAuth(p, "link", proof), "", "Couldn't start connecting");
  const disconnect = (p: CloudProvider, proof?: Proof) =>
    run(
      () => disconnectProvider(p, proof),
      `Disconnected ${PROVIDER_LABEL[p]}`,
      "Couldn't disconnect it",
    );
  const ask = (provider: CloudProvider, isConnect: boolean) => {
    if (!me.two_factor) void (isConnect ? connect(provider) : disconnect(provider));
    else {
      setError("");
      setPending({ provider, connect: isConnect });
    }
  };
  const proved = async (proof: Proof) => {
    const p = pending;
    if (!p) return;
    setBusy(true);
    setError("");
    try {
      if (p.connect) await startOAuth(p.provider, "link", proof);
      else {
        await disconnectProvider(p.provider, proof);
        toast.success(`Disconnected ${PROVIDER_LABEL[p.provider]}`);
      }
      setPending(null);
    } catch (e) {
      if (toCloudError(e).code !== "cancelled") setError(failure(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Section
      title="Connected accounts"
      description="Sign in with these too. Your email always works; with two-factor authentication on, each asks for it as well."
    >
      {pending && (
        <ConfirmItsYou
          me={me}
          action={`${pending.connect ? "connect" : "disconnect"} ${PROVIDER_LABEL[pending.provider]}`}
          busy={busy}
          error={error}
          onProof={(proof) => void proved(proof)}
          onCancel={() => {
            setPending(null);
            setError("");
          }}
        />
      )}
      <ul
        aria-label="Connected accounts"
        className="flex flex-col divide-y rounded-lg border bg-card"
      >
        {providers.map((p) => {
          const linked = me.identities.find((i) => i.provider === p);
          return (
            <li key={p} className="flex items-center gap-3 px-4 py-3">
              <ProviderIcon provider={p} />
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium">{PROVIDER_LABEL[p]}</p>
                <p className="truncate text-xs text-muted-foreground">
                  {linked
                    ? `Connected${linked.email ? ` · ${linked.email}` : ""}`
                    : "Not connected"}
                </p>
              </div>
              {linked ? (
                <Button
                  size="xs"
                  variant="outline"
                  aria-label={`Disconnect ${PROVIDER_LABEL[p]}`}
                  disabled={busy}
                  onClick={() => ask(p, false)}
                >
                  Disconnect
                </Button>
              ) : kind === "desktop" ? (
                // Connecting finishes in the browser that started it: the web app there.
                <Button
                  size="xs"
                  variant="outline"
                  aria-label={`Connect ${PROVIDER_LABEL[p]} in your browser`}
                  onClick={() => void openCloudInBrowser()}
                >
                  <ExternalLink data-icon="inline-start" /> Connect in browser
                </Button>
              ) : (
                <Button
                  size="xs"
                  variant="outline"
                  aria-label={`Connect ${PROVIDER_LABEL[p]}`}
                  disabled={busy}
                  onClick={() => ask(p, true)}
                >
                  Connect
                </Button>
              )}
            </li>
          );
        })}
      </ul>
    </Section>
  );
}

// Settings → Sign-in & security: passkeys, the authenticator app, recovery codes --------------

/** A QR code as SVG squares, dark on light whatever the theme (scanners want contrast). */
function QrCode({ text, label }: { text: string; label: string }) {
  const qr = encode(text, { ecc: "M", border: 2 });
  let path = "";
  qr.data.forEach((row, y) => {
    row.forEach((on, x) => {
      if (on) path += `M${x} ${y}h1v1h-1z`;
    });
  });
  return (
    <svg
      role="img"
      aria-label={label}
      viewBox={`0 0 ${qr.size} ${qr.size}`}
      className="size-44 shrink-0 rounded-md bg-white"
      shapeRendering="crispEdges"
    >
      <path d={path} fill="#000" />
    </svg>
  );
}

function RecoveryCodes({ codes, onDone }: { codes: string[]; onDone: () => void }) {
  const text = `Raptr Cloud recovery codes (each works once)\n\n${codes.join("\n")}\n`;
  const download = async () => {
    try {
      const where = await saveText("raptr-recovery-codes.txt", text);
      if (where !== false) toast.success("Recovery codes saved", where ?? undefined);
    } catch (e) {
      toast.error("Couldn't save them", message(e));
    }
  };
  return (
    <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <p className="text-sm font-medium">Save your recovery codes</p>
      <p className="text-sm text-muted-foreground">
        If you can't use your passkey or authenticator app, each code finishes a sign-in once
        instead. Keep them somewhere safe, like a password manager. This is the only time they're
        shown.
      </p>
      <ul
        aria-label="Recovery codes"
        className="grid grid-cols-2 gap-x-6 gap-y-1 rounded-md bg-muted px-3 py-2 font-mono text-sm selectable"
      >
        {codes.map((c) => (
          <li key={c}>{c}</li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="outline"
          onClick={() => void copyText(codes.join("\n"), "Recovery codes copied")}
        >
          <Copy data-icon="inline-start" /> Copy
        </Button>
        <Button size="sm" variant="outline" onClick={() => void download()}>
          <Download data-icon="inline-start" /> Download
        </Button>
        <Button size="sm" onClick={onDone}>
          I saved them
        </Button>
      </div>
    </div>
  );
}

/** Something asking for a fresh check before it happens: with 2FA on, every change to the
 *  ways in takes one, with a factor the account already has. */
type Pending =
  | { kind: "passkey"; id: string; name: string; last: boolean }
  | { kind: "add" }
  | { kind: "totp-setup" }
  | { kind: "totp-off" }
  | { kind: "renew" };

function pendingAction(p: Pending): string {
  switch (p.kind) {
    case "passkey":
      return p.last ? "turn off two-factor authentication" : `remove ${p.name}`;
    case "add":
      return "add a passkey";
    case "totp-setup":
      return "set up an authenticator app";
    case "totp-off":
      return "turn off the authenticator app";
    case "renew":
      return "make new recovery codes";
  }
}

/** Passkeys, the authenticator app and recovery codes. Either factor turns 2FA on: email
 *  and provider sign-ins then finish with one. */
export function Security({ me }: { me: CloudMe }) {
  const kind = useBackendKind();
  const [codes, setCodes] = useState<string[] | null>(null);
  const [setup, setSetup] = useState<{ secret: string; uri: string } | null>(null);
  const [code, setCode] = useState("");
  const [pending, setPending] = useState<Pending | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // Adding a passkey needs this browser (the desktop app's window can't make one for Cloud).
  const inBrowser = kind !== "desktop";
  const attempt = async (work: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await work();
    } catch (err) {
      const c = toCloudError(err);
      if (c.code !== "cancelled") setError(failure(err));
    } finally {
      setBusy(false);
    }
  };
  const add = async (proof?: Proof) => {
    const first = await addPasskey(proof);
    toast.success("Passkey added");
    if (first) setCodes(first);
  };
  const startTotp = async (proof?: Proof) => {
    setSetup(await setUpTotp(proof));
    setCode("");
  };
  // A passkey means 2FA is on, so removing any takes a fresh check.
  const remove = (id: string, name: string) =>
    setPending({ kind: "passkey", id, name, last: me.passkeys.length === 1 && !me.totp });
  const proved = (proof: Proof) =>
    void attempt(async () => {
      const p = pending;
      if (!p) return;
      if (p.kind === "passkey") {
        await removePasskey(p.id, proof);
        toast.success(
          `Removed ${p.name}`,
          p.last ? "Two-factor authentication is off." : undefined,
        );
      } else if (p.kind === "add") await add(proof);
      else if (p.kind === "totp-setup") await startTotp(proof);
      else if (p.kind === "totp-off") {
        await disableTotp(proof);
        toast.success("The authenticator app is off");
      } else setCodes(await renewRecoveryCodes(proof));
      setPending(null);
    });
  const turnOn = (e: FormEvent) => {
    e.preventDefault();
    void attempt(async () => {
      const first = await enableTotp(code.replace(/\s/g, ""));
      setSetup(null);
      setCode("");
      toast.success("The authenticator app is on");
      if (first) setCodes(first);
    });
  };
  let body: ReactNode;
  if (codes) body = <RecoveryCodes codes={codes} onDone={() => setCodes(null)} />;
  else if (pending)
    body = (
      <ConfirmItsYou
        me={me}
        action={pendingAction(pending)}
        busy={busy}
        error={error}
        onProof={proved}
        onCancel={() => {
          setPending(null);
          setError("");
        }}
      />
    );
  else if (setup)
    body = (
      <form onSubmit={turnOn} className="flex flex-col gap-4 rounded-lg border bg-card p-4">
        <p className="text-sm">
          Scan this with your authenticator app (1Password, Google Authenticator, Authy, your
          password manager), or type the key in.
        </p>
        <div className="flex flex-wrap items-center gap-4">
          <QrCode text={setup.uri} label="QR code for your authenticator app" />
          <div className="flex min-w-0 flex-col gap-2">
            <p className="text-xs text-muted-foreground">Setup key</p>
            <p className="font-mono text-sm break-all selectable">{setup.secret}</p>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="self-start"
              onClick={() => void copyText(setup.secret, "Setup key copied")}
            >
              <Copy data-icon="inline-start" /> Copy key
            </Button>
          </div>
        </div>
        <Field label="Code from the app" htmlFor="totp-code">
          <Input
            id="totp-code"
            value={code}
            maxLength={7}
            inputMode="numeric"
            autoComplete="one-time-code"
            onChange={(e) => setCode(e.target.value)}
            placeholder="123456"
            className="font-mono tracking-[0.08em]"
          />
        </Field>
        <ErrorLine text={error} />
        <div className="flex gap-2">
          <Button type="submit" disabled={busy || !/^\d{6}$/.test(code.replace(/\s/g, ""))}>
            Turn on
          </Button>
          <Button type="button" variant="ghost" onClick={() => setSetup(null)}>
            Cancel
          </Button>
        </div>
      </form>
    );
  else
    body = (
      <>
        <ul aria-label="Security" className="flex flex-col divide-y rounded-lg border bg-card">
          {me.passkeys.map((k) => (
            <li key={k.id} className="flex items-center gap-3 px-4 py-3">
              <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium">{k.name}</p>
                <p className="truncate text-xs text-muted-foreground">
                  Passkey · added {when(k.created_at)} · last used {when(k.last_used_at)}
                </p>
              </div>
              <Button
                size="xs"
                variant="outline"
                aria-label={`Remove ${k.name}`}
                disabled={busy}
                onClick={() => remove(k.id, k.name)}
              >
                Remove
              </Button>
            </li>
          ))}
          <li className="flex items-center gap-3 px-4 py-3">
            <ShieldCheck className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium">Authenticator app</p>
              <p className="truncate text-xs text-muted-foreground">
                {me.totp ? "On" : "Not set up"}
              </p>
            </div>
            {me.totp ? (
              <Button
                size="xs"
                variant="outline"
                disabled={busy}
                onClick={() => setPending({ kind: "totp-off" })}
              >
                Turn off
              </Button>
            ) : (
              <Button
                size="xs"
                variant="outline"
                disabled={busy}
                onClick={() =>
                  me.two_factor ? setPending({ kind: "totp-setup" }) : void attempt(startTotp)
                }
              >
                Set up
              </Button>
            )}
          </li>
          {me.two_factor && (
            <li className="flex items-center gap-3 px-4 py-3">
              <Copy className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
              <div className="min-w-0 flex-1">
                <p className="truncate font-medium">Recovery codes</p>
                <p className="truncate text-xs text-muted-foreground">
                  {me.recovery_codes_left === 1 ? "1 left" : `${me.recovery_codes_left} left`}
                </p>
              </div>
              <Button
                size="xs"
                variant="outline"
                disabled={busy}
                onClick={() => setPending({ kind: "renew" })}
              >
                New codes
              </Button>
            </li>
          )}
        </ul>
        <ErrorLine text={error} />
        {inBrowser ? (
          <div>
            <Button
              size="sm"
              variant="outline"
              disabled={busy}
              onClick={() => (me.two_factor ? setPending({ kind: "add" }) : void attempt(add))}
            >
              <KeyRound data-icon="inline-start" /> Add a passkey
            </Button>
          </div>
        ) : (
          <div className="flex flex-col items-start gap-2">
            <p className="text-xs text-muted-foreground">
              A passkey lives in your browser or password manager, so you add it from Raptr Cloud in
              your browser. This app confirms changes with your authenticator app or a recovery
              code.
            </p>
            <Button size="sm" variant="outline" onClick={() => void openCloudInBrowser()}>
              <ExternalLink data-icon="inline-start" /> Add a passkey in your browser
            </Button>
          </div>
        )}
      </>
    );
  return (
    <Section
      title="Two-factor authentication"
      description={
        me.two_factor
          ? "On. Signing in with an email link, GitHub, Google or Discord finishes with your passkey or authenticator app. A passkey also signs in on its own."
          : "Off. Add a passkey or an authenticator app to turn it on: signing in with an email link, GitHub, Google or Discord then finishes with one of them."
      }
    >
      {body}
    </Section>
  );
}
