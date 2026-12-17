// Settings → Teams (decision 0005): sharing machines with friends or staff, one page per
// part. Overview (what teams are for, each organisation, making one), Members (with their
// roles, changed in place), Invites (links, by email or copied), Roles and access (what
// each role can do, and extra access per machine, server or group), API tokens (service
// accounts for scripts and AI tools) and the Audit log. What a role can't do isn't offered.
import {
  type CloudApiTokenCreated,
  type CloudAuditEntry,
  type CloudGrant,
  type CloudInvite,
  type CloudMember,
  type CloudOrg,
  type CloudServiceAccount,
  FINE_PERMISSIONS,
  type GrantTarget,
  type OrgRole,
  ROLE_PERMS,
} from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import {
  ChevronRight,
  Copy,
  Download,
  KeyRound,
  Mail,
  MailCheck,
  Plus,
  Server,
  ShieldCheck,
  Trash2,
  UserPlus,
  Users,
} from "lucide-react";
import { type FormEvent, type ReactNode, useState } from "react";
import { Avatar } from "@/components/avatar";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { CheckRow, Field, Select } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
import { Button, buttonVariants } from "@/components/ui/button";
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
import { useCloudMachines, useCloudMe } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { machineFor } from "@/lib/machine";
import { queryClient } from "@/lib/queries";
import { saveText } from "@/lib/save";
import { openSettings } from "@/lib/settings-modal";
import {
  auditFile,
  chooseOrg,
  createApiToken,
  createInvite,
  createOrg,
  createServiceAccount,
  deleteOrg,
  deleteServiceAccount,
  PERM_LABEL,
  putGrants,
  ROLE_FOR,
  ROLE_HELP,
  ROLE_LABEL,
  ROLES,
  removeMember,
  renameOrg,
  revokeApiToken,
  revokeInvite,
  roleName,
  runs,
  setRole,
  teamQ,
  transferMachine,
  useCurrentOrg,
  usesTeams,
} from "@/lib/teams";

function when(seconds: number | null): string {
  if (!seconds) return "never";
  return new Date(seconds * 1000).toLocaleDateString();
}

function Alert({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="rounded-md bg-danger/10 px-3 py-2 text-sm text-danger-text">
      {children}
    </p>
  );
}

/** A role's permissions, in words. */
export function permsText(perms: readonly string[]): string {
  if (perms.includes("*")) return "Everything";
  if (!perms.length) return "Nothing yet: only what's granted";
  return perms.map((p) => PERM_LABEL[p] ?? p).join(", ");
}

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;

// The organisation the pages are about --------------------------------------------------

/** The organisations, and the one the team pages show (with a picker when there are
 *  several). `children` gets the chosen one. */
function WithOrg({
  children,
  admin = false,
}: {
  children: (org: CloudOrg, orgs: CloudOrg[]) => ReactNode;
  /** Only for owners and admins: others see why not. */
  admin?: boolean;
}) {
  const orgs = useQuery(teamQ.orgs(), queryClient);
  const org = useCurrentOrg(orgs.data);
  if (orgs.isPending) return <Loading />;
  if (orgs.isError) return <Failed error={orgs.error} retry={() => void orgs.refetch()} />;
  if (!org) return <NoTeamYet />;
  return (
    <>
      <OrgPicker orgs={orgs.data} current={org} />
      {admin && !runs(org.role) ? (
        <Empty icon={ShieldCheck} title="For owners and admins">
          You're {ROLE_LABEL[org.role].toLowerCase()} in {org.name}. Its owners and admins manage
          this.
        </Empty>
      ) : (
        children(org, orgs.data)
      )}
    </>
  );
}

function orgLabel(o: CloudOrg): string {
  return o.personal ? `${o.name} (personal)` : o.name;
}

export function OrgPicker({ orgs, current }: { orgs: CloudOrg[]; current: CloudOrg }) {
  if (orgs.length < 2) return null;
  return (
    <div className="flex flex-wrap items-center gap-2 rounded-lg border bg-card px-3 py-2">
      <label htmlFor="team-org" className="text-sm text-muted-foreground">
        Organisation
      </label>
      <Select
        id="team-org"
        value={current.id}
        onChange={(e) => chooseOrg(e.target.value)}
        className="w-auto min-w-40 flex-1 sm:max-w-72"
      >
        {orgs.map((o) => (
          <option key={o.id} value={o.id}>
            {orgLabel(o)}
          </option>
        ))}
      </Select>
      <span className="text-xs text-muted-foreground max-sm:w-full">
        You're {roleName(current.role).toLowerCase()} here
      </span>
    </div>
  );
}

// Overview --------------------------------------------------------------------------------

/** What teams are for, before there's one: two ways to start. */
function NoTeamYet() {
  const orgs = useQuery(teamQ.orgs(), queryClient).data;
  const personal = orgs?.find((o) => o.personal);
  const [making, setMaking] = useState(false);
  const [inviting, setInviting] = useState(false);
  return (
    <div className="flex flex-col gap-5 rounded-lg border bg-card p-5 sm:p-6">
      <div className="flex items-start gap-3">
        <span className="grid size-10 shrink-0 place-items-center rounded-full bg-brand-wash text-brand">
          <Users className="size-5" aria-hidden="true" />
        </span>
        <div className="flex flex-col gap-1">
          <h2 className="font-medium text-balance">Run your servers with friends or staff</h2>
          <p className="text-sm text-pretty text-muted-foreground">
            Invite people to your machines. Everyone signs in with their own account, and their role
            says what they can do. Take access away at any time.
          </p>
        </div>
      </div>
      <ul className="grid gap-2 text-sm sm:grid-cols-3">
        {(["operator", "viewer", "guest"] as const).map((r) => (
          <li key={r} className="rounded-lg bg-muted/60 px-3 py-2.5">
            <p className="font-medium">{ROLE_FOR[r]}</p>
            <p className="text-xs text-muted-foreground">
              {roleName(r)}: {ROLE_HELP[r]}
            </p>
          </li>
        ))}
      </ul>
      <div className="flex flex-wrap gap-2">
        {personal && (
          <Button onClick={() => setInviting(true)}>
            <UserPlus data-icon="inline-start" /> Invite someone
          </Button>
        )}
        <Button variant="outline" onClick={() => setMaking(true)}>
          <Users data-icon="inline-start" /> Create an organisation
        </Button>
      </div>
      <p className="text-xs text-muted-foreground">
        An organisation keeps a group's machines and people together, like "SMP staff" or your
        network. Inviting someone to yours works too.
      </p>
      <NewOrgDialog open={making} onClose={() => setMaking(false)} />
      {inviting && personal && <InviteDialog org={personal} onClose={() => setInviting(false)} />}
    </div>
  );
}

