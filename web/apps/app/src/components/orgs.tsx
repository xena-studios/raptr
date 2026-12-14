// Settings → Raptr Cloud → Organisations (decision 0005): sharing machines with friends or
// staff. Someone on their own sees one "Working with others?" line until they make an
// organisation or invite someone. Then: each organisation's members and roles, invite
// links, extra access (grants) per machine, server or group, service accounts with API
// tokens for scripts and AI tools, and the audit log. What a role can't do isn't offered.
import {
  type CloudApiTokenCreated,
  type CloudAuditEntry,
  type CloudGrant,
  type CloudMember,
  type CloudOrg,
  type CloudServiceAccount,
  FINE_PERMISSIONS,
  type GrantTarget,
  type OrgRole,
  ROLE_PERMS,
} from "@raptr/protocol";
import { useQuery } from "@tanstack/react-query";
import { Copy, Download, KeyRound, Plus, Trash2, UserPlus, Users } from "lucide-react";
import { type FormEvent, type ReactNode, useState } from "react";
import { useConfirm } from "@/components/confirm";
import { Empty, Failed, Loading } from "@/components/empty";
import { CheckRow, Field, Select } from "@/components/form";
import { Section } from "@/components/page";
import { Badge } from "@/components/ui/badge";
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
import { useCloudMachines } from "@/lib/cloud";
import { cn } from "@/lib/cn";
import { message } from "@/lib/errors";
import { copyText } from "@/lib/hooks";
import { machineFor } from "@/lib/machine";
import { queryClient } from "@/lib/queries";
import { saveText } from "@/lib/save";
import {
  auditFile,
  createApiToken,
  createInvite,
  createOrg,
  createServiceAccount,
  deleteOrg,
  deleteServiceAccount,
  PERM_LABEL,
  putGrants,
  ROLE_HELP,
  ROLE_LABEL,
  removeMember,
  renameOrg,
  revokeApiToken,
  revokeInvite,
  runs,
  setRole,
  teamQ,
  transferMachine,
  usesTeams,
} from "@/lib/teams";

const ROLES: OrgRole[] = ["owner", "admin", "operator", "viewer", "guest"];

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

// The section ---------------------------------------------------------------------------

export function Organisations() {
  const orgs = useQuery(teamQ.orgs(), queryClient);
  const [chosen, setChosen] = useState<string | null>(null);
  const [making, setMaking] = useState(false);
  const [inviting, setInviting] = useState<CloudOrg | null>(null);
  if (orgs.isPending) return <Loading />;
  if (orgs.isError) return <Failed error={orgs.error} retry={() => void orgs.refetch()} />;
  const list = orgs.data;
  const personal = list.find((o) => o.personal);
  const dialogs = (
    <>
      <NewOrgDialog
        open={making}
        onClose={() => setMaking(false)}
        onMade={(o) => setChosen(o.id)}
      />
      {inviting && <InviteDialog org={inviting} onClose={() => setInviting(null)} />}
    </>
  );
  if (!usesTeams(list))
    return (
      <details className="group rounded-lg border bg-card px-4 py-3">
        <summary className="cursor-pointer text-sm font-medium select-none">
          Working with others? Create an organisation or invite someone
        </summary>
        <div className="mt-3 flex flex-col gap-3">
          <p className="text-sm text-muted-foreground">
            Share your machines with friends or staff. Each person signs in with their own account
            and gets a role: an operator can start, stop and fix servers; a viewer can only watch.
          </p>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" onClick={() => setMaking(true)}>
              <Users data-icon="inline-start" /> Create an organisation
            </Button>
            {personal && (
              <Button size="sm" variant="outline" onClick={() => setInviting(personal)}>
                <UserPlus data-icon="inline-start" /> Invite someone
              </Button>
            )}
          </div>
        </div>
        {dialogs}
      </details>
    );
  const current = list.find((o) => o.id === chosen) ?? list.find((o) => !o.personal) ?? list[0];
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
      {list.length > 1 && (
        <div role="tablist" aria-label="Organisations" className="flex flex-wrap gap-1.5">
          {list.map((o) => (
            <button
              key={o.id}
              type="button"
              role="tab"
              aria-selected={o.id === current?.id}
              onClick={() => setChosen(o.id)}
              className={cn(
                "rounded-full border px-3 py-1 text-sm transition-colors",
                o.id === current?.id
                  ? "border-brand bg-brand-wash text-foreground"
                  : "text-muted-foreground hover:bg-muted hover:text-foreground",
              )}
            >
              {o.personal ? `${o.name} (personal)` : o.name}
            </button>
          ))}
        </div>
      )}
      {current && <OrgPanel key={current.id} org={current} onInvite={() => setInviting(current)} />}
      {dialogs}
    </Section>
  );
}

