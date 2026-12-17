// The made-up Cloud's teams (step 3 of decision 0011): organisations, members and their
// roles, invite links, grants, service accounts with API tokens, and the audit log, as
// the real Cloud answers them (docs/link-protocol.md and the step 3 contract). The one
// signed-in person is always Ada; Bea runs "Bea's SMP" with Cal as an operator, and
// FAKE_TEAM.invite is Bea's link inviting Ada in.
import {
  type CloudAuditEntry,
  CloudError,
  type CloudGrant,
  type CloudInvite,
  type CloudMachine,
  type CloudMember,
  type CloudOrg,
  type CloudServiceAccount,
} from "../cloud";
import { fromB64url } from "../link/b64";
import { nameProblem } from "../names";
import { FINE_PERMISSIONS } from "../perms";
import { type CloudInviteGrant, type GrantTarget, type OrgRole, ROLE_PERMS } from "../teams";

/** Made-up team things tests use. */
export const FAKE_TEAM = {
  /** Bea's invite link into "Bea's SMP", as an operator. */
  invite: "inv-fake-beas-smp",
  /** A link that was used already. */
  usedInvite: "inv-fake-used",
  /** Bea's org. */
  org: "org_fakebea",
} as const;

const ME = "usr_fakeada";
const now = () => Math.floor(Date.now() / 1000);
const rand = () => Math.random().toString(36).slice(2, 12);

interface Org {
  id: string;
  name: string;
  personal: boolean;
  created_at: number;
}
interface Member {
  org: string;
  user: string;
  role: OrgRole;
  created_at: number;
}
interface Invite extends CloudInvite {
  org: string;
  token: string;
  used: boolean;
  /** Who made it: it goes when they leave or can no longer give its role. */
  by: string;
}
interface Account extends CloudServiceAccount {
  org: string;
}