/** Settings → Teams → Overview. */
export function TeamOverview() {
  const orgs = useQuery(teamQ.orgs(), queryClient);
  const [making, setMaking] = useState(false);
  if (orgs.isPending) return <Loading />;
  if (orgs.isError) return <Failed error={orgs.error} retry={() => void orgs.refetch()} />;
  if (!usesTeams(orgs.data)) return <NoTeamYet />;
  return (
    <Section
      title="Organisations"
      description="People you share machines with. Everyone signs in with their own account; their role says what they can do."
      actions={
        <Button size="sm" variant="outline" onClick={() => setMaking(true)}>
          <Plus data-icon="inline-start" /> New organisation
        </Button>
      }
    >
      <ul aria-label="Organisations" className="flex flex-col gap-3">
        {orgs.data.map((o) => (
          <OrgCard key={o.id} org={o} />
        ))}
      </ul>
      <NewOrgDialog open={making} onClose={() => setMaking(false)} />
    </Section>
  );
}

function OrgCard({ org }: { org: CloudOrg }) {
  const { confirm, prompt } = useConfirm();
  const admin = runs(org.role);
  const [inviting, setInviting] = useState(false);
  const go = (section: string) => {
    chooseOrg(org.id);
    openSettings(section);
  };
  const rename = async () => {
    const name = (
      await prompt({
        title: "Rename organisation",
        label: "Name",
        initial: org.name,
        confirm: "Rename",
        maxLength: 100,
      })
    )?.trim();
    if (!name || name === org.name) return;
    try {
      await renameOrg(org.id, name);
    } catch (e) {
      toast.error("Couldn't rename it", message(e));
    }
  };
  const remove = async () => {
    const ok = await confirm({
      title: `Delete ${org.name}?`,
      description: "Everyone in it loses access. Move or unlink its machines first.",
      confirm: "Delete",
      destructive: true,
      typeToConfirm: org.name,
    });
    if (!ok) return;
    try {
      await deleteOrg(org.id);
      toast.success(`Deleted ${org.name}`);
    } catch (e) {
      toast.error("Couldn't delete it", message(e));
    }
  };
  const stat = (n: number, label: string, section: string) => (
    <button
      type="button"
      onClick={() => go(section)}
      className="flex flex-col items-start rounded-md px-2 py-1 text-left transition-colors hover:bg-muted"
    >
      <span className="text-base font-semibold tabular-nums">{n}</span>
      <span className="text-xs text-muted-foreground">{label}</span>
    </button>
  );
  return (
    <li aria-label={org.name} className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <div className="flex flex-wrap items-start gap-2">
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 font-medium">
            <span className="truncate">{org.name}</span>
            {org.personal && <Badge variant="secondary">Personal</Badge>}
          </p>
          <p className="text-xs text-muted-foreground">
            You're {ROLE_LABEL[org.role].toLowerCase()}
          </p>
        </div>
        {admin && (
          <Button size="sm" onClick={() => setInviting(true)}>
            <UserPlus data-icon="inline-start" /> Invite
          </Button>
        )}
        {admin && (
          <Button size="sm" variant="outline" onClick={() => void rename()}>
            Rename
          </Button>
        )}
        {org.role === "owner" && !org.personal && (
          <Button size="sm" variant="outline" onClick={() => void remove()}>
            Delete
          </Button>
        )}
      </div>
      <div className="-mx-2 flex flex-wrap gap-1">
        {stat(org.members, org.members === 1 ? "member" : "members", "members")}
        {stat(org.machines, org.machines === 1 ? "machine" : "machines", "access")}
        {admin &&
          stat(org.invites, org.invites === 1 ? "invite waiting" : "invites waiting", "invites")}
      </div>
      {inviting && <InviteDialog org={org} onClose={() => setInviting(false)} />}
    </li>
  );
}

function NewOrgDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const [name, setName] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const org = await createOrg(name.trim());
      toast.success(`Made ${org.name}`, "Invite people next.");
      setName("");
      chooseOrg(org.id);
      onClose();
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>New organisation</DialogTitle>
            <DialogDescription>
              Like "SMP staff" or your network's name. You're its owner; move machines into it and
              invite people.
            </DialogDescription>
          </DialogHeader>
          <Field label="Name" htmlFor="org-name">
            <Input
              id="org-name"
              autoFocus
              value={name}
              maxLength={100}
              onChange={(e) => setName(e.target.value)}
            />
          </Field>
          {error && <Alert>{error}</Alert>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !name.trim()}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

// Members ----------------------------------------------------------------------------------

/** Settings → Teams → Members. */
export function TeamMembers() {
  const [inviting, setInviting] = useState<CloudOrg | null>(null);
  return (
    <WithOrg>
      {(org) => (
        <>
          <Section
            title="Members"
            description={
              runs(org.role)
                ? "Change someone's role here; it applies within a few seconds."
                : `Who's in ${org.name}.`
            }
            actions={
              runs(org.role) && (
                <Button size="sm" onClick={() => setInviting(org)}>
                  <UserPlus data-icon="inline-start" /> Invite
                </Button>
              )
            }
          >
            <MemberList org={org} />
            <RoleGuide />
          </Section>
          {runs(org.role) && (
            <Section title="Waiting to join" description="Invite links nobody has used yet.">
              <InviteList org={org} onInvite={() => setInviting(org)} />
            </Section>
          )}
          {inviting && <InviteDialog org={inviting} onClose={() => setInviting(null)} />}
        </>
      )}
    </WithOrg>
  );
}

