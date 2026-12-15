// The web app's own pages (app.raptr.dev): its home (the account's machines, or signing
// in), the sign-in page (and where GitHub, Google, Discord and emailed links come back
// to, with the second step when 2FA is on), `/pair?code=` (a machine's pairing code, from its QR or link),
// `/device?code=` (approving a desktop app's sign-in) and `/invite/<token>` (joining
// someone's organisation). They work in the desktop app too, where /pair and /device are
// reached from Settings instead.
import { isUsable, type OrgRole, toCloudError } from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Link, Navigate, useNavigate, useParams, useSearch } from "@tanstack/react-router";
import { Cloud, Plus, Server, Users } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { ClaimCodeForm, DeviceApproval, SignIn } from "@/components/cloud";
import { Failed, Loading } from "@/components/empty";
import { connectionText, MachineDot, openAddMachine } from "@/components/machines";
import { ScreenHeader } from "@/components/page";
import { SecondStepForm, signInErrorText } from "@/components/sign-in-methods";
import { Button, buttonVariants } from "@/components/ui/button";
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
import { queryClient } from "@/lib/queries";
import { acceptInvite, previewInvite, ROLE_HELP, ROLE_LABEL } from "@/lib/teams";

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
    void navigate({ to: "/", search: { settings: "cloud" }, replace: true });
  }, [fromSettings, search.linked, search.error, navigate]);
  if (search.mfa && !me)
    return (
      <Page title="One more step">
        <p className="text-sm text-muted-foreground">
          Your account has two-factor authentication on. Finish signing in with your passkey or a
          code.
        </p>
        <SecondStepForm
          flowId={search.mfa}
          onDone={() => void navigate({ to: "/", replace: true })}
        />
      </Page>
    );
  if (search.done || fromSettings) return <Loading />;
  if (me) return <Navigate to="/" replace />;
  return (
    <Page title="Sign in to Raptr Cloud">
      <p className="text-sm text-muted-foreground">
        Your servers, from any browser or your phone. Machines connect out to Raptr Cloud, and
        everything between you and them is end-to-end encrypted.
      </p>
      {search.error && (
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {signInErrorText(search.error)}
        </p>
      )}
      <SignIn />
    </Page>
  );
}

/** `/signin/email`: an emailed link, to sign in or to confirm a new email address (its
 *  token was taken out of the address at startup). Opening it never uses it: mail
 *  scanners open links, and some run scripts. The page says what the link is for, and only
 *  the button posts the token. */
export function EmailLinkPage() {
  const [link] = useState(heldEmailLink);
  const navigate = useNavigate();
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
    openSignInLink(token).then(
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
      <Page title="Email link">
        <p role="alert" className="rounded-lg border bg-card p-4 text-sm">
          This link is incomplete or was opened already. Open it again from the email, or ask for a
          new one.
        </p>
      </Page>
    );
  const title = link.kind === "token" ? "Sign in to Raptr Cloud" : "Confirm your new email";
  if (state === "failed" || info.isError)
    return (
      <Page title={title}>
        <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
          {error || message(info.error)}
        </p>
        <Link to="/signin" className={cn(buttonVariants({ size: "sm" }), "self-start")}>
          Back to sign in
        </Link>
      </Page>
    );
  if (!info.data)
    return (
      <Page title={title}>
        <Loading />
      </Page>
    );
  const email = info.data.email;
  if (link.kind === "confirm")
    return (
      <Page title={title}>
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
      </Page>
    );
  return (
    <Page title={title}>
      <p className="text-sm">
        Sign in as <span className="font-medium">{email}</span>?
      </p>
      <Button className="self-start" disabled={state === "working"} onClick={signIn}>
        {state === "working" ? "Signing in…" : `Sign in as ${email}`}
      </Button>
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

/** `/invite/<token>`: who's inviting you, to which organisation and as what; then signing
 *  in (or making an account) and joining. */
export function InvitePage() {
  const { token } = useParams({ from: "/invite/$token" });
  const me = useCloudMe();
  const preview = useQuery(
    {
      queryKey: ["cloud", "invite", token],
      queryFn: () => previewInvite(token),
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
      <Page title={`Join ${done.name}`}>
        <div role="status" className="flex flex-col gap-2 rounded-lg border bg-card p-4 text-sm">
          <p className="font-medium">
            {done.already ? `You're already in ${done.name}.` : `You're in ${done.name}.`}
          </p>
          <p className="text-muted-foreground">
            {done.already
              ? "Nothing changed. Its machines are with yours."
              : `As ${ROLE_LABEL[done.role].toLowerCase()}. Its machines are with yours now.`}
          </p>
          <Link to="/" className={cn(buttonVariants({ size: "sm" }), "self-start")}>
            Go to your machines
          </Link>
        </div>
      </Page>
    );
  if (preview.isPending)
    return (
      <Page title="Join an organisation">
        <Loading />
      </Page>
    );
  if (preview.isError) {
    const c = toCloudError(preview.error);
    return (
      <Page title="Join an organisation">
        {c.code === "invalid_invite" || c.status === 404 ? (
          <p role="alert" className="rounded-lg border bg-card p-4 text-sm">
            {BAD_INVITE}
          </p>
        ) : (
          <Failed error={preview.error} retry={() => void preview.refetch()} />
        )}
      </Page>
    );
  }
  const { org, role, inviter } = preview.data;
  return (
    <Page title={`Join ${org.name}`}>
      <div className="flex flex-col gap-2 rounded-lg border bg-card p-4">
        <Users className="size-5 text-brand" aria-hidden="true" />
        <p className="font-medium">
          {inviter.name} invited you to {org.name}
        </p>
        <p className="text-sm text-muted-foreground">
          As {ROLE_LABEL[role].toLowerCase()}: {ROLE_HELP[role]}
        </p>
      </div>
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
          <p className="text-sm text-muted-foreground">Signed in as {me.user.name}.</p>
          <Button className="self-start" onClick={() => void join()} disabled={busy}>
            {busy ? "Joining…" : `Join ${org.name}`}
          </Button>
        </>
      )}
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
