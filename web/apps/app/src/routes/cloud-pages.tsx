// The web app's own pages (cloud.raptr.dev): its home (the account's machines, or signing
// in), the sign-in page (and where GitHub, Google, Discord and emailed links come back
// to, with the second step when 2FA is on), `/pair?code=` (a machine's pairing code, from its QR or link),
// `/device?code=` (approving a desktop app's sign-in) and `/invite#token=…` (joining
// someone's organisation). They work in the desktop app too, where /pair and /device are
// reached from Settings instead.
import { isUsable, type OrgRole, toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { Globe, Lock, Plus, Router, Server, Users } from "lucide-react";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";
import { Avatar } from "@/components/avatar";
import { ClaimCodeForm, DeviceApproval, SignIn } from "@/components/cloud";
import { Empty, Failed, Loading } from "@/components/empty";
import { Field } from "@/components/form";
import { Wordmark } from "@/components/logo";
import "@/components/auth.css";
import { connectionText, MachineDot, openAddMachine } from "@/components/machines";
import { ScreenHeader } from "@/components/page";
import { SecondStepForm, signInErrorText } from "@/components/sign-in";
import { Button, buttonVariants } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { toast } from "@/components/ui/toast";
import { usePerm } from "@/lib/caller";
import {
  cloudQ,
  confirmEmail,
  emailLinkInfo,
  finishRedirectSignIn,
  heldEmailLink,
  openSignInLink,
  PROVIDER_LABEL,
  useCloudMachines,
  useCloudMe,
} from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { isUp } from "@/lib/format";
import { MachineProvider, machineFor, useConnection } from "@/lib/machine";
import { SOURCE_URL } from "@/lib/mode";
import { queryClient } from "@/lib/queries";
import { acceptInvite, heldInvite, previewInvite, ROLE_HELP, ROLE_LABEL } from "@/lib/teams";

/** A narrow page with a title, for the account pages. */
function Page({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader title={title} />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full max-w-md flex-col gap-4 px-4 pt-6 pb-12 sm:px-6">
          {children}
        </div>
      </div>
    </div>
  );
}

/** What Raptr Cloud is, beside the sign-in form on wide screens. */
const CLOUD_POINTS: [typeof Globe, string, string][] = [
  [Globe, "Anywhere", "Open your servers from any browser, or install it on your phone."],
  [
    Lock,
    "End-to-end encrypted",
    "Cloud carries your console and files sealed; it can't read them.",
  ],
  [Router, "No ports to open", "Machines connect out to Cloud, so your router stays as it is."],
  [Users, "Bring your team", "Invite people with roles, and choose which servers they can reach."],
];

/** Glossy blocks drifting behind the sign-in screens: [left, top, size, turn, float]. */
const BLOCKS: [string, string, string, string, string][] = [
  ["-3rem", "12%", "11rem", "-12deg", "13s"],
  ["38%", "-4rem", "7rem", "18deg", "16s"],
  ["4%", "78%", "8rem", "14deg", "15s"],
  ["calc(100% - 7rem)", "8%", "9rem", "10deg", "14s"],
  ["calc(100% - 5rem)", "70%", "12rem", "-18deg", "17s"],
];

/** The sign-in screens' frame, in raptr.dev's look: a red glow from below and a few
 *  blocks drifting behind. Wide screens: what Cloud is on the left (the wordmark with
 *  "Cloud", one line, four facts) and the card on the right. Narrow screens: the wordmark
 *  over the card. The small print sits under the card either way. */
function AuthCard({
  title,
  lead,
  wideLead,
  children,
}: {
  title: string;
  lead?: ReactNode;
  /** Shown instead of `lead` beside the brand panel, which already says what Cloud is. */
  wideLead?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="auth grid h-full lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
      <div className="auth-glow" aria-hidden="true" />
      {BLOCKS.map(([left, top, size, turn, float]) => (
        <span
          key={left + top}
          aria-hidden="true"
          className="auth-block"
          style={{ left, top, "--s": size, "--r": turn, "--d": float } as CSSProperties}
        />
      ))}
      <aside
        aria-label="About Raptr Cloud"
        className="relative hidden flex-col justify-between p-10 lg:flex xl:p-16"
      >
        <a
          href="https://raptr.dev"
          className="relative w-fit rounded-sm"
          aria-label="Raptr Cloud, raptr.dev"
        >
          <Wordmark size="lg" label="Cloud" />
        </a>
        <div className="relative max-w-lg">
          <p className="auth-title text-4xl xl:text-5xl">
            Your servers,
            <br />
            <span className="text-brand">wherever you are.</span>
          </p>
          <ul className="mt-10 grid gap-px overflow-hidden rounded-xl border bg-border">
            {CLOUD_POINTS.map(([Icon, head, text]) => (
              <li key={head} className="flex gap-3.5 bg-background/90 px-4 py-3.5">
                <Icon className="mt-0.5 size-4 shrink-0 text-brand" aria-hidden="true" />
                <span className="flex flex-col gap-0.5">
                  <span className="text-sm font-semibold">{head}</span>
                  <span className="text-sm text-pretty text-muted-foreground">{text}</span>
                </span>
              </li>
            ))}
          </ul>
        </div>
        <p className="relative text-xs text-muted-foreground">
          Free in Raptr 0.1 ·{" "}
          <a href={SOURCE_URL} className="underline underline-offset-2 hover:text-foreground">
            Source code
          </a>{" "}
          ·{" "}
          <a
            href="https://raptr.dev/cloud/"
            className="underline underline-offset-2 hover:text-foreground"
          >
            How it works
          </a>
        </p>
      </aside>
      <div className="relative h-full overflow-y-auto">
        <div className="flex min-h-full flex-col items-center justify-center px-4 py-10 sm:py-16">
          <div className="flex w-full max-w-[26rem] flex-col gap-7">
            <div className="flex flex-col items-center gap-3 text-center">
              <div className="mb-4 lg:hidden">
                <Wordmark size="lg" label="Cloud" />
              </div>
              <h1 className="auth-title text-[1.75rem] lg:text-[2rem]">{title}</h1>
              {lead && (
                <p
                  className={cn(
                    "text-[0.9375rem] text-pretty text-muted-foreground",
                    wideLead && "lg:hidden",
                  )}
                >
                  {lead}
                </p>
              )}
              {wideLead && (
                <p className="hidden text-[0.9375rem] text-pretty text-muted-foreground lg:block">
                  {wideLead}
                </p>
              )}
            </div>
            <div className="auth-card flex flex-col gap-4 p-6 sm:p-7">{children}</div>
            <p className="text-center text-xs text-pretty text-muted-foreground">
              By continuing, you agree to Raptr Cloud's{" "}
              <a
                href="https://raptr.dev/legal/terms/"
                target="_blank"
                rel="noreferrer"
                className="underline underline-offset-2 hover:text-foreground"
              >
                Terms
              </a>{" "}
              and{" "}
              <a
                href="https://raptr.dev/legal/privacy/"
                target="_blank"
                rel="noreferrer"
                className="underline underline-offset-2 hover:text-foreground"
              >
                Privacy Policy
              </a>
              . Raptr is open source:{" "}
              <a
                href={SOURCE_URL}
                target="_blank"
                rel="noreferrer"
                className="underline underline-offset-2 hover:text-foreground"
              >
                source code
              </a>
              .
            </p>
          </div>
        </div>
      </div>
    </div>
  );
}

const SIGN_IN_LEAD =
  "Your servers from any browser or your phone, end-to-end encrypted. New here? Signing in makes your account.";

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
        <SignIn framed />
      </>
    );
  return children;
}