function MemberList({ org }: { org: CloudOrg }) {
  const members = useQuery(teamQ.members(org.id), queryClient);
  if (members.isPending) return <Loading />;
  if (members.isError) return <Failed error={members.error} retry={() => void members.refetch()} />;
  return (
    <ul aria-label="Members" className="flex flex-col divide-y rounded-lg border bg-card">
      {members.data.map((m) => (
        <MemberRow key={m.user_id} org={org} member={m} />
      ))}
    </ul>
  );
}

/** What each role can do, folded away under the list. */
function RoleGuide() {
  return (
    <details className="group rounded-lg border px-4 py-2.5 text-sm">
      <summary className="flex cursor-pointer list-none items-center gap-1.5 font-medium select-none [&::-webkit-details-marker]:hidden">
        <ChevronRight className="size-3.5 text-muted-foreground transition-transform duration-150 group-open:rotate-90" />
        What each role can do
      </summary>
      <dl className="mt-2 grid gap-x-4 gap-y-1.5 pb-1 sm:grid-cols-[8rem_1fr]">
        {ROLES.map((r) => (
          <div key={r} className="contents">
            <dt className="font-medium">{roleName(r)}</dt>
            <dd className="text-muted-foreground max-sm:mb-1.5">{ROLE_HELP[r]}</dd>
          </div>
        ))}
      </dl>
    </details>
  );
}

function MemberRow({ org, member: m }: { org: CloudOrg; member: CloudMember }) {
  const { confirm } = useConfirm();
  const owner = org.role === "owner";
  // Admins manage everyone but owners, and can't make owners.
  const mayChange = !m.you && (owner || (org.role === "admin" && m.role !== "owner"));
  const roles = owner && !org.personal ? ROLES : ROLES.filter((r) => r !== "owner");
  const change = async (role: OrgRole) => {
    try {
      await setRole(org.id, m.user_id, role);
      toast.success(`${m.name} is now ${ROLE_LABEL[role].toLowerCase()}`);
    } catch (e) {
      toast.error("Couldn't change the role", message(e));
    }
  };
  const remove = async () => {
    const ok = await confirm(
      m.you
        ? {
            title: `Leave ${org.name}?`,
            description: "Its machines disappear from your list at once.",
            confirm: "Leave",
          }
        : {
            title: `Remove ${m.name}?`,
            description: `${m.name} loses access to ${org.name}'s machines at once. You can invite them again later.`,
            confirm: "Remove",
            destructive: true,
          },
    );
    if (!ok) return;
    try {
      await removeMember(org.id, m.user_id);
      toast.success(m.you ? `You left ${org.name}` : `Removed ${m.name}`);
    } catch (e) {
      toast.error(m.you ? "Couldn't leave" : "Couldn't remove them", message(e));
    }
  };
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-2 px-3 py-2.5">
      <Avatar id={m.user_id} name={m.name} url={m.avatar_url} />
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2 text-sm font-medium">
          <span className="truncate">{m.name}</span>
          {m.you && <Badge variant="secondary">You</Badge>}
        </p>
        <p className="truncate text-xs text-muted-foreground">
          {m.email ? `${m.email} · ` : ""}joined {when(m.created_at)}
        </p>
      </div>
      <div className="flex items-center gap-2 max-sm:w-full max-sm:pl-12">
        {mayChange ? (
          <Select
            aria-label={`Role for ${m.name}`}
            value={m.role}
            onChange={(e) => void change(e.target.value as OrgRole)}
            className="h-7 w-auto text-xs max-sm:flex-1"
          >
            {roles.map((r) => (
              <option key={r} value={r}>
                {roleName(r)}
              </option>
            ))}
          </Select>
        ) : (
          <span className="text-xs text-muted-foreground max-sm:flex-1">{ROLE_LABEL[m.role]}</span>
        )}
        {(mayChange || (m.you && !org.personal)) && (
          <Button
            size="xs"
            variant="outline"
            aria-label={m.you ? `Leave ${org.name}` : `Remove ${m.name}`}
            onClick={() => void remove()}
          >
            {m.you ? "Leave" : "Remove"}
          </Button>
        )}
      </div>
    </li>
  );
}

// Invites ----------------------------------------------------------------------------------

/** Settings → Teams → Invites. */
export function TeamInvites() {
  const [inviting, setInviting] = useState<CloudOrg | null>(null);
  return (
    <WithOrg admin>
      {(org) => (
        <Section
          title="Invites"
          description="Each link works once, for 7 days. Revoke one and it stops working at once."
          actions={
            <Button size="sm" onClick={() => setInviting(org)}>
              <UserPlus data-icon="inline-start" /> Invite someone
            </Button>
          }
        >
          <InviteList org={org} onInvite={() => setInviting(org)} />
          {inviting && <InviteDialog org={inviting} onClose={() => setInviting(null)} />}
        </Section>
      )}
    </WithOrg>
  );
}

function InviteList({ org, onInvite }: { org: CloudOrg; onInvite: () => void }) {
  const invites = useQuery(teamQ.invites(org.id), queryClient);
  const revoke = async (i: CloudInvite) => {
    try {
      await revokeInvite(org.id, i.id);
      toast.success("Invite revoked", "Its link doesn't work any more.");
    } catch (e) {
      toast.error("Couldn't revoke it", message(e));
    }
  };
  if (invites.isPending) return <Loading />;
  if (invites.isError) return <Failed error={invites.error} retry={() => void invites.refetch()} />;
  if (!invites.data.length)
    return (
      <Empty
        icon={Mail}
        title="No invites waiting"
        action={
          <Button size="sm" variant="outline" onClick={onInvite}>
            <UserPlus data-icon="inline-start" /> Invite someone
          </Button>
        }
      >
        Make a link, then send it by email or in a chat. They sign in, or make an account, to join.
      </Empty>
    );
  return (
    <ul aria-label="Invites" className="flex flex-col divide-y rounded-lg border bg-card">
      {invites.data.map((i) => (
        <li key={i.id} className="flex items-center gap-3 px-3 py-2.5">
          <Avatar
            id={`invite:${i.id}`}
            name={i.created_by_name ?? "?"}
            url={i.created_by_avatar_url}
            size="sm"
          />
          <div className="min-w-0 flex-1">
            <p className="text-sm font-medium">{ROLE_LABEL[i.role]}</p>
            <p className="truncate text-xs text-muted-foreground">
              From {i.created_by_name ?? "someone who has left"} · expires {when(i.expires_at)}
              {i.grants.length
                ? ` · ${plural(i.grants.length, "extra access", "extra access")}`
                : ""}
            </p>
          </div>
          <Button size="xs" variant="outline" onClick={() => void revoke(i)}>
            Revoke
          </Button>
        </li>
      ))}
    </ul>
  );
}