/** A made-up picture: a plain SVG as a data: URL (the real Cloud serves stored bytes). */
export function fakePicture(colour: string, letter: string): string {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="${colour}"/><circle cx="32" cy="26" r="12" fill="#fff" fill-opacity=".85"/><path d="M12 60c2-12 10-18 20-18s18 6 20 18z" fill="#fff" fill-opacity=".85"/><title>${letter}</title></svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

/** Who's who: Ada (the one signed in) changes her name and picture in Settings. */
export interface FakePerson {
  name: string;
  email: string | null;
  avatar_url: string | null;
}

function people(): Record<string, FakePerson> {
  return {
    usr_fakeada: { name: "Ada", email: null, avatar_url: null },
    usr_fakebea: { name: "Bea", email: "bea@example.com", avatar_url: fakePicture("#2f7a6b", "B") },
    usr_fakecal: { name: "Cal", email: null, avatar_url: null },
  };
}

const fine = new Set<string>(FINE_PERMISSIONS);

/** The machines the teams know about (the fake Cloud's own map). */
export interface TeamMachines {
  all(): CloudMachine[];
  get(id: string): CloudMachine | undefined;
  /** Closes the machine's live sessions (they reconnect with fresh tokens). */
  reconnect(id: string): void;
}

export class FakeTeams {
  /** Everyone's name and picture, by user id. */
  readonly people: Record<string, FakePerson> = people();
  private orgs: Org[];
  private members: Member[];
  private invites: Invite[];
  private grants: (CloudGrant & { org: string })[] = [];
  private accounts: Account[] = [];
  private audit: CloudAuditEntry[] = [];
  private auditSeq = 0;

  constructor(private readonly machines: TeamMachines) {
    const t = now();
    this.orgs = [
      { id: "org_fakeada", name: "Ada", personal: true, created_at: t - 86_400 },
      { id: FAKE_TEAM.org, name: "Bea's SMP", personal: false, created_at: t - 30 * 86_400 },
    ];
    this.members = [
      { org: "org_fakeada", user: ME, role: "owner", created_at: t - 86_400 },
      { org: FAKE_TEAM.org, user: "usr_fakebea", role: "owner", created_at: t - 30 * 86_400 },
      { org: FAKE_TEAM.org, user: "usr_fakecal", role: "operator", created_at: t - 9 * 86_400 },
    ];
    const invite = (token: string, used: boolean): Invite => ({
      id: `inv_${token.slice(-6)}`,
      org: FAKE_TEAM.org,
      token,
      used,
      by: "usr_fakebea",
      role: "operator",
      grants: [],
      created_by_name: "Bea",
      created_at: t - 3_600,
      expires_at: t + 7 * 86_400 - 3_600,
    });
    this.invites = [invite(FAKE_TEAM.invite, false), invite(FAKE_TEAM.usedInvite, true)];
    this.log("signed_up", { user: ME });
  }

  // For tests ----------------------------------------------------------------------------

  /** Puts a machine in Bea's org with Ada as `role` there (and those grants), so its
   *  link tokens carry that role's permissions. */
  actAs(
    machineId: string,
    role: OrgRole,
    grants: { target: GrantTarget; permissions: string[] }[] = [],
  ): void {
    const m = this.machines.get(machineId);
    if (!m) return;
    m.org_id = FAKE_TEAM.org;
    this.members = this.members.filter((x) => !(x.org === FAKE_TEAM.org && x.user === ME));
    this.members.push({ org: FAKE_TEAM.org, user: ME, role, created_at: now() });
    this.grants = this.grants.filter((g) => !(g.user_id === ME && g.machine_id === machineId));
    for (const g of grants)
      this.grants.push({ org: FAKE_TEAM.org, user_id: ME, machine_id: machineId, ...g });
    this.machines.reconnect(machineId);
  }

  // What the rest of the fake Cloud asks ---------------------------------------------

  /** Ada's role in an org, or null when she isn't in it. */
  roleIn(org: string): OrgRole | null {
    return this.members.find((m) => m.org === org && m.user === ME)?.role ?? null;
  }

  /** The machines Ada can see, with her role and the org's name. */
  visibleMachines(): CloudMachine[] {
    return this.machines
      .all()
      .filter((m) => {
        const role = this.roleIn(m.org_id);
        if (!role) return false;
        return (
          role !== "guest" || this.grants.some((g) => g.user_id === ME && g.machine_id === m.id)
        );
      })
      .map((m) => ({
        ...m,
        role: this.roleIn(m.org_id) ?? "guest",
        org_name: this.orgs.find((o) => o.id === m.org_id)?.name ?? "",
      }));
  }

  /** The perms and role claims of Ada's link token for a machine (null: nothing). */
  tokenClaims(machineId: string): { perms: object; role: string } | null {
    const m = this.machines.get(machineId);
    const role = m ? this.roleIn(m.org_id) : null;
    if (!m || !role) return null;
    if (role === "owner" || role === "admin")
      return { perms: { machine: ["*"], protected: true }, role };
    const machine = new Set<string>(ROLE_PERMS[role]);
    const servers: Record<string, string[]> = {};
    const groups: Record<string, string[]> = {};
    for (const g of this.grants.filter((x) => x.user_id === ME && x.machine_id === machineId)) {
      if (g.target === "machine") for (const p of g.permissions) machine.add(p);
      else if (g.target.startsWith("server:"))
        servers[g.target.slice(7)] = [...(servers[g.target.slice(7)] ?? []), ...g.permissions];
      else if (g.target.startsWith("group:"))
        groups[g.target.slice(6)] = [...(groups[g.target.slice(6)] ?? []), ...g.permissions];
    }
    if (!machine.size && !Object.keys(servers).length && !Object.keys(groups).length) return null;
    return { perms: { machine: [...machine], servers, groups, protected: false }, role };
  }

  /** An organisation Ada alone owns while others are in it (deleting her account would
   *  strand them), by name; or null. */
  soleOwnerOf(): string | null {
    for (const o of this.orgs) {
      if (o.personal) continue;
      const here = this.members.filter((x) => x.org === o.id);
      const owners = here.filter((x) => x.role === "owner");
      if (here.length > 1 && owners.length === 1 && owners[0]?.user === ME) return o.name;
    }
    return null;
  }

  personalOrg(): Org {
    return this.orgs.find((o) => o.personal) as Org;
  }

  log(
    action: string,
    e: { user?: string; machine?: string; target?: string; detail?: string } = {},
  ): void {
    const user = e.user ?? ME;
    this.audit.unshift({
      id: ++this.auditSeq,
      at: now(),
      action,
      user_id: user,
      user_name: this.people[user]?.name ?? null,
      user_avatar_url: this.people[user]?.avatar_url ?? null,
      device_id: "dev_fakethisbrowser",
      device_name: "This browser",
      machine_id: e.machine ?? null,
      target: e.target ?? null,
      ip: "203.0.113.0/24",
      detail: e.detail ?? null,
    });
  }

  // Routes -----------------------------------------------------------------------------

  /** Answers a teams route, or `undefined` when it isn't one. */
  route(
    method: string,
    path: string,
    body: Record<string, unknown>,
    signedIn: () => void,
  ): unknown {
    const [bare, query = ""] = path.split("?");
    const route = `${method} ${bare}`;
    let m: RegExpExecArray | null;

    // An invite's preview needs no sign-in: `POST /v1/invites/lookup { token }`, or (links
    // from before tokens left the path) `GET /v1/invites/<token>`.
    m = /^GET \/v1\/invites\/([^/]+)$/.exec(route);
    if (m || route === "POST /v1/invites/lookup") {
      const inv = this.liveInvite(
        m ? decodeURIComponent(m[1] as string) : String(body.token ?? ""),
      );
      return {
        org: { id: inv.org, name: this.org(inv.org).name },
        role: inv.role,
        inviter: {
          name: inv.created_by_name,
          avatar_url: this.people[inv.by]?.avatar_url ?? null,
        },
        expires_at: inv.expires_at,
      };
    }
    if (
      !/^\/v1\/(orgs|invites|service-accounts|api-tokens)(\/|$)/.test(bare as string) &&
      !/^\/v1\/machines\/[^/]+\/transfer$/.test(bare as string)
    )
      return undefined;
    signedIn();

    if (route === "GET /v1/orgs") return this.orgsList();
    if (route === "POST /v1/orgs") {
      const name = text(body.name, 100);
      const org: Org = { id: `org_${rand()}`, name, personal: false, created_at: now() };
      this.orgs.push(org);
      this.members.push({ org: org.id, user: ME, role: "owner", created_at: now() });
      this.log("org_created", { target: org.id, detail: name });
      return this.orgView(org);
    }
    m = /^POST \/v1\/invites\/([^/]+)\/accept$/.exec(route);
    if (m || route === "POST /v1/invites/accept") {
      const inv = this.liveInvite(
        route === "POST /v1/invites/accept"
          ? String(body.token ?? "")
          : decodeURIComponent(m?.[1] as string),
      );
      if (this.roleIn(inv.org))
        throw new CloudError(409, "already_member", "You're already in this organisation.");
      inv.used = true;
      this.members.push({ org: inv.org, user: ME, role: inv.role, created_at: now() });
      for (const g of inv.grants) this.grants.push({ org: inv.org, user_id: ME, ...g });
      this.log("invite_accepted", { target: inv.id, detail: inv.role });
      return { org: { id: inv.org, name: this.org(inv.org).name }, role: inv.role };
    }
    m = /^POST \/v1\/machines\/([^/]+)\/transfer$/.exec(route);
    if (m) {
      const machine = this.machines.get(m[1] as string);
      if (!machine || !this.roleIn(machine.org_id))
        throw new CloudError(404, "not_found", "No such machine.");
      const to = String(body.org ?? "");
      if (this.roleIn(machine.org_id) !== "owner" || this.roleIn(to) !== "owner")
        throw new CloudError(
          403,
          "forbidden",
          "Only an owner of both organisations can move a machine.",
        );
      machine.org_id = to;
      this.grants = this.grants.filter((g) => g.machine_id !== machine.id);
      this.machines.reconnect(machine.id);
      this.log("machine_transferred", { machine: machine.id, target: to });
      return this.visibleMachines().find((x) => x.id === machine.id);
    }
    m = /^DELETE \/v1\/service-accounts\/([^/]+)$/.exec(route);
    if (m) {
      const sa = this.account(m[1] as string);
      this.accounts = this.accounts.filter((a) => a !== sa);
      this.grants = this.grants.filter((g) => g.user_id !== sa.id);
      this.log("service_account_deleted", { target: sa.id, detail: sa.name });
      return { ok: true };
    }
    m = /^POST \/v1\/service-accounts\/([^/]+)\/tokens$/.exec(route);
    if (m) {
      const sa = this.account(m[1] as string);
      // The client makes the key; Cloud only takes its public half.
      if (!isP256Point(body.public_key))
        throw new CloudError(
          400,
          "bad_request",
          '"public_key" must be a P-256 public key (65 bytes, base64url).',
        );
      const id = `apt_${rand()}`;
      // 90 days unless asked otherwise; null: never.
      const days = body.expires_in_days === undefined ? 90 : body.expires_in_days;
      if (
        days !== null &&
        (typeof days !== "number" || !Number.isInteger(days) || days < 1 || days > 3650)
      )
        throw new CloudError(
          400,
          "bad_request",
          '"expires_in_days" must be a whole number from 1 to 3650, or null for never.',
        );
      const created = now();
      const info = {
        id,
        name: text(body.name ?? "API token", 100, "A token's name"),
        created_by: ME,
        created_by_name: this.people[ME]?.name ?? null,
        created_at: created,
        last_used_at: null,
        expires_at: typeof days === "number" ? created + days * 86_400 : null,
      };
      sa.tokens.push(info);
      this.log("api_token_created", { target: id, detail: `${sa.name}: ${info.name}` });
      return { ...info, token: `rat_${id}.${rand()}${rand()}` };
    }
    m = /^DELETE \/v1\/api-tokens\/([^/]+)$/.exec(route);
    if (m) {
      const id = m[1] as string;
      const sa = this.accounts.find((a) => a.tokens.some((t) => t.id === id));
      if (!sa) throw new CloudError(404, "not_found", "No such token.");
      this.need(sa.org, "admin");
      sa.tokens = sa.tokens.filter((t) => t.id !== id);
      this.log("api_token_revoked", { target: id });
      return { ok: true };
    }

    m = /^(GET|POST|PATCH|PUT|DELETE) \/v1\/orgs\/([^/]+)(?:\/([^/]+)(?:\/([^/]+))?)?$/.exec(route);
    if (!m) throw new CloudError(404, "not_found", `No such endpoint: ${route}`);
    const [, verb, orgId, part, sub] = m as unknown as [string, string, string, string?, string?];
    const org = this.org(orgId);
    const mine = this.roleIn(org.id);
    if (!mine) throw new CloudError(404, "not_found", "No such organisation.");

    if (!part) {
      if (verb === "PATCH") {
        this.need(org.id, "admin");
        org.name = text(body.name, 100);
        this.log("org_renamed", { target: org.id, detail: org.name });
        return this.orgView(org);
      }
      if (verb === "DELETE") {
        this.need(org.id, "owner");
        if (org.personal)
          throw new CloudError(403, "forbidden", "Your personal organisation can't be deleted.");
        if (this.machines.all().some((x) => x.org_id === org.id))
          throw new CloudError(409, "org_not_empty", "Move or unlink its machines first.");
        this.orgs = this.orgs.filter((o) => o !== org);
        this.members = this.members.filter((x) => x.org !== org.id);
        this.invites = this.invites.filter((x) => x.org !== org.id);
        this.log("org_deleted", { target: org.id, detail: org.name });
        return { ok: true };
      }
    }
    if (part === "members") {
      if (verb === "GET" && !sub) return this.membersOf(org.id);
      const target = this.members.find((x) => x.org === org.id && x.user === sub);
      if (!target) throw new CloudError(404, "not_found", "No such member.");
      const owners = this.members.filter((x) => x.org === org.id && x.role === "owner");
      if (verb === "PATCH") {
        const role = roleOf(body.role);
        this.need(org.id, "admin");
        if ((target.role === "owner" || role === "owner") && mine !== "owner")
          throw new CloudError(403, "forbidden", "Only an owner can change an owner.");
        if (target.role === "owner" && role !== "owner" && owners.length === 1)
          throw new CloudError(409, "last_owner", "An organisation needs at least one owner.");
        target.role = role;
        this.dropInvitesBy(org.id, target.user, role);
        if (role !== "owner" && role !== "admin") this.dropTokensBy(org.id, target.user);
        this.reconnectAll(org.id);
        this.log("member_role_changed", { user: ME, target: target.user, detail: role });
        return this.membersOf(org.id).find((x) => x.user_id === target.user);
      }
      if (verb === "DELETE") {
        const self = target.user === ME;
        if (!self) {
          this.need(org.id, "admin");
          if (target.role === "owner" && mine !== "owner")
            throw new CloudError(403, "forbidden", "Only an owner can remove an owner.");
        }
        if (target.role === "owner" && owners.length === 1)
          throw new CloudError(409, "last_owner", "An organisation needs at least one owner.");
        this.members = this.members.filter((x) => x !== target);
        this.dropInvitesBy(org.id, target.user, null);
        this.dropTokensBy(org.id, target.user);
        this.grants = this.grants.filter((g) => !(g.org === org.id && g.user_id === target.user));
        this.reconnectAll(org.id);
        this.log(self ? "member_left" : "member_removed", { target: target.user });
        return { ok: true };
      }
    }
    if (part === "invites") {
      this.need(org.id, "admin");
      if (verb === "GET")
        return this.invites
          .filter((x) => x.org === org.id && !x.used && x.expires_at > now())
          .map(({ org: _o, token: _t, used: _u, by, ...rest }) => ({
            ...rest,
            created_by_name: this.people[by]?.name ?? rest.created_by_name,
            created_by_avatar_url: this.people[by]?.avatar_url ?? null,
          }));
      if (verb === "POST") {
        const role = roleOf(body.role);
        if (role === "owner" && mine !== "owner")
          throw new CloudError(403, "forbidden", "Only an owner can invite an owner.");
        const token = `inv-${rand()}${rand()}`;
        const inv: Invite = {
          id: `inv_${rand()}`,
          org: org.id,
          token,
          used: false,
          by: ME,
          role,
          grants: grantsOf(body.grants),
          created_by_name: this.people[ME]?.name ?? "Ada",
          created_at: now(),
          expires_at: now() + 7 * 86_400,
        };
        this.invites.push(inv);
        this.log("invite_created", { target: inv.id, detail: role });
        // With `email`, Cloud emails the link too (the fake pretends it went).
        let emailed = false;
        if (body.email !== undefined && body.email !== null && body.email !== "") {
          if (!/^\S+@\S+\.\S+$/.test(String(body.email)))
            throw new CloudError(400, "bad_request", "That doesn't look like an email address.");
          emailed = true;
        }
        return {
          id: inv.id,
          url: `https://cloud.raptr.dev/invite#token=${token}`,
          token,
          expires_at: inv.expires_at,
          emailed,
        };
      }
      if (verb === "DELETE" && sub) {
        this.invites = this.invites.filter((x) => !(x.org === org.id && x.id === sub));
        this.log("invite_revoked", { target: sub });
        return { ok: true };
      }
    }
    if (part === "grants") {
      this.need(org.id, "admin");
      const strip = ({ org: _o, ...g }: CloudGrant & { org: string }) => g;
      if (verb === "GET") return this.grants.filter((g) => g.org === org.id).map(strip);
      if (verb === "PUT") {
        const user = String(body.user_id ?? "");
        const machine = String(body.machine_id ?? "");
        const subject =
          this.members.some((x) => x.org === org.id && x.user === user) ||
          this.accounts.some((a) => a.org === org.id && a.id === user);
        if (!subject) throw new CloudError(404, "not_found", "No such member.");
        if (this.machines.get(machine)?.org_id !== org.id)
          throw new CloudError(404, "not_found", "No such machine in this organisation.");
        this.grants = this.grants.filter(
          (g) => !(g.org === org.id && g.user_id === user && g.machine_id === machine),
        );
        for (const g of grantsOf(
          (Array.isArray(body.grants) ? body.grants : []).map((g) => ({
            ...g,
            machine_id: machine,
          })),
        ))
          if (g.permissions.length) this.grants.push({ org: org.id, user_id: user, ...g });
        this.machines.reconnect(machine);
        this.log("grants_changed", { machine, target: user });
        return this.grants.filter((g) => g.org === org.id && g.user_id === user).map(strip);
      }
    }
    if (part === "service-accounts") {
      this.need(org.id, "admin");
      if (verb === "GET")
        return this.accounts
          .filter((a) => a.org === org.id)
          .map(({ org: _o, ...a }) => ({ ...a, tokens: [...a.tokens] }));
      if (verb === "POST") {
        const role = roleOf(body.role);
        if (role === "owner")
          throw new CloudError(400, "bad_request", "A service account can't be an owner.");
        const sa: Account = {
          id: `sva_${rand()}`,
          org: org.id,
          name: text(body.name, 100, "A service account's name"),
          role,
          created_by_name: this.people[ME]?.name ?? null,
          created_at: now(),
          tokens: [],
        };
        this.accounts.push(sa);
        this.log("service_account_created", { target: sa.id, detail: sa.name });
        const { org: _o, ...view } = sa;
        return view;
      }
    }
    if (part === "audit" && verb === "GET") {
      this.need(org.id, "admin");
      const since = Number(new URLSearchParams(query).get("since") ?? 0);
      return this.audit.filter((a) => a.at >= since);
    }
    throw new CloudError(404, "not_found", `No such endpoint: ${route}`);
  }

  // Helpers --------------------------------------------------------------------------

  private orgsList(): CloudOrg[] {
    return this.orgs.filter((o) => this.roleIn(o.id)).map((o) => this.orgView(o));
  }

  private orgView(o: Org): CloudOrg {
    const role = this.roleIn(o.id) ?? "guest";
    const admin = role === "owner" || role === "admin";
    return {
      id: o.id,
      name: o.name,
      personal: o.personal,
      role,
      created_at: o.created_at,
      members: this.members.filter((x) => x.org === o.id).length,
      machines: this.machines.all().filter((x) => x.org_id === o.id).length,
      invites: admin
        ? this.invites.filter((x) => x.org === o.id && !x.used && x.expires_at > now()).length
        : 0,
    };
  }

  private membersOf(org: string): CloudMember[] {
    const role = this.roleIn(org);
    const emails = role === "owner" || role === "admin";
    return this.members
      .filter((x) => x.org === org)
      .map((x) => ({
        user_id: x.user,
        name: this.people[x.user]?.name ?? x.user,
        email: emails ? (this.people[x.user]?.email ?? null) : null,
        avatar_url: this.people[x.user]?.avatar_url ?? null,
        role: x.role,
        created_at: x.created_at,
        you: x.user === ME,
      }));
  }

  private org(id: string): Org {
    const org = this.orgs.find((o) => o.id === id);
    if (!org) throw new CloudError(404, "not_found", "No such organisation.");
    return org;
  }

  private account(id: string): Account {
    const sa = this.accounts.find((a) => a.id === id);
    if (!sa || !this.roleIn(sa.org))
      throw new CloudError(404, "not_found", "No such service account.");
    this.need(sa.org, "admin");
    return sa;
  }

  /** Revokes the API tokens a member made in an org (they left it, or can't manage tokens
   *  there any more), as the real Cloud does. */
  private dropTokensBy(org: string, user: string): void {
    for (const a of this.accounts.filter((x) => x.org === org)) {
      const gone = a.tokens.filter((t) => t.created_by === user);
      if (!gone.length) continue;
      a.tokens = a.tokens.filter((t) => t.created_by !== user);
      for (const t of gone) this.log("api_token_revoked", { target: t.id });
    }
  }

  /** Deletes the invites a member made that their new role (null: gone) can't give. */
  private dropInvitesBy(org: string, user: string, role: OrgRole | null): void {
    if (role === "owner") return;
    this.invites = this.invites.filter(
      (x) => !(x.org === org && x.by === user && (role !== "admin" || x.role === "owner")),
    );
  }

  private liveInvite(token: string): Invite {
    const inv = this.invites.find((x) => x.token === token);
    // Its maker must still be able to give that role.
    const by = inv && this.members.find((x) => x.org === inv.org && x.user === inv.by)?.role;
    const inviterOk = by === "owner" || (by === "admin" && inv?.role !== "owner");
    if (!inv || inv.used || inv.expires_at <= now() || !inviterOk)
      throw new CloudError(
        404,
        "invalid_invite",
        "That invite isn't valid any more. Ask for a new link.",
      );
    return inv;
  }

  /** Ada needs at least `level` in the org. */
  private need(org: string, level: "admin" | "owner"): void {
    const role = this.roleIn(org);
    const ok = level === "owner" ? role === "owner" : role === "owner" || role === "admin";
    if (!ok)
      throw new CloudError(403, "forbidden", "Your role in this organisation can't do that.");
  }

  private reconnectAll(org: string): void {
    for (const m of this.machines.all()) if (m.org_id === org) this.machines.reconnect(m.id);
  }
}

/** A raw P-256 point, base64url (65 bytes, uncompressed). */
function isP256Point(v: unknown): boolean {
  if (typeof v !== "string") return false;
  try {
    const bytes = fromB64url(v);
    return bytes.length === 65 && bytes[0] === 0x04;
  } catch {
    return false;
  }
}

function text(v: unknown, max: number, what = "A name"): string {
  const problem = nameProblem(String(v ?? ""), what, max);
  if (problem) throw new CloudError(400, "bad_request", problem);
  return String(v).normalize("NFC").trim();
}

function roleOf(v: unknown): OrgRole {
  if (v === "owner" || v === "admin" || v === "operator" || v === "viewer" || v === "guest")
    return v;
  throw new CloudError(400, "bad_request", "That isn't a role.");
}

function grantsOf(v: unknown): CloudInviteGrant[] {
  if (v == null) return [];
  if (!Array.isArray(v)) throw new CloudError(400, "bad_request", "grants must be a list.");
  return v.map((g) => {
    const target = String(g?.target ?? "");
    if (!/^(machine|server:.+|group:.+)$/.test(target))
      throw new CloudError(400, "bad_request", "That isn't a grant target.");
    const permissions = (Array.isArray(g?.permissions) ? g.permissions : []).map(String);
    if (permissions.some((p: string) => !fine.has(p)))
      throw new CloudError(400, "bad_request", "That isn't a permission a grant can give.");
    return { machine_id: String(g?.machine_id ?? ""), target: target as GrantTarget, permissions };
  });
}
