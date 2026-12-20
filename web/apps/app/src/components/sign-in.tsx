// Signing in to Raptr Cloud: the web sign-in card (an emailed link first, then GitHub,
// Google and Discord as this Cloud offers them, then a passkey) and the second step (a
// passkey, an authenticator code or a recovery code), and confirming it's you before a
// sensitive change. Small, for the web app's first screen; Settings → Sign-in & security
// is sign-in-methods.tsx, loaded with Settings.
import type { CloudMe, CloudProvider, CloudSecondStep } from "@raptr/protocol";
import { toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { ExternalLink, KeyRound, Loader2, Mail, MailCheck } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { ProviderIcon } from "@/components/brand-icons";
import { Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  cloudBackend,
  cloudQ,
  openCloudInBrowser,
  PROVIDER_LABEL,
  type Proof,
  secondStepOptions,
  sendSignInLink,
  signIn,
  startOAuth,
  verifySecondStep,
} from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { queryClient } from "@/lib/queries";

export const PROVIDERS: CloudProvider[] = ["github", "google", "discord"];
export const looksLikeEmail = (s: string) => /^\S+@\S+\.\S+$/.test(s.trim());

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

export function ErrorLine({ text }: { text: string }) {
  if (!text) return null;
  return (
    <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
      {text}
    </p>
  );
}

export function useMethods() {
  return useQuery(cloudQ.methods(), queryClient).data;
}

export function useBackendKind() {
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
      <div className="flex items-center gap-3 py-1 text-xs text-muted-foreground">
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
            className="h-11 w-full"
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
          className="h-11 w-full"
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
          className="h-11"
        />
      </Field>
      <ErrorLine text={error} />
      <Button type="submit" size="lg" className="h-11 w-full" disabled={busy}>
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
