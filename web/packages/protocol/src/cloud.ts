// Raptr Cloud's HTTP API (docs/link-protocol.md, "HTTP API"), as the app uses it: who's
// signed in, their devices and machines, pairing codes, desktop sign-in, and the tickets
// and link tokens a `websocket` session needs. One small interface, `CloudApi`, so the
// browser (fetch with the session cookie), the desktop (Rust, with the device token) and
// the fake Cloud all look the same to the screens.

export const DEFAULT_CLOUD_URL = "https://api.raptr.dev";

export type HttpMethod = "GET" | "POST" | "PATCH" | "PUT" | "DELETE";

/** Something that answers Cloud API calls. `path` is under the Cloud URL, like `/v1/me`. */
export interface CloudApi {
  request<T>(method: HttpMethod, path: string, body?: object): Promise<T>;
}

/** A Cloud API call failed: `code` is the API's `error` (`unauthorized`, `invalid_code`, …),
 *  or `network` when Cloud couldn't be reached. */
export class CloudError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    /** Seconds to wait, from `Retry-After` (rate limits). */
    readonly retryAfter: number | null = null,
  ) {
    super(message);
    this.name = "CloudError";
  }

  get signedOut(): boolean {
    return this.status === 401;
  }
}

/** Turns an error body (or anything thrown) into a CloudError. */
export function toCloudError(error: unknown): CloudError {
  if (error instanceof CloudError) return error;
  if (error && typeof error === "object" && "code" in error && "status" in error) {
    const e = error as { status: unknown; code: unknown; message?: unknown; retry_after?: unknown };
    return new CloudError(
      Number(e.status),
      String(e.code),
      String(e.message ?? e.code),
      typeof e.retry_after === "number" ? e.retry_after : null,
    );
  }
  return new CloudError(
    0,
    "network",
    error instanceof Error ? error.message : "Couldn't reach Raptr Cloud.",
  );
}

/** The browser's way in: fetch with the session cookie (`credentials: include`) and the
 *  `X-Raptr: 1` header every mutating request needs. */
export function httpCloud(baseUrl: string, fetchImpl: typeof fetch = fetch): CloudApi {
  const base = baseUrl.replace(/\/+$/, "");
  return {
    async request<T>(method: HttpMethod, path: string, body?: object): Promise<T> {
      let res: Response;
      try {
        res = await fetchImpl(`${base}${path}`, {
          method,
          credentials: "include",
          headers: {
            ...(method === "GET" ? {} : { "X-Raptr": "1" }),
            ...(body ? { "Content-Type": "application/json" } : {}),
          },
          body: body ? JSON.stringify(body) : undefined,
        });
      } catch {
        throw new CloudError(0, "network", "Couldn't reach Raptr Cloud. Check your connection.");
      }
      const text = await res.text();
      let json: unknown = null;
      try {
        json = text ? JSON.parse(text) : null;
      } catch {
        // Not JSON: a proxy's error page, say.
      }
      if (!res.ok) {
        const e = (json ?? {}) as { error?: string; message?: string };
        const retry = Number(res.headers.get("Retry-After"));
        throw new CloudError(
          res.status,
          e.error ?? "internal",
          e.message ?? `Raptr Cloud answered ${res.status}.`,
          Number.isFinite(retry) && retry > 0 ? retry : null,
        );
      }
      return json as T;
    },
  };
}

/** The WebSocket address of a Cloud URL (`https://` becomes `wss://`). */
export function wsUrl(baseUrl: string, path: string): string {
  return `${baseUrl.replace(/\/+$/, "").replace(/^http/, "ws")}${path}`;
}

// The shapes the app reads ---------------------------------------------------------------

export interface CloudMe {
  user: { id: string; name: string; email: string | null; created_at: number };
  org: { id: string; name: string; role: string };
  device_id: string;
  passkeys: { id: string; name: string; created_at: number; last_used_at: number | null }[];
}

export interface CloudDevice {
  id: string;
  name: string;
  kind: "web" | "desktop";
  key_id: string | null;
  created_at: number;
  last_used_at: number | null;
  current: boolean;
}