function NewOrgDialog({
  open,
  onClose,
  onMade,
}: {
  open: boolean;
  onClose: () => void;
  onMade: (org: CloudOrg) => void;
}) {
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
      onMade(org);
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

// One organisation ------------------------------------------------------------------------

type Tab = "members" | "invites" | "access" | "accounts" | "audit";

function OrgPanel({ org, onInvite }: { org: CloudOrg; onInvite: () => void }) {
  const { confirm, prompt } = useConfirm();
  const admin = runs(org.role);
  const [tab, setTab] = useState<Tab>("members");
  const tabs: { id: Tab; label: string }[] = [
    { id: "members", label: "Members" },
    ...(admin
      ? ([
          { id: "invites", label: "Invites" },
          { id: "access", label: "Access" },
          { id: "accounts", label: "Service accounts" },
          { id: "audit", label: "Audit log" },
        ] as const)
      : []),
  ];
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
  return (
    <div className="flex flex-col gap-3 rounded-lg border bg-card p-4">
      <div className="flex flex-wrap items-center gap-2">
        <div className="min-w-0 flex-1">
          <p className="flex items-center gap-2 truncate font-medium">
            {org.name}
            {org.personal && <Badge variant="secondary">Personal</Badge>}
          </p>
          <p className="text-xs text-muted-foreground">
            You're {ROLE_LABEL[org.role].toLowerCase()} · {org.members}{" "}
            {org.members === 1 ? "member" : "members"} · {org.machines}{" "}
            {org.machines === 1 ? "machine" : "machines"}
          </p>
        </div>
        {admin && (
          <Button size="sm" onClick={onInvite}>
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
      {tabs.length > 1 && (
        <div
          role="tablist"
          aria-label={`${org.name}: parts`}
          className="flex gap-1 rounded-lg bg-muted p-1"
        >
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={tab === t.id}
              onClick={() => setTab(t.id)}
              className={cn(
                "flex-1 rounded-md px-2 py-1.5 text-xs whitespace-nowrap transition-colors sm:text-sm",
                tab === t.id
                  ? "bg-background font-medium text-foreground shadow-sm"
                  : "text-muted-foreground hover:text-foreground",
              )}
            >
              {t.label}
            </button>
          ))}
        </div>
      )}
      {tab === "members" && <Members org={org} />}
      {tab === "invites" && admin && <Invites org={org} onInvite={onInvite} />}
      {tab === "access" && admin && <Access org={org} />}
      {tab === "accounts" && admin && <ServiceAccounts org={org} />}
      {tab === "audit" && admin && <Audit org={org} />}
    </div>
  );
}

// Members ----------------------------------------------------------------------------------