/** `/signin`: the sign-in screen, and where a provider sends the browser back: `?done=1`
 *  (signed in), `?mfa=<flow>` (the second step), `?linked=<provider>` (connected, from
 *  Settings) or `?error=<code>`. */
export function SignInPage() {
  const search = useSearch({ from: "/signin" });
  const navigate = useNavigate();
  const me = useCloudMe();
  const said = useRef(false);
  useEffect(() => {
    if (search.done) void finishRedirectSignIn().then(() => navigate({ to: "/", replace: true }));
  }, [search.done, navigate]);
  // Connecting a provider (or failing to) started in Settings: say so, and go back there.
  const fromSettings = Boolean(me && (search.linked || search.error));
  useEffect(() => {
    if (!fromSettings || said.current) return;
    said.current = true;
    const label = PROVIDER_LABEL[search.linked as keyof typeof PROVIDER_LABEL];
    if (search.linked) toast.success(`Connected ${label ?? search.linked}`);
    else toast.error("Couldn't connect it", signInErrorText(search.error ?? ""));
    void navigate({ to: "/", search: { settings: "security" }, replace: true });
  }, [fromSettings, search.linked, search.error, navigate]);
  if (search.mfa && !me)
    return (
      <AuthCard
        title="One more step"
        lead="Your account has two-factor authentication on. Finish signing in with your passkey or a code."
      >
        <SecondStepForm
          flowId={search.mfa}
          onDone={() => void navigate({ to: "/", replace: true })}
        />
      </AuthCard>
    );
  if (search.done || fromSettings)
    return (
      <div className="grid h-full place-items-center">
        <Loading label="Signing you in" />
      </div>
    );
  if (me) return <Navigate to="/" replace />;
  return (
    <AuthCard
      title="Sign in to Raptr Cloud"
      lead={SIGN_IN_LEAD}
      wideLead="New here? Signing in makes your account."
    >
      {search.error && (
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {signInErrorText(search.error)}
        </p>
      )}
      <SignIn />
    </AuthCard>
  );
}