/** Making an invite link: a role (each explained), optionally one server's access, and
 *  who it's for, to email it to them. */
function InviteDialog({ org, onClose }: { org: CloudOrg; onClose: () => void }) {
  const me = useCloudMe();
  const [role, setRoleChoice] = useState<OrgRole>("operator");
  const [extra, setExtra] = useState<Grant | null>(null);
  const [email, setEmail] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [url, setUrl] = useState<string | null>(null);
  const [emailed, setEmailed] = useState(false);
  const roles = org.role === "owner" && !org.personal ? ROLES : ROLES.filter((r) => r !== "owner");
  const machines = useOrgMachines(org.id);
  const to = email.trim();
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const grants =
        extra?.machine && extra.permissions.length
          ? [{ machine_id: extra.machine, target: extra.target, permissions: extra.permissions }]
          : [];
      const r = await createInvite(org.id, role, grants, to || undefined);
      setEmailed(Boolean(r.emailed));
      setUrl(r.url);
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  const mail = url
    ? `mailto:${encodeURIComponent(email.trim())}?subject=${encodeURIComponent(
        `Join ${org.name} on Raptr`,
      )}&body=${encodeURIComponent(
        `${me?.user.name ?? "I"} invited you to ${org.name} on Raptr, as ${ROLE_LABEL[role].toLowerCase()}.\n\nJoin with this link (it works once, for 7 days):\n${url}\n`,
      )}`
    : "";
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Invite someone to {org.name}</DialogTitle>
          <DialogDescription>
            They get a link that works once, for 7 days. They sign in, or make an account with their
            email.
          </DialogDescription>
        </DialogHeader>
        {url ? (
          <div className="flex flex-col gap-4">
            <Field label="Invite link" htmlFor="invite-url">
              <div className="flex gap-2">
                <Input id="invite-url" readOnly value={url} className="font-mono text-xs" />
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => void copyText(url, "Invite link copied")}
                >
                  <Copy data-icon="inline-start" /> Copy
                </Button>
              </div>
            </Field>
            {emailed ? (
              <p
                role="status"
                className="flex items-center gap-2 rounded-md bg-ok-wash px-3 py-2 text-sm"
              >
                <MailCheck className="size-4 shrink-0 text-ok" aria-hidden="true" />
                <span>
                  Emailed to <span className="font-medium">{to}</span>. You can share the link too.
                </span>
              </p>
            ) : (
              <>
                {to && (
                  <p className="text-sm text-muted-foreground">
                    Raptr Cloud couldn't email it, so send it yourself.
                  </p>
                )}
                <a href={mail} className={cn(buttonVariants({ variant: "outline" }), "self-start")}>
                  <Mail data-icon="inline-start" />
                  {to ? `Email it to ${to}` : "Send it from your email"}
                </a>
              </>
            )}
            <p className="text-xs text-muted-foreground">
              Anyone with the link can join as {ROLE_LABEL[role].toLowerCase()}, so send it only to
              them.
            </p>
            <DialogFooter>
              <Button onClick={onClose}>Done</Button>
            </DialogFooter>
          </div>
        ) : (
          <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-4">
            <fieldset className="flex flex-col gap-2">
              <legend className="mb-1.5 text-sm font-medium">Role</legend>
              {roles.map((r) => (
                <label
                  key={r}
                  className={cn(
                    "flex cursor-pointer items-start gap-3 rounded-lg border px-3 py-2 text-sm transition-colors has-focus-visible:ring-2 has-focus-visible:ring-ring",
                    role === r ? "border-brand bg-brand-wash" : "hover:bg-muted",
                  )}
                >
                  <input
                    type="radio"
                    name="invite-role"
                    value={r}
                    checked={role === r}
                    onChange={() => setRoleChoice(r)}
                    className="mt-1 accent-[var(--raptr-accent)]"
                  />
                  <span className="min-w-0">
                    <span className="block font-medium">
                      {roleName(r)}{" "}
                      <span className="font-normal text-muted-foreground">· {ROLE_FOR[r]}</span>
                    </span>
                    <span className="block text-xs text-muted-foreground">{ROLE_HELP[r]}</span>
                  </span>
                </label>
              ))}
            </fieldset>
            {role !== "owner" &&
              role !== "admin" &&
              machines.map((m) => <NativeNote key={m.id} machine={m.id} name={m.name} />)}
            {machines.length > 0 &&
              (extra ? (
                <GrantRow
                  grant={extra}
                  machines={machines}
                  onChange={setExtra}
                  onRemove={() => setExtra(null)}
                />
              ) : (
                <div>
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    onClick={() =>
                      setExtra({
                        machine: machines[0]?.id ?? "",
                        target: "machine",
                        permissions: [...LEVELS.watch],
                      })
                    }
                  >
                    <Plus data-icon="inline-start" /> Extra access on one server (optional)
                  </Button>
                </div>
              ))}
            <Field
              label="Their email (optional)"
              htmlFor="invite-email"
              help="Raptr Cloud emails them the link. Or leave it empty and share the link yourself."
            >
              <Input
                id="invite-email"
                type="email"
                value={email}
                maxLength={254}
                onChange={(e) => setEmail(e.target.value)}
                autoComplete="off"
                placeholder="friend@example.com"
              />
            </Field>
            {error && <Alert>{error}</Alert>}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={busy}>
                {busy ? "Making the link…" : to ? "Send invite" : "Create link"}
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

// Roles and access ------------------------------------------------------------------------

interface Grant {
  machine: string;
  target: GrantTarget;
  permissions: string[];
}

/** Ready-made levels for a grant; anything else is "Custom". */
const LEVELS = {
  watch: ["status", "console.read"],
  operate: [
    "status",
    "console.read",
    "console.send",
    "power",
    "files.read",
    "files.write",
    "addons",
    "backups",
  ],
} as const;
type Level = keyof typeof LEVELS | "custom";

function levelOf(perms: string[]): Level {
  const same = (a: readonly string[]) =>
    a.length === perms.length && a.every((p) => perms.includes(p));
  if (same(LEVELS.watch)) return "watch";
  if (same(LEVELS.operate)) return "operate";
  return "custom";
}

function useOrgMachines(org: string) {
  return useCloudMachines().list.filter((m) => m.org_id === org);
}

/** Says, when a machine has servers that run on the computer itself, that people invited
 *  without admin can't change their files, add-ons or settings (only run them). */
function NativeNote({ machine, name }: { machine: string; name: string }) {
  const m = machineFor(machine);
  const servers = useQuery(m.q.servers(), m.queryClient).data;
  const native = (servers ?? []).filter((s) => s.native).length;
  if (!native) return null;
  const one = native === 1;
  return (
    <p
      role="note"
      className="rounded-md border bg-sunken/60 px-3 py-2 text-xs text-pretty text-muted-foreground"
    >
      {one ? "1 server" : `${native} servers`} on {name} {one ? "runs" : "run"} directly on the
      computer, so only an admin can change {one ? "its" : "their"} files, add-ons or settings.
      Servers in a container don't have this limit.
    </p>
  );
}

/** A machine's servers and groups, to grant access to (its servers come from the machine). */
function useTargets(machine: string): { value: GrantTarget; label: string }[] {
  const m = machineFor(machine);
  const servers = useQuery({ ...m.q.servers(), enabled: Boolean(machine) }, m.queryClient).data;
  const groups = [...new Set((servers ?? []).map((s) => s.group).filter(Boolean))] as string[];
  return [
    { value: "machine", label: "Every server on it" },
    ...(servers ?? []).map((s) => ({ value: `server:${s.id}` as GrantTarget, label: s.name })),
    ...groups.map((g) => ({ value: `group:${g}` as GrantTarget, label: `Group: ${g}` })),
  ];
}

/** One grant, as a sentence: on [machine] [server], they can [watch / operate / custom]. */
function GrantRow({
  grant,
  machines,
  onChange,
  onRemove,
}: {
  grant: Grant;
  machines: { id: string; name: string }[];
  onChange: (g: Grant) => void;
  onRemove: () => void;
}) {
  const targets = useTargets(grant.machine);
  const [custom, setCustom] = useState(levelOf(grant.permissions) === "custom");
  const level: Level = custom ? "custom" : levelOf(grant.permissions);
  const toggle = (p: string, on: boolean) =>
    onChange({
      ...grant,
      permissions: on ? [...grant.permissions, p] : grant.permissions.filter((x) => x !== p),
    });
  return (
    <fieldset className="flex flex-col gap-3 rounded-lg border bg-card p-3">
      <legend className="sr-only">Access</legend>
      <div className="flex flex-wrap items-center gap-2">
        {machines.length > 1 && (
          <Select
            aria-label="Machine"
            value={grant.machine}
            onChange={(e) => onChange({ ...grant, machine: e.target.value, target: "machine" })}
            className="w-auto max-sm:flex-1"
          >
            {machines.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </Select>
        )}
        <Select
          aria-label="On"
          value={grant.target}
          onChange={(e) => onChange({ ...grant, target: e.target.value as GrantTarget })}
          className="w-auto min-w-40 flex-1"
        >
          {targets.map((t) => (
            <option key={t.value} value={t.value}>
              {t.label}
            </option>
          ))}
          {!targets.some((t) => t.value === grant.target) && (
            <option value={grant.target}>{grant.target}</option>
          )}
        </Select>
        <Select
          aria-label="Can"
          value={level}
          onChange={(e) => {
            const v = e.target.value as Level;
            setCustom(v === "custom");
            if (v !== "custom") onChange({ ...grant, permissions: [...LEVELS[v]] });
          }}
          className="w-auto max-sm:flex-1"
        >
          <option value="watch">Can watch</option>
          <option value="operate">Can operate</option>
          <option value="custom">Custom…</option>
        </Select>
        <Button
          type="button"
          size="icon-sm"
          variant="ghost"
          onClick={onRemove}
          aria-label="Remove this access"
        >
          <Trash2 />
        </Button>
      </div>
      {level === "custom" ? (
        <div className="grid gap-x-4 gap-y-2 sm:grid-cols-3">
          {FINE_PERMISSIONS.map((p) => (
            <CheckRow
              key={p}
              checked={grant.permissions.includes(p)}
              onChange={(on) => toggle(p, on)}
            >
              {PERM_LABEL[p]}
            </CheckRow>
          ))}
        </div>
      ) : (
        <p className="text-xs text-muted-foreground">{permsText(grant.permissions)}</p>
      )}
    </fieldset>
  );
}

/** Settings → Teams → Roles and access. */
export function TeamAccess() {
  return (
    <WithOrg>
      {(org) => (
        <>
          <Section
            title="Roles"
            description="A role applies on every machine in the organisation. Give the smallest one that does the job."
          >
            <ul aria-label="Roles" className="flex flex-col divide-y rounded-lg border bg-card">
              {ROLES.map((r) => (
                <li
                  key={r}
                  className="flex flex-col gap-0.5 px-4 py-2.5 text-sm sm:flex-row sm:gap-4"
                >
                  <span className="w-28 shrink-0 font-medium">
                    {roleName(r)}
                    {r === org.role && (
                      <Badge variant="secondary" className="ml-2">
                        You
                      </Badge>
                    )}
                  </span>
                  <span className="text-muted-foreground">{ROLE_HELP[r]}</span>
                </li>
              ))}
            </ul>
          </Section>
          {runs(org.role) && <Access org={org} />}
        </>
      )}
    </WithOrg>
  );
}

/** Extra access, per member or service account and machine, on top of their role. */
function Access({ org }: { org: CloudOrg }) {
  const members = useQuery(teamQ.members(org.id), queryClient).data ?? [];
  const accounts = useQuery(teamQ.accounts(org.id), queryClient).data ?? [];
  const grants = useQuery(teamQ.grants(org.id), queryClient);
  const machines = useOrgMachines(org.id);
  const subjects = [
    ...members
      .filter((m) => m.role !== "owner" && m.role !== "admin")
      .map((m) => ({ id: m.user_id, name: `${m.name} (${ROLE_LABEL[m.role].toLowerCase()})` })),
    ...accounts
      .filter((a) => a.role !== "admin")
      .map((a) => ({ id: a.id, name: `${a.name} (service account)` })),
  ];
  const [subject, setSubject] = useState("");
  const [machine, setMachine] = useState("");
  const who = subject || subjects[0]?.id || "";
  const where = machine || machines[0]?.id || "";
  let body: ReactNode;
  if (grants.isPending) body = <Loading />;
  else if (grants.isError)
    body = <Failed error={grants.error} retry={() => void grants.refetch()} />;
  else if (!machines.length)
    body = (
      <Empty icon={Server} title="No machines here yet">
        Move a machine into {org.name} from its menu in the sidebar ("Move to organisation…") to
        share it.
      </Empty>
    );
  else if (!subjects.length)
    body = (
      <Empty icon={Users} title="Nobody to give extra access to">
        Owners and admins can do everything already. Invite an operator, viewer or guest first.
      </Empty>
    );
  else
    body = (
      <div className="flex flex-col gap-3">
        <div className="flex flex-wrap gap-2">
          <Select
            aria-label="Who"
            value={who}
            onChange={(e) => setSubject(e.target.value)}
            className="w-auto max-sm:flex-1"
          >
            {subjects.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name}
              </option>
            ))}
          </Select>
          <Select
            aria-label="Machine"
            value={where}
            onChange={(e) => setMachine(e.target.value)}
            className="w-auto max-sm:flex-1"
          >
            {machines.map((m) => (
              <option key={m.id} value={m.id}>
                {m.name}
              </option>
            ))}
          </Select>
        </div>
        {who && where && (
          <GrantEditor
            key={`${who}/${where}`}
            org={org.id}
            user={who}
            machine={where}
            initial={grants.data.filter((g) => g.user_id === who && g.machine_id === where)}
            machineName={machines.find((m) => m.id === where)?.name ?? where}
          />
        )}
      </div>
    );
  return (
    <Section
      title="Extra access"
      description="On top of someone's role: let a viewer start and stop one server, or give a guest one group."
    >
      {body}
    </Section>
  );
}