function Members({ org }: { org: CloudOrg }) {
  const members = useQuery(teamQ.members(org.id), queryClient);
  if (members.isPending) return <Loading />;
  if (members.isError) return <Failed error={members.error} retry={() => void members.refetch()} />;
  return (
    <ul aria-label="Members" className="flex flex-col divide-y rounded-lg border">
      {members.data.map((m) => (
        <MemberRow key={m.user_id} org={org} member={m} />
      ))}
    </ul>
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
            description: `${m.name} loses access to ${org.name}'s machines at once.`,
            confirm: "Remove",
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
    <li className="flex flex-wrap items-center gap-3 px-3 py-2.5">
      <div className="min-w-0 flex-1">
        <p className="flex items-center gap-2 truncate text-sm font-medium">
          {m.name}
          {m.you && <Badge variant="secondary">You</Badge>}
        </p>
        <p className="truncate text-xs text-muted-foreground">
          {m.email ? `${m.email} · ` : ""}joined {when(m.created_at)}
        </p>
      </div>
      {mayChange ? (
        <Select
          aria-label={`Role for ${m.name}`}
          value={m.role}
          onChange={(e) => void change(e.target.value as OrgRole)}
          className="w-auto"
        >
          {roles.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </Select>
      ) : (
        <span className="text-xs text-muted-foreground">{ROLE_LABEL[m.role]}</span>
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
    </li>
  );
}

// Invites ----------------------------------------------------------------------------------

function Invites({ org, onInvite }: { org: CloudOrg; onInvite: () => void }) {
  const invites = useQuery(teamQ.invites(org.id), queryClient);
  const revoke = async (id: string) => {
    try {
      await revokeInvite(org.id, id);
      toast.success("Invite revoked", "Its link doesn't work any more.");
    } catch (e) {
      toast.error("Couldn't revoke it", message(e));
    }
  };
  if (invites.isPending) return <Loading />;
  if (invites.isError) return <Failed error={invites.error} retry={() => void invites.refetch()} />;
  if (!invites.data.length)
    return (
      <Empty title="No invites waiting">
        <Button size="sm" onClick={onInvite}>
          <UserPlus data-icon="inline-start" /> Invite someone
        </Button>
      </Empty>
    );
  return (
    <ul aria-label="Invites" className="flex flex-col divide-y rounded-lg border">
      {invites.data.map((i) => (
        <li key={i.id} className="flex items-center gap-3 px-3 py-2.5">
          <div className="min-w-0 flex-1">
            <p className="text-sm font-medium">{ROLE_LABEL[i.role]}</p>
            <p className="truncate text-xs text-muted-foreground">
              By {i.created_by_name} · expires {when(i.expires_at)}
              {i.grants.length ? ` · ${i.grants.length} extra access` : ""}
            </p>
          </div>
          <Button size="xs" variant="outline" onClick={() => void revoke(i.id)}>
            Revoke
          </Button>
        </li>
      ))}
    </ul>
  );
}

/** Making an invite link: a role, and optionally access to one server or group. */
function InviteDialog({ org, onClose }: { org: CloudOrg; onClose: () => void }) {
  const [role, setRoleChoice] = useState<OrgRole>("operator");
  const [extra, setExtra] = useState<Grant | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [url, setUrl] = useState<string | null>(null);
  const roles = org.role === "owner" && !org.personal ? ROLES : ROLES.filter((r) => r !== "owner");
  const machines = useOrgMachines(org.id);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      const grants =
        extra?.machine && extra.permissions.length
          ? [{ machine_id: extra.machine, target: extra.target, permissions: extra.permissions }]
          : [];
      const r = await createInvite(org.id, role, grants);
      setUrl(r.url);
    } catch (err) {
      setError(message(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-lg">
        <DialogHeader>
          <DialogTitle>Invite someone to {org.name}</DialogTitle>
          <DialogDescription>
            Send them a link. It works once, for 7 days; they sign in, or make an account with their
            email.
          </DialogDescription>
        </DialogHeader>
        {url ? (
          <div className="flex flex-col gap-3">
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
            <Field label="Role" htmlFor="invite-role" help={ROLE_HELP[role]}>
              <Select
                id="invite-role"
                value={role}
                onChange={(e) => setRoleChoice(e.target.value as OrgRole)}
              >
                {roles.map((r) => (
                  <option key={r} value={r}>
                    {ROLE_LABEL[r]}
                  </option>
                ))}
              </Select>
            </Field>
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
                        permissions: ["status", "console.read"],
                      })
                    }
                  >
                    <Plus data-icon="inline-start" /> Extra access on a machine (optional)
                  </Button>
                </div>
              ))}
            {error && <Alert>{error}</Alert>}
            <DialogFooter>
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={busy}>
                Create link
              </Button>
            </DialogFooter>
          </form>
        )}
      </DialogContent>
    </Dialog>
  );
}

// Grants -----------------------------------------------------------------------------------

interface Grant {
  machine: string;
  target: GrantTarget;
  permissions: string[];
}