/** `/signin/email`: an emailed link, to sign in or to confirm a new email address (its
 *  token was taken out of the address at startup). Opening it never uses it: mail
 *  scanners open links, and some run scripts. The page says what the link is for, and only
 *  the button posts the token. */
export function EmailLinkPage() {
  const [link] = useState(heldEmailLink);
  const navigate = useNavigate();
  const [name, setName] = useState("");
  const [state, setState] = useState<"ready" | "working" | "confirmed" | "failed">("ready");
  const [error, setError] = useState("");
  const token = link?.token;
  // Asked once, and kept out of ["cloud"]: signing in refreshes those, and the link is used
  // up by then.
  const info = useQuery(
    {
      queryKey: ["email-link", token],
      queryFn: () => emailLinkInfo(token as string),
      enabled: Boolean(token),
      retry: false,
      staleTime: Number.POSITIVE_INFINITY,
    },
    queryClient,
  );
  const fail = (e: unknown) => {
    setState("failed");
    setError(message(e));
  };
  const signIn = () => {
    if (!token) return;
    setState("working");
    openSignInLink(token, name.trim() || undefined).then(
      (r) =>
        navigate(
          r ? { to: "/signin", search: { mfa: r.mfa }, replace: true } : { to: "/", replace: true },
        ),
      fail,
    );
  };
  const confirm = () => {
    if (!token) return;
    setState("working");
    confirmEmail(token).then(() => setState("confirmed"), fail);
  };
  if (!link)
    return (
      <AuthCard title="This link doesn't work">
        <p role="alert" className="text-sm text-pretty">
          It's incomplete or was opened already. Open it again from the email, or ask for a new one.
        </p>
        <Link to="/signin" className={cn(buttonVariants({ size: "lg" }), "w-full")}>
          Back to sign in
        </Link>
      </AuthCard>
    );
  const title = link.kind === "token" ? "Sign in to Raptr Cloud" : "Confirm your new email";
  if (state === "failed" || info.isError)
    return (
      <AuthCard title={title}>
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {error || message(info.error)}
        </p>
        <Link to="/signin" className={cn(buttonVariants({ size: "lg" }), "w-full")}>
          Back to sign in
        </Link>
      </AuthCard>
    );
  if (!info.data)
    return (
      <AuthCard title={title}>
        <Loading />
      </AuthCard>
    );
  const email = info.data.email;
  if (link.kind === "confirm")
    return (
      <AuthCard title={title}>
        {state === "confirmed" ? (
          <div role="status" className="flex flex-col gap-2 rounded-lg border bg-card p-4 text-sm">
            <p className="font-medium">Your email is confirmed.</p>
            <p className="text-muted-foreground">
              Sign-in links go to {email} now, and it gets you back in if you lose your passkeys.
            </p>
            <Link to="/" className={cn(buttonVariants({ size: "sm" }), "self-start")}>
              Go to your machines
            </Link>
          </div>
        ) : (
          <SignedIn why="Sign in to the account this email is for, then confirm it.">
            <p className="text-sm">
              Make <span className="font-medium">{email}</span> the email for your Raptr Cloud
              account?
            </p>
            <Button className="self-start" disabled={state === "working"} onClick={confirm}>
              {state === "working" ? "Confirming…" : "Confirm new email"}
            </Button>
          </SignedIn>
        )}
      </AuthCard>
    );
  const fresh = Boolean(info.data.new_account);
  return (
    <AuthCard
      title={fresh ? "Make your Raptr Cloud account" : title}
      lead={
        fresh ? (
          <>
            For <span className="font-medium text-foreground">{email}</span>.
          </>
        ) : undefined
      }
    >
      {fresh ? (
        <Field
          label="What should people call you?"
          htmlFor="signup-name"
          help="Shown to people you share machines with. You can change it later."
        >
          <Input
            id="signup-name"
            value={name}
            maxLength={60}
            autoComplete="name"
            placeholder={info.data.name ?? email.split("@")[0]}
            onChange={(e) => setName(e.target.value)}
            className="h-10"
          />
        </Field>
      ) : (
        <p className="text-sm">
          Sign in as <span className="font-medium">{email}</span>?
        </p>
      )}
      <Button size="lg" className="w-full" disabled={state === "working"} onClick={signIn}>
        {state === "working"
          ? fresh
            ? "Making your account…"
            : "Signing in…"
          : fresh
            ? "Make my account"
            : `Sign in as ${email}`}
      </Button>
    </AuthCard>
  );
}

