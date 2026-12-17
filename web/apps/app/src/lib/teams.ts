// Teams in Raptr Cloud (decision 0005, step 3 of 0011): organisations, their members and
// roles, invite links, grants, service accounts with API tokens, and the audit log. The
// answers live in this computer's query cache under ["cloud", "orgs", …].
import type {
  CloudApiTokenCreated,
  CloudAuditEntry,
  CloudGrant,
  CloudInvite,
  CloudInviteCreated,
  CloudInviteGrant,
  CloudInvitePreview,
  CloudMember,
  CloudOrg,
  CloudServiceAccount,
  GrantTarget,
  OrgRole,
} from "@raptr/protocol";
import { newApiTokenKey } from "@raptr/protocol/link";
import { queryOptions } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import { cloudBackend } from "./cloud-api";
import { queryClient } from "./queries";

const api = async () => (await cloudBackend).api;
const at = (id: string) => encodeURIComponent(id);

export const teamQ = {
  orgs: () =>
    queryOptions({
      queryKey: ["cloud", "orgs"],
      queryFn: async () => (await api()).request<CloudOrg[]>("GET", "/v1/orgs"),
    }),
  members: (org: string) =>
    queryOptions({
      queryKey: ["cloud", "orgs", org, "members"],
      queryFn: async () =>
        (await api()).request<CloudMember[]>("GET", `/v1/orgs/${at(org)}/members`),
    }),
  invites: (org: string) =>
    queryOptions({
      queryKey: ["cloud", "orgs", org, "invites"],
      queryFn: async () =>
        (await api()).request<CloudInvite[]>("GET", `/v1/orgs/${at(org)}/invites`),
    }),
  grants: (org: string) =>
    queryOptions({
      queryKey: ["cloud", "orgs", org, "grants"],
      queryFn: async () => (await api()).request<CloudGrant[]>("GET", `/v1/orgs/${at(org)}/grants`),
    }),
  accounts: (org: string) =>
    queryOptions({
      queryKey: ["cloud", "orgs", org, "service-accounts"],
      queryFn: async () =>
        (await api()).request<CloudServiceAccount[]>("GET", `/v1/orgs/${at(org)}/service-accounts`),
    }),
  audit: (org: string) =>
    queryOptions({
      queryKey: ["cloud", "orgs", org, "audit"],
      queryFn: async () =>
        (await api()).request<CloudAuditEntry[]>("GET", `/v1/orgs/${at(org)}/audit?limit=200`),
    }),
};

/** Whether the team screens show: once there's an organisation besides your own, or
 *  someone else in yours (or invited to it). Until then, one "Working with others?". */
export function usesTeams(orgs: CloudOrg[] | undefined): boolean {
  return Boolean(orgs?.some((o) => !o.personal || o.members > 1 || o.invites > 0));
}

// Which organisation the team pages show: remembered on this device, so each page (and a
// link to one) opens on the same one.
const ORG_KEY = "raptr.cloud.org";
let chosenOrg: string | null = (() => {
  try {
    return localStorage.getItem(ORG_KEY);
  } catch {
    return null;
  }
})();
const orgListeners = new Set<() => void>();

export function chooseOrg(id: string): void {
  chosenOrg = id;
  try {
    localStorage.setItem(ORG_KEY, id);
  } catch {
    // Not remembered.
  }
  for (const l of orgListeners) l();
}

/** The organisation the team pages are about: the one chosen, else the first shared one,
 *  else your own. */
export function useCurrentOrg(orgs: CloudOrg[] | undefined): CloudOrg | undefined {
  const id = useSyncExternalStore(
    (l) => {
      orgListeners.add(l);
      return () => orgListeners.delete(l);
    },
    () => chosenOrg,
  );
  return orgs?.find((o) => o.id === id) ?? orgs?.find((o) => !o.personal) ?? orgs?.[0];
}

/** Whether a role runs the org (members, invites, grants, tokens, audit). */
export function runs(role: OrgRole | string | undefined): boolean {
  return role === "owner" || role === "admin";
}

export const ROLE_LABEL: Record<OrgRole, string> = {
  owner: "Owner",
  admin: "Admin",
  operator: "Operator",
  viewer: "Viewer",
  guest: "Guest (only what you grant)",
};