function useOrgMachines(org: string) {
  return useCloudMachines().list.filter((m) => m.org_id === org);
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
  const toggle = (p: string, on: boolean) =>
    onChange({
      ...grant,
      permissions: on ? [...grant.permissions, p] : grant.permissions.filter((x) => x !== p),
    });
  return (
    <fieldset className="flex flex-col gap-3 rounded-lg border p-3">
      <legend className="sr-only">Access</legend>
      <div className="flex flex-wrap gap-2">
        {machines.length > 1 && (
          <Select
            aria-label="Machine"
            value={grant.machine}
            onChange={(e) => onChange({ ...grant, machine: e.target.value, target: "machine" })}
            className="w-auto"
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
        <Button
          type="button"
          size="sm"
          variant="ghost"
          onClick={onRemove}
          aria-label="Remove this access"
        >
          <Trash2 />
        </Button>
      </div>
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
    </fieldset>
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
  if (grants.isPending) return <Loading />;
  if (grants.isError) return <Failed error={grants.error} retry={() => void grants.refetch()} />;
  if (!machines.length)
    return <Empty title="No machines here yet">Move a machine into {org.name} to share it.</Empty>;
  if (!subjects.length)
    return (
      <Empty title="Nobody to give access to">
        Owners and admins can do everything already. Invite an operator, viewer or guest first.
      </Empty>
    );
  return (
    <div className="flex flex-col gap-3">
      <p className="text-sm text-muted-foreground">
        On top of their role: for example, let a viewer start and stop one server, or give a guest
        one group.
      </p>
      <div className="flex flex-wrap gap-2">
        <Select
          aria-label="Who"
          value={who}
          onChange={(e) => setSubject(e.target.value)}
          className="w-auto"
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
          className="w-auto"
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
            setRows([
              ...rows,
              { machine, target: "machine", permissions: ["status", "console.read"] },
            ])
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

function ServiceAccounts({ org }: { org: CloudOrg }) {
  const accounts = useQuery(teamQ.accounts(org.id), queryClient);
  const [making, setMaking] = useState(false);
  if (accounts.isPending) return <Loading />;
  if (accounts.isError)
    return <Failed error={accounts.error} retry={() => void accounts.refetch()} />;
  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-start justify-between gap-3">
        <p className="text-sm text-muted-foreground">
          For scripts, CI and AI tools (Claude Code, Codex, Gemini CLI and others): an account with
          a role, and tokens it signs in with.
        </p>
        <Button size="sm" variant="outline" onClick={() => setMaking(true)}>
          <Plus data-icon="inline-start" /> New service account
        </Button>
      </div>
      {accounts.data.length === 0 ? (
        <Empty icon={KeyRound} title="No service accounts" />
      ) : (
        <ul aria-label="Service accounts" className="flex flex-col gap-3">
          {accounts.data.map((a) => (
            <AccountCard key={a.id} org={org} account={a} />
          ))}
        </ul>
      )}
      <NewAccountDialog org={org} open={making} onClose={() => setMaking(false)} />
    </div>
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
      setShown(await createApiToken(org.id, a.id, name, null));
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
    <li aria-label={a.name} className="flex flex-col gap-2 rounded-lg border p-3">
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
                  · made {when(t.created_at)} · last used {when(t.last_used_at)}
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
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-muted-foreground">
          Who did what in Raptr Cloud, kept 90 days. What happened on a machine is in each server's
          Activity tab.
        </p>
        <div className="flex gap-2">
          <Button size="sm" variant="outline" onClick={() => void download("json")}>
            <Download data-icon="inline-start" /> JSON
          </Button>
          <Button size="sm" variant="outline" onClick={() => void download("csv")}>
            <Download data-icon="inline-start" /> CSV
          </Button>
        </div>
      </div>
      {audit.isPending ? (
        <Loading />
      ) : audit.isError ? (
        <Failed error={audit.error} retry={() => void audit.refetch()} />
      ) : audit.data.length === 0 ? (
        <Empty title="Nothing yet" />
      ) : (
        <ul aria-label="Audit log" className="flex flex-col divide-y rounded-lg border">
          {audit.data.slice(0, 50).map((e) => (
            <AuditRow key={e.id} entry={e} />
          ))}
        </ul>
      )}
    </div>
  );
}

function AuditRow({ entry: e }: { entry: CloudAuditEntry }) {
  return (
    <li className="flex flex-wrap items-baseline gap-x-2 px-3 py-2 text-sm">
      <span className="font-medium">{e.user_name ?? "Someone"}</span>
      <span>{ACTION_TEXT[e.action] ?? e.action.replaceAll("_", " ")}</span>
      {e.detail && <span className="truncate text-muted-foreground">{e.detail}</span>}
      <span className="ml-auto text-xs text-muted-foreground">
        {new Date(e.at * 1000).toLocaleString()}
        {e.device_name ? ` · ${e.device_name}` : ""}
        {e.ip ? ` · ${e.ip}` : ""}
      </span>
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
