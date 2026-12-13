// Teams (step 3 of decision 0011; decision 0005): what each org role may do on every
// machine of its org, before grants, and the names the app and the fake Cloud share. The
// HTTP shapes are in cloud.ts.
import type { CloudRole } from "./cloud";

/** A role in an organisation (`guest` has only what grants give). */
export type OrgRole = CloudRole;

export const ORG_ROLES: readonly OrgRole[] = ["owner", "admin", "operator", "viewer", "guest"];

/** What each role may do on every machine of the org, before grants (`*`: everything). */
export const ROLE_PERMS: Readonly<Record<OrgRole, readonly string[]>> = {
  owner: ["*"],
  admin: ["*"],
  operator: [
    "status",
    "console.read",
    "console.send",
    "power",
    "files.read",
    "files.write",
    "addons",
    "backups",
  ],
  viewer: ["status", "console.read"],
  guest: [],
};

/** A grant's target: the whole machine, one server, or a sidebar group. */
export type GrantTarget = "machine" | `server:${string}` | `group:${string}`;

/** A grant as an invite carries it. */
export interface CloudInviteGrant {
  machine_id: string;
  target: string;
  permissions: string[];
}