export const ROLE_HELP: Record<OrgRole, string> = {
  owner: "Everything, including moving machines and deleting the organisation.",
  admin: "Everything on every machine, and the people. Not the organisation itself.",
  operator: "Start and stop, the console, files, add-ons and backups. No deleting, no people.",
  viewer: "Sees status, the console, players and logs. Changes nothing.",
  guest: "Nothing until you grant it, per machine, server or group.",
};

/** A role's name alone ("Guest", not "Guest (only what you grant)"). */
export function roleName(role: OrgRole): string {
  return ROLE_LABEL[role].replace(/ \(.*\)$/, "");
}

/** The roles in the order they're offered, most trusted first. */
export const ROLES: OrgRole[] = ["owner", "admin", "operator", "viewer", "guest"];

/** What a role is usually for, to help pick one. */
export const ROLE_FOR: Record<OrgRole, string> = {
  owner: "Co-owners",
  admin: "Staff who run things",
  operator: "Friends who help out",
  viewer: "Anyone who just watches",
  guest: "One server or group only",
};

/** What each fine permission means, in a few words. */
export const PERM_LABEL: Record<string, string> = {
  status: "See it",
  "console.read": "Read the console",
  "console.send": "Send commands",
  power: "Start, stop, restart",
  kill: "Force stop",
  "files.read": "Read files",
  "files.write": "Change files",
  backups: "Back up",
  "backups.restore": "Restore backups",
  addons: "Add-ons",
  settings: "Settings",
  delete: "Delete",
  admin: "Machine settings and new servers",
};

async function refresh(org?: string): Promise<void> {
  await queryClient.invalidateQueries({
    queryKey: org ? ["cloud", "orgs", org] : ["cloud", "orgs"],
  });
  if (org) await queryClient.invalidateQueries({ queryKey: ["cloud", "orgs"], exact: true });
}

export async function createOrg(name: string): Promise<CloudOrg> {
  const org = await (await api()).request<CloudOrg>("POST", "/v1/orgs", { name });
  await refresh();
  return org;
}

export async function renameOrg(org: string, name: string): Promise<void> {
  await (await api()).request("PATCH", `/v1/orgs/${at(org)}`, { name });
  await refresh();
}

export async function deleteOrg(org: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/orgs/${at(org)}`);
  await refresh();
}

export async function setRole(org: string, user: string, role: OrgRole): Promise<void> {
  await (await api()).request("PATCH", `/v1/orgs/${at(org)}/members/${at(user)}`, { role });
  await refresh(org);
  await queryClient.invalidateQueries({ queryKey: ["cloud", "machines"] });
}

/** Removes someone (or yourself: leaving). */
export async function removeMember(org: string, user: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/orgs/${at(org)}/members/${at(user)}`);
  await refresh(org);
  await queryClient.invalidateQueries({ queryKey: ["cloud", "machines"] });
}

/** Makes an invite link; with `email`, Raptr Cloud emails it there too (`emailed`). */
export async function createInvite(
  org: string,
  role: OrgRole,
  grants: CloudInviteGrant[] = [],
  email?: string,
): Promise<CloudInviteCreated> {
  const r = await (await api()).request<CloudInviteCreated>("POST", `/v1/orgs/${at(org)}/invites`, {
    role,
    ...(grants.length ? { grants } : {}),
    ...(email ? { email } : {}),
  });
  await refresh(org);
  return r;
}

export async function revokeInvite(org: string, id: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/orgs/${at(org)}/invites/${at(id)}`);
  await refresh(org);
}

/** Replaces a member's (or service account's) grants on one machine. */
export async function putGrants(
  org: string,
  user: string,
  machine: string,
  grants: { target: GrantTarget; permissions: string[] }[],
): Promise<void> {
  await (await api()).request("PUT", `/v1/orgs/${at(org)}/grants`, {
    user_id: user,
    machine_id: machine,
    grants,
  });
  await refresh(org);
}

export async function createServiceAccount(
  org: string,
  name: string,
  role: Exclude<OrgRole, "owner">,
): Promise<CloudServiceAccount> {
  const sa = await (await api()).request<CloudServiceAccount>(
    "POST",
    `/v1/orgs/${at(org)}/service-accounts`,
    { name, role },
  );
  await refresh(org);
  return sa;
}

export async function deleteServiceAccount(org: string, id: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/service-accounts/${at(id)}`);
  await refresh(org);
}