function GrantEditor({
  org,
  user,
  machine,
  initial,
  machineName,
}: {
  org: string;
  user: string;
  machine: string;
  initial: CloudGrant[];
  machineName: string;
}) {
  const [rows, setRows] = useState<Grant[]>(
    initial.map((g) => ({ machine, target: g.target as GrantTarget, permissions: g.permissions })),
  );
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      await putGrants(
        org,
        user,
        machine,
        rows
          .filter((r) => r.permissions.length)
          .map((r) => ({ target: r.target, permissions: r.permissions })),
      );
      toast.success("Access saved", "It applies within a few seconds.");
    } catch (e) {
      toast.error("Couldn't save it", message(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="flex flex-col gap-3">
      {rows.length === 0 && (
        <p className="rounded-lg border border-dashed p-3 text-sm text-muted-foreground">
          Nothing extra on {machineName}: just their role.
        </p>
      )}
      {rows.map((r, i) => (
        <GrantRow
          // biome-ignore lint/suspicious/noArrayIndexKey: rows have no id of their own
          key={i}
          grant={r}
          machines={[{ id: machine, name: machineName }]}
          onChange={(g) => setRows(rows.map((x, j) => (j === i ? g : x)))}
          onRemove={() => setRows(rows.filter((_, j) => j !== i))}
        />
      ))}
      <div className="flex gap-2">
        <Button
          size="sm"
          variant="outline"
          onClick={() =>
            setRows([...rows, { machine, target: "machine", permissions: [...LEVELS.watch] }])
          }
        >
          <Plus data-icon="inline-start" /> Add access
        </Button>
        <Button size="sm" onClick={() => void save()} disabled={busy}>
          Save
        </Button>
      </div>
    </div>
  );
}

// Service accounts and API tokens ----------------------------------------------------------

/** Settings → Teams → API tokens. */
export function TeamTokens() {
  return <WithOrg admin>{(org) => <ServiceAccounts org={org} />}</WithOrg>;
}

/** Settings → Teams → Audit log. */
export function TeamAudit() {
  return <WithOrg admin>{(org) => <Audit org={org} />}</WithOrg>;
}

function ServiceAccounts({ org }: { org: CloudOrg }) {
  const accounts = useQuery(teamQ.accounts(org.id), queryClient);
  const [making, setMaking] = useState(false);
  if (accounts.isPending) return <Loading />;
  if (accounts.isError)
    return <Failed error={accounts.error} retry={() => void accounts.refetch()} />;
  return (
    <Section
      title="API tokens"
      description="For scripts, CI and AI tools (Claude Code, Codex, Gemini CLI and others): a service account with a role, and the tokens it signs in with."
      actions={
        <Button size="sm" variant="outline" onClick={() => setMaking(true)}>
          <Plus data-icon="inline-start" /> New service account
        </Button>
      }
    >
      {accounts.data.length === 0 ? (
        <Empty icon={KeyRound} title="No service accounts">
          Make one for each script or tool, with the smallest role that does its job. Its tokens
          stop working when you revoke them.
        </Empty>
      ) : (
        <ul aria-label="Service accounts" className="flex flex-col gap-3">
          {accounts.data.map((a) => (
            <AccountCard key={a.id} org={org} account={a} />
          ))}
        </ul>
      )}
      <NewAccountDialog org={org} open={making} onClose={() => setMaking(false)} />
    </Section>
  );
}

function NewAccountDialog({
  org,
  open,
  onClose,
}: {
  org: CloudOrg;
  open: boolean;
  onClose: () => void;
}) {
  const [name, setName] = useState("");
  const [role, setRoleChoice] = useState<Exclude<OrgRole, "owner">>("viewer");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      await createServiceAccount(org.id, name.trim(), role);
      setName("");
      onClose();
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <form onSubmit={(e) => void submit(e)} className="flex flex-col gap-4">
          <DialogHeader>
            <DialogTitle>New service account</DialogTitle>
            <DialogDescription>Give it the smallest role that does the job.</DialogDescription>
          </DialogHeader>
          <Field label="Name" htmlFor="sa-name">
            <Input
              id="sa-name"
              autoFocus
              value={name}
              maxLength={100}
              placeholder="Deploy bot"
              onChange={(e) => setName(e.target.value)}
            />
          </Field>
          <Field label="Role" htmlFor="sa-role" help={ROLE_HELP[role]}>
            <Select
              id="sa-role"
              value={role}
              onChange={(e) => setRoleChoice(e.target.value as Exclude<OrgRole, "owner">)}
            >
              {(["admin", "operator", "viewer", "guest"] as const).map((r) => (
                <option key={r} value={r}>
                  {ROLE_LABEL[r]}
                </option>
              ))}
            </Select>
          </Field>
          {error && <Alert>{error}</Alert>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={busy || !name.trim()}>
              Create
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function AccountCard({ org, account: a }: { org: CloudOrg; account: CloudServiceAccount }) {
  const { confirm, prompt } = useConfirm();
  const [shown, setShown] = useState<CloudApiTokenCreated | null>(null);
  const machine = useOrgMachines(org.id)[0]?.name;
  const newToken = async () => {
    const name = (
      await prompt({
        title: `New token for ${a.name}`,
        label: "Token name",
        initial: "Token",
        confirm: "Create",
        maxLength: 100,
      })
    )?.trim();
    if (!name) return;
    try {
      // Raptr Cloud's default expiry (90 days), shown in the list.
      setShown(await createApiToken(org.id, a.id, name));
    } catch (e) {
      toast.error("Couldn't make a token", message(e));
    }
  };
  const revoke = async (id: string, name: string) => {
    const ok = await confirm({
      title: `Revoke ${name}?`,
      description: "Whatever uses it stops working at once.",
      confirm: "Revoke",
    });
    if (!ok) return;
    try {
      await revokeApiToken(org.id, id);
    } catch (e) {
      toast.error("Couldn't revoke it", message(e));
    }
  };
  const remove = async () => {
    const ok = await confirm({
      title: `Delete ${a.name}?`,
      description: "Its tokens stop working at once.",
      confirm: "Delete",
      destructive: true,
    });
    if (!ok) return;
    try {
      await deleteServiceAccount(org.id, a.id);
    } catch (e) {
      toast.error("Couldn't delete it", message(e));
    }
  };
  return (
    <li aria-label={a.name} className="flex flex-col gap-2 rounded-lg border bg-card p-3">
      <div className="flex flex-wrap items-center gap-2">
        <KeyRound className="size-4 text-muted-foreground" aria-hidden="true" />
        <div className="min-w-0 flex-1">
          <p className="truncate text-sm font-medium">{a.name}</p>
          <p className="truncate text-xs text-muted-foreground">
            {ROLE_LABEL[a.role]}: {permsText(ROLE_PERMS[a.role])}
          </p>
          <p className="truncate text-xs text-muted-foreground">
            Made by {a.created_by_name ?? "someone who has left"} on {when(a.created_at)}
          </p>
        </div>
        <Button size="xs" onClick={() => void newToken()}>
          New token
        </Button>
        <Button
          size="xs"
          variant="outline"
          aria-label={`Delete ${a.name}`}
          onClick={() => void remove()}
        >
          Delete
        </Button>
      </div>
      {a.tokens.length > 0 && (
        <ul aria-label={`${a.name}'s tokens`} className="flex flex-col divide-y rounded-md border">
          {a.tokens.map((t) => (
            <li key={t.id} className="flex items-center gap-2 px-3 py-2 text-sm">
              <span className="min-w-0 flex-1 truncate">
                {t.name}
                <span className="text-xs text-muted-foreground">
                  {" "}
                  · made {when(t.created_at)}
                  {t.created_by_name ? ` by ${t.created_by_name}` : ""} · last used{" "}
                  {when(t.last_used_at)}
                  {t.expires_at ? ` · expires ${when(t.expires_at)}` : ""}
                </span>
              </span>
              <Button size="xs" variant="outline" onClick={() => void revoke(t.id, t.name)}>
                Revoke
              </Button>
            </li>
          ))}
        </ul>
      )}
      {shown && (
        <TokenDialog token={shown} account={a} machine={machine} onClose={() => setShown(null)} />
      )}
    </li>
  );
}

/** A new token, shown this once, with how to use it and what it can do. */
function TokenDialog({
  token,
  account,
  machine,
  onClose,
}: {
  token: CloudApiTokenCreated;
  account: CloudServiceAccount;
  machine?: string;
  onClose: () => void;
}) {
  const command = `raptr mcp --cloud ${machine ?? "<machine>"} --token-file <path>`;
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>{token.name} is ready</DialogTitle>
          <DialogDescription>
            Copy it now: this is the only time it's shown. Keep it like a password.
          </DialogDescription>
        </DialogHeader>
        <div className="flex gap-2">
          <Input
            aria-label="API token"
            readOnly
            value={token.token}
            className="font-mono text-xs"
          />
          <Button variant="outline" onClick={() => void copyText(token.token, "Token copied")}>
            <Copy data-icon="inline-start" /> Copy
          </Button>
        </div>
        <div className="flex flex-col gap-1.5 text-sm">
          <p className="font-medium">With an AI tool</p>
          <p className="text-muted-foreground">
            Save the token in a file only you can read, then add Raptr to Claude Code, Codex, Gemini
            CLI or another tool as an MCP server:
          </p>
          <code className="rounded-md bg-muted px-2 py-1.5 font-mono text-xs selectable">
            {command}
          </code>
          <p className="text-xs text-muted-foreground">
            Or set <code>RAPTR_CLOUD_TOKEN</code> instead of a file. Scripts and CI use it the same
            way.
          </p>
        </div>
        <section aria-label="What it can do" className="rounded-lg border p-3 text-sm">
          <p className="font-medium">What it can do</p>
          <p className="mt-1 text-muted-foreground">
            {ROLE_LABEL[account.role]}: {permsText(ROLE_PERMS[account.role])}. Tools for anything
            else aren't offered to the AI.
          </p>
        </section>
        <DialogFooter>
          <Button onClick={onClose}>Done</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// The audit log ----------------------------------------------------------------------------

const ACTION_TEXT: Record<string, string> = {
  signed_up: "made their account",
  signed_in: "signed in",
  device_revoked: "removed a device",
  machine_paired: "added a machine",
  machine_confirmed: "confirmed a machine",
  machine_declined: "declined a machine",
  machine_unlinked: "unlinked a machine",
  machine_transferred: "moved a machine here",
  org_created: "made the organisation",
  org_renamed: "renamed the organisation",
  org_deleted: "deleted an organisation",
  invite_created: "made an invite",
  invite_revoked: "revoked an invite",
  invite_accepted: "joined with an invite",
  member_role_changed: "changed a role",
  member_removed: "removed a member",
  member_left: "left",
  grants_changed: "changed someone's access",
  service_account_created: "made a service account",
  profile_renamed: "changed their name",
  avatar_changed: "changed their picture",
  avatar_removed: "removed their picture",
  account_deleted: "deleted their account",
  email_changed: "changed their email",
  identity_linked: "connected a sign-in account",
  identity_unlinked: "disconnected a sign-in account",
  passkey_added: "added a passkey",
  passkey_removed: "removed a passkey",
  totp_enabled: "turned on an authenticator app",
  totp_disabled: "turned off the authenticator app",
  recovery_codes_renewed: "made new recovery codes",
  sign_out: "signed out",
  service_account_deleted: "deleted a service account",
  api_token_created: "made an API token",
  api_token_revoked: "revoked an API token",
  session_opened: "opened a session",
};

function Audit({ org }: { org: CloudOrg }) {
  const audit = useQuery(teamQ.audit(org.id), queryClient);
  const download = async (format: "json" | "csv") => {
    try {
      const file = await auditFile(org.id, format);
      const where = await saveText(file.name, file.text);
      if (where !== false) toast.success("Audit log saved", where ?? file.name);
    } catch (e) {
      toast.error("Couldn't export it", message(e));
    }
  };
  return (
    <Section
      title="Audit log"
      description="Who did what in Raptr Cloud, kept 90 days. What happened on a machine is in each server's Activity tab."
      actions={
        <>
          <Button size="sm" variant="outline" onClick={() => void download("json")}>
            <Download data-icon="inline-start" /> JSON
          </Button>
          <Button size="sm" variant="outline" onClick={() => void download("csv")}>
            <Download data-icon="inline-start" /> CSV
          </Button>
        </>
      }
    >
      {audit.isPending ? (
        <Loading />
      ) : audit.isError ? (
        <Failed error={audit.error} retry={() => void audit.refetch()} />
      ) : audit.data.length === 0 ? (
        <Empty title="Nothing yet" />
      ) : (
        <ul aria-label="Audit log" className="flex flex-col divide-y rounded-lg border bg-card">
          {audit.data.slice(0, 50).map((e) => (
            <AuditRow key={e.id} entry={e} />
          ))}
        </ul>
      )}
    </Section>
  );
}

function AuditRow({ entry: e }: { entry: CloudAuditEntry }) {
  return (
    <li className="flex items-start gap-3 px-3 py-2.5 text-sm">
      <Avatar
        id={e.user_id ?? "someone"}
        name={e.user_name ?? "?"}
        url={e.user_avatar_url}
        size="sm"
      />
      <div className="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-2">
        <span className="font-medium">{e.user_name ?? "Someone"}</span>
        <span>{ACTION_TEXT[e.action] ?? e.action.replaceAll("_", " ")}</span>
        {e.detail && <span className="truncate text-muted-foreground">{e.detail}</span>}
        <span className="w-full text-xs text-muted-foreground sm:ml-auto sm:w-auto">
          {new Date(e.at * 1000).toLocaleString()}
          {e.device_name ? ` · ${e.device_name}` : ""}
          {e.ip ? ` · ${e.ip}` : ""}
        </span>
      </div>
    </li>
  );
}

// Moving a machine -------------------------------------------------------------------------

/** "Move to organisation…" from a machine's menu: to another organisation you own. */
export function MoveMachineDialog({
  machine,
  name,
  from,
  onClose,
}: {
  machine: string;
  name: string;
  from: string;
  onClose: () => void;
}) {
  const orgs = useQuery(teamQ.orgs(), queryClient).data ?? [];
  const choices = orgs.filter((o) => o.role === "owner" && o.id !== from);
  const [to, setTo] = useState("");
  const [busy, setBusy] = useState(false);
  const target = to || choices[0]?.id || "";
  const move = async () => {
    setBusy(true);
    try {
      await transferMachine(machine, target);
      toast.success(`Moved ${name}`, `It's in ${choices.find((o) => o.id === target)?.name} now.`);
      onClose();
    } catch (e) {
      toast.error("Couldn't move it", message(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle>Move {name} to another organisation</DialogTitle>
          <DialogDescription>
            Its servers keep running. People in the old organisation lose access, and extra access
            given on it is dropped.
          </DialogDescription>
        </DialogHeader>
        <Field label="Organisation" htmlFor="move-org">
          <Select id="move-org" value={target} onChange={(e) => setTo(e.target.value)}>
            {choices.map((o) => (
              <option key={o.id} value={o.id}>
                {o.personal ? `${o.name} (personal)` : o.name}
              </option>
            ))}
          </Select>
        </Field>
        <DialogFooter>
          <Button variant="outline" onClick={onClose}>
            Cancel
          </Button>
          <Button onClick={() => void move()} disabled={busy || !target}>
            Move
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