export interface CloudMachine {
  id: string;
  org_id: string;
  name: string;
  os: string;
  arch: string;
  version: string;
  /** The machine's Ed25519 key (base64url), which signs its end-to-end hello. */
  public_key: string;
  online: boolean;
  last_seen: number | null;
  created_at: number;
  role: string;
  /** The name of the organisation it belongs to. */
  org_name?: string;
}

export interface CloudToken {
  token: string;
  expires_at: number;
  expires_in: number;
}

export interface DeviceCode {
  device_code: string;
  user_code: string;
  verification_uri: string;
  verification_uri_complete: string;
  expires_in: number;
  interval: number;
}

// Teams (step 3 of decision 0011; decision 0005) ------------------------------------------

/** A role in an organisation. `guest` has only what grants give. */
export type OrgRole = "owner" | "admin" | "operator" | "viewer" | "guest";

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

export interface CloudOrg {
  id: string;
  name: string;
  personal: boolean;
  /** Your role in it. */
  role: OrgRole;
  created_at: number;
  /** How many members, machines and pending invites (invites: 0 unless you're an owner or admin). */
  members: number;
  machines: number;
  invites: number;
}

export interface CloudMember {
  user_id: string;
  name: string;
  email: string | null;
  role: OrgRole;
  created_at: number;
  /** It's you. */
  you: boolean;
}

export interface CloudInviteGrant {
  machine_id: string;
  target: GrantTarget;
  permissions: string[];
}

export interface CloudInvite {
  id: string;
  role: OrgRole;
  grants: CloudInviteGrant[];
  created_by_name: string;
  created_at: number;
  expires_at: number;
}

/** A new invite: its link, shown to the one who made it. */
export interface CloudNewInvite {
  id: string;
  url: string;
  token: string;
  expires_at: number;
}

/** What an invite link is for, before it's accepted (no sign-in needed). */
export interface CloudInvitePreview {
  org: { id: string; name: string };
  role: OrgRole;
  inviter: { name: string };
  expires_at: number;
}

/** One subject's (a member's or a service account's) grant on a machine. */
export interface CloudGrant {
  user_id: string;
  machine_id: string;
  target: GrantTarget;
  permissions: string[];
}

export interface CloudApiTokenInfo {
  id: string;
  name: string;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
}

export interface CloudServiceAccount {
  id: string;
  name: string;
  role: Exclude<OrgRole, "owner">;
  created_at: number;
  tokens: CloudApiTokenInfo[];
}

/** A new API token: `token` is shown this once. */
export interface CloudNewApiToken {
  id: string;
  name: string;
  token: string;
  created_at: number;
  expires_at: number | null;
}

export interface CloudAuditEntry {
  id: string;
  at: number;
  action: string;
  user_id: string | null;
  user_name: string | null;
  device_id: string | null;
  device_name: string | null;
  machine_id: string | null;
  target: string | null;
  /** The address it came from, shortened (IPv4 /24, IPv6 /64). */
  ip: string | null;
  detail: string | null;
}

/** Codes people type: 8 characters, shown `ABCD-EFGH`; case, spaces and dashes don't matter. */
export function normalizeCode(input: string): string {
  const raw = input.toUpperCase().replace(/[\s-]/g, "");
  return raw.length === 8 ? `${raw.slice(0, 4)}-${raw.slice(4)}` : raw;
}

/** Whether a typed code could be one (the right length and alphabet). */
export function looksLikeCode(input: string): boolean {
  return /^[ABCDEFGHJKMNPQRSTUVWXYZ23456789]{4}-[ABCDEFGHJKMNPQRSTUVWXYZ23456789]{4}$/.test(
    normalizeCode(input),
  );
}

/** Cloud machine ids hold an underscore (`mch_…`); machines added over SSH never do (their
 *  ids are lowercase letters, digits and dashes), so the two can share `/m/<id>` routes. */
export function isCloudMachine(id: string): boolean {
  return id.includes("_");
}