/** Makes an API token. Its E2E key is made here with WebCrypto and only the public half
 *  goes to Raptr Cloud; the full `rat_<id>.<secret>.<key>` exists only in what this
 *  returns, to show once. `days`: when it expires (left out: Raptr Cloud's 90 days; null:
 *  never). */
export async function createApiToken(
  org: string,
  account: string,
  name: string,
  days?: number | null,
): Promise<CloudApiTokenCreated> {
  const key = await newApiTokenKey();
  const r = await (await api()).request<CloudApiTokenCreated>(
    "POST",
    `/v1/service-accounts/${at(account)}/tokens`,
    { name, public_key: key.publicKey, ...(days === undefined ? {} : { expires_in_days: days }) },
  );
  await refresh(org);
  return { ...r, token: `${r.token}.${key.key}` };
}

export async function revokeApiToken(org: string, id: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/api-tokens/${at(id)}`);
  await refresh(org);
}

/** Moves a machine to another organisation (an owner of both). */
export async function transferMachine(machine: string, org: string): Promise<void> {
  await (await api()).request("POST", `/v1/machines/${at(machine)}/transfer`, { org });
  await queryClient.invalidateQueries({ queryKey: ["cloud"] });
}

/** What an invite link is for (no sign-in needed). The token goes in the body, never a
 *  path, so it stays out of logs. */
export async function previewInvite(token: string): Promise<CloudInvitePreview> {
  return (await api()).request<CloudInvitePreview>("POST", "/v1/invites/lookup", { token });
}

export async function acceptInvite(
  token: string,
): Promise<{ org: { id: string; name: string }; role: OrgRole }> {
  const r = await (await api()).request<{ org: { id: string; name: string }; role: OrgRole }>(
    "POST",
    "/v1/invites/accept",
    { token },
  );
  await queryClient.invalidateQueries({ queryKey: ["cloud"] });
  return r;
}

const AUDIT_COLUMNS = [
  "id",
  "at",
  "action",
  "user_id",
  "user_name",
  "device_id",
  "device_name",
  "machine_id",
  "target",
  "ip",
  "detail",
] as const;

/** The audit log as a file: JSON as Cloud gives it, or CSV with the same columns. */
export async function auditFile(
  org: string,
  format: "json" | "csv",
): Promise<{ name: string; text: string }> {
  const rows = await (await api()).request<CloudAuditEntry[]>(
    "GET",
    `/v1/orgs/${at(org)}/audit?format=json`,
  );
  const name = `raptr-audit-${new Date().toISOString().slice(0, 10)}.${format}`;
  if (format === "json") return { name, text: `${JSON.stringify(rows, null, 2)}\n` };
  return { name, text: toCsv(rows, AUDIT_COLUMNS) };
}

/** Rows as CSV (RFC 4180: quoted when they hold a comma, quote or line break). */
export function toCsv<K extends string>(
  rows: Partial<Record<K, unknown>>[],
  columns: readonly K[],
) {
  const cell = (v: unknown) => {
    const t = v == null ? "" : String(v);
    return /[",\n\r]/.test(t) ? `"${t.replaceAll('"', '""')}"` : t;
  };
  return `${[columns.join(","), ...rows.map((r) => columns.map((c) => cell(r[c])).join(","))].join("\n")}\n`;
}

// An invite link's token (`/invite#token=…`), taken out of the address at startup (main.tsx).
// Kept for this tab only, so signing in on the way doesn't lose it.
const INVITE_KEY = "raptr.invite";
let invite: string | null = null;

export function holdInvite(token: string): void {
  invite = token;
  try {
    sessionStorage.setItem(INVITE_KEY, token);
  } catch {
    // Storage off: memory only.
  }
}

/** The invite held at startup, or from earlier in this tab. */
export function heldInvite(): string | null {
  if (invite) return invite;
  try {
    return sessionStorage.getItem(INVITE_KEY);
  } catch {
    return null;
  }
}