export function PairPage() {
  const { code } = useSearch({ from: "/pair" });
  const navigate = useNavigate();
  return (
    <Page title="Add a machine">
      <SignedIn why="Sign in to add this machine to your account.">
        <p className="text-sm text-pretty text-muted-foreground">
          The machine joins your Raptr Cloud account, and you can open its servers from here. Only
          use a code your own machine is showing right now.
        </p>
        <ClaimCodeForm initialCode={code} onDone={() => void navigate({ to: "/" })} />
      </SignedIn>
    </Page>
  );
}

export function DevicePage() {
  return (
    <Page title="Sign in the Raptr app">
      <SignedIn why="Sign in here first, then approve the app.">
        <DeviceApproval />
      </SignedIn>
    </Page>
  );
}

/** Why an invite link doesn't work, in words. */
const BAD_INVITE =
  "This invite link doesn't work any more: it was used, revoked, or it's over 7 days old. Ask whoever sent it for a new one.";

/** `/invite#token=<token>` (or, from before, `/invite/<token>`): who's inviting you, to
 *  which organisation and as what; then signing in (or making an account) and joining. */
export function InvitePage() {
  const params = useParams({ strict: false }) as { token?: string };
  const token = params.token ?? heldInvite() ?? "";
  const me = useCloudMe();
  const preview = useQuery(
    {
      queryKey: ["cloud", "invite", token],
      queryFn: () => previewInvite(token),
      enabled: token !== "",
      retry: false,
      staleTime: Number.POSITIVE_INFINITY,
    },
    queryClient,
  );
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState<{ name: string; role: OrgRole; already?: boolean } | null>(null);
  const [error, setError] = useState("");
  const join = async () => {
    setBusy(true);
    setError("");
    try {
      const r = await acceptInvite(token);
      setDone({ name: r.org.name, role: r.role });
    } catch (e) {
      const c = toCloudError(e);
      if (c.code === "already_member" && preview.data)
        setDone({ name: preview.data.org.name, role: preview.data.role, already: true });
      else setError(c.code === "invalid_invite" ? BAD_INVITE : message(e));
    } finally {
      setBusy(false);
    }
  };
  if (done)
    return (
      <AuthCard title={`Join ${done.name}`}>
        <div role="status" className="flex flex-col gap-1 text-sm">
          <p className="font-medium">
            {done.already ? `You're already in ${done.name}.` : `You're in ${done.name}.`}
          </p>
          <p className="text-muted-foreground">
            {done.already
              ? "Nothing changed. Its machines are with yours."
              : `As ${ROLE_LABEL[done.role].toLowerCase()}. Its machines are with yours now.`}
          </p>
        </div>
        <Link to="/" className={cn(buttonVariants({ size: "lg" }), "w-full")}>
          Go to your machines
        </Link>
      </AuthCard>
    );
  if (!token)
    return (
      <AuthCard title="Join an organisation">
        <p role="alert" className="text-sm text-pretty">
          {BAD_INVITE}
        </p>
      </AuthCard>
    );
  if (preview.isPending)
    return (
      <AuthCard title="Join an organisation">
        <Loading />
      </AuthCard>
    );
  if (preview.isError) {
    const c = toCloudError(preview.error);
    return (
      <AuthCard title="Join an organisation">
        {c.code === "invalid_invite" || c.status === 404 ? (
          <p role="alert" className="text-sm text-pretty">
            {BAD_INVITE}
          </p>
        ) : (
          <Failed error={preview.error} retry={() => void preview.refetch()} />
        )}
      </AuthCard>
    );
  }
  const { org, role, inviter } = preview.data;
  return (
    <AuthCard title={`Join ${org.name}`}>
      <div className="flex items-start gap-3">
        <Avatar id={`inviter:${org.id}`} name={inviter.name} url={inviter.avatar_url} />
        <div className="min-w-0">
          <p className="font-medium text-pretty">
            {inviter.name} invited you to {org.name}
          </p>
          <p className="text-sm text-pretty text-muted-foreground">
            As {ROLE_LABEL[role].toLowerCase()}: {ROLE_HELP[role]}
          </p>
        </div>
      </div>
      <div className="h-px bg-border" />
      {me === undefined ? (
        <Loading />
      ) : me === null ? (
        <>
          <p className="text-sm text-muted-foreground">
            Sign in to Raptr Cloud, or make an account with your email, to join.
          </p>
          <SignIn />
        </>
      ) : (
        <>
          {error && (
            <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
              {error}
            </p>
          )}
          <div className="flex items-center gap-2 text-sm text-muted-foreground">
            <Avatar id={me.user.id} name={me.user.name} url={me.user.avatar_url} size="xs" />
            Signed in as {me.user.name}.
          </div>
          <Button size="lg" className="w-full" onClick={() => void join()} disabled={busy}>
            {busy ? "Joining…" : `Join ${org.name}`}
          </Button>
        </>
      )}
    </AuthCard>
  );
}

/** Signing in: the web app's home signed out, and any other screen once the session ends
 *  (the address stays, so signing in again goes back to it). */
export function SignInScreen() {
  return (
    <AuthCard
      title="Sign in to Raptr Cloud"
      lead={SIGN_IN_LEAD}
      wideLead="New here? Signing in makes your account."
    >
      <SignIn />
    </AuthCard>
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
  if (me === null) return <SignInScreen />;
  return (
    <div className="flex h-full flex-col">
      <ScreenHeader
        title="Machines"
        actions={
          list.length > 0 && (
            <Button onClick={() => openAddMachine("code")}>
              <Plus data-icon="inline-start" /> Add a machine
            </Button>
          )
        }
      >
        {list.length === 0
          ? "Link a machine to run its servers from here."
          : `${list.length === 1 ? "1 machine" : `${list.length} machines`} on Raptr Cloud`}
      </ScreenHeader>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="flex w-full flex-col gap-4 px-4 pt-6 pb-12 sm:px-6">
          {list.length === 0 ? (
            <Empty
              icon={Server}
              title="No machines yet"
              action={
                <Button onClick={() => openAddMachine("code")}>
                  <Plus data-icon="inline-start" /> Add a machine
                </Button>
              }
            >
              On a computer running Raptr, use "Link this computer" in Settings → Machines, or run{" "}
              <code>raptr link</code> on a server. Then add it here with the code it shows.
            </Empty>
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
      <MachineProvider id={id}>
        <NewServerLink id={id} />
      </MachineProvider>
    </li>
  );
}

/** "New server" there, for those who may add one (owners and admins). */
function NewServerLink({ id }: { id: string }) {
  if (!usePerm()("admin")) return null;
  return (
    <Link
      to="/new"
      search={{ machine: id }}
      className={cn(buttonVariants({ variant: "outline", size: "sm" }), "self-start")}
    >
      <Plus data-icon="inline-start" /> New server
    </Link>
  );
}
