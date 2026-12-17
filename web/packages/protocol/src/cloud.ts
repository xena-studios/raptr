// Raptr Cloud's HTTP API (docs/link-protocol.md, "HTTP API"), as the app uses it: who's
// signed in, their devices and machines, pairing codes, desktop sign-in, and the tickets
// and link tokens a `websocket` session needs. One small interface, `CloudApi`, so the
// browser (fetch with the session cookie), the desktop (Rust, with the device token) and
// the fake Cloud all look the same to the screens.

export const DEFAULT_CLOUD_URL = "https://cloud.raptr.dev";

export type HttpMethod = "GET" | "POST" | "PUT" | "PATCH" | "DELETE";

/** Something that answers Cloud API calls. `path` is under the Cloud URL, like `/v1/me`. */
export interface CloudApi {
  request<T>(method: HttpMethod, path: string, body?: object): Promise<T>;
  /** Sends raw bytes (`PUT /v1/me/avatar`): the browser with fetch, the desktop through
   *  Rust's `cloud_upload`. */
  upload<T>(method: HttpMethod, path: string, body: Blob, contentType: string): Promise<T>;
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
  const send = async <T>(
    method: HttpMethod,
    path: string,
    body: BodyInit | undefined,
    contentType: string | undefined,
  ): Promise<T> => {
    let res: Response;
    try {
      res = await fetchImpl(`${base}${path}`, {
        method,
        credentials: "include",
        headers: {
          ...(method === "GET" ? {} : { "X-Raptr": "1" }),
          ...(contentType ? { "Content-Type": contentType } : {}),
        },
        body,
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
  };
  return {
    request: <T>(method: HttpMethod, path: string, body?: object) =>
      send<T>(
        method,
        path,
        body ? JSON.stringify(body) : undefined,
        body ? "application/json" : undefined,
      ),
    upload: <T>(method: HttpMethod, path: string, body: Blob, contentType: string) =>
      send<T>(method, path, body, contentType),
  };
}

/** The WebSocket address of a Cloud URL (`https://` becomes `wss://`). */
export function wsUrl(baseUrl: string, path: string): string {
  return `${baseUrl.replace(/\/+$/, "").replace(/^http/, "ws")}${path}`;
}

// The shapes the app reads ---------------------------------------------------------------

export interface CloudMe {
  /** An account is its email: always there, always verified. */
  user: {
    id: string;
    /** The display name (1–60 characters), shown to teammates. */
    name: string;
    email: string;
    created_at: number;
    /** The picture Raptr Cloud keeps (`/v1/avatars/<id>?v=<hash>`, or absolute), or null:
     *  the app then shows initials. */
    avatar_url: string | null;
  };
  org: { id: string; name: string; role: string };
  device_id: string;
  /** Passkeys sign in on their own, and are a second factor for the other ways in. */
  passkeys: { id: string; name: string; created_at: number; last_used_at: number | null }[];
  /** Accounts at GitHub, Google or Discord that sign in to this one. */
  identities: CloudIdentity[];
  /** Whether the authenticator app is set up. */
  totp: boolean;
  /** 2FA is on: a passkey or the authenticator app. Email-link and provider sign-ins then
   *  finish with one of them (or a recovery code). */
  two_factor: boolean;
  recovery_codes_left: number;
}

export type CloudProvider = "github" | "google" | "discord";

export interface CloudIdentity {
  provider: CloudProvider;
  /** The provider's verified email, if it gave one. */
  email: string | null;
  /** The provider's picture as seen at sign-in, to offer "Use my GitHub picture" (Cloud
   *  copies it; the app never shows this URL itself). */
  avatar_url: string | null;
  created_at: number;
  last_used_at: number | null;
}

/** `GET /v1/auth/methods`: the ways in this Cloud offers. */
export interface CloudSignInMethods {
  passkey: boolean;
  github: boolean;
  google: boolean;
  discord: boolean;
  email: boolean;
}

/** A sign-in that went through: or, with 2FA on, the second step's flow id. */
export type CloudSignInResult = { user_id: string; device_id: string } | { mfa: string };

/** `POST /v1/auth/mfa/options`: what the second step can take for this account, and the
 *  WebAuthn options when it has a passkey. */
export interface CloudSecondStep {
  passkey: boolean;
  totp: boolean;
  recovery: boolean;
  options: unknown | null;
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
  /** The machine's org's name (Cloud sends it from step 3 on). */
  org_name?: string;
}

// Teams (step 3) ------------------------------------------------------------------------

/** A role in an org. `guest` has only what grants give. */
export type CloudRole = "owner" | "admin" | "operator" | "viewer" | "guest";

export interface CloudOrg {
  id: string;
  name: string;
  personal: boolean;
  role: CloudRole;
  created_at: number;
  /** Counts; `invites` is pending invites, 0 for anyone but owners and admins. */
  members: number;
  machines: number;
  invites: number;
}

export interface CloudMember {
  user_id: string;
  name: string;
  /** Only owners and admins see emails; `null` for everyone else. */
  email: string | null;
  avatar_url: string | null;
  role: CloudRole;
  created_at: number;
  you: boolean;
}

/** A grant: `target` is `machine`, `server:<id>` or `group:<name>`. */
export interface CloudGrant {
  /** A user, or a service account (`sva_…`). */
  user_id: string;
  machine_id: string;
  target: string;
  permissions: string[];
}

export interface CloudInvite {
  id: string;
  role: CloudRole;
  grants: { machine_id: string; target: string; permissions: string[] }[];
  created_by_name: string | null;
  created_by_avatar_url?: string | null;
  created_at: number;
  expires_at: number;
}

/** `POST /orgs/:id/invites`: the link, shown once. */
export interface CloudInviteCreated {
  id: string;
  url: string;
  token: string;
  expires_at: number;
  /** Sent with `email`: whether Raptr Cloud emailed the link (false: share it by hand). */
  emailed?: boolean;
}

/** `POST /invites/lookup { token }`, before signing in. */
export interface CloudInvitePreview {
  org: { id: string; name: string };
  role: CloudRole;
  inviter: { name: string; avatar_url?: string | null };
  expires_at: number;
}

export interface CloudApiToken {
  id: string;
  name: string;
  /** Who made it (a user id) and their name: null for a token made before Cloud kept
   *  that, or whose maker deleted their account. It stops working when its maker leaves
   *  the org or drops below admin. */
  created_by?: string | null;
  created_by_name?: string | null;
  created_at: number;
  last_used_at: number | null;
  expires_at: number | null;
}

/** `POST /service-accounts/:id/tokens { name?, expires_in_days?, public_key }`: it expires
 *  in 90 days unless `expires_in_days` says otherwise (`null`: never). `token` is
 *  `rat_<id>.<secret>`: the client appends `.<key>` (the private half of the key it made,
 *  see `newApiTokenKey()`) and shows the full token once. */
export interface CloudApiTokenCreated {
  id: string;
  name: string;
  token: string;
  created_by?: string | null;
  created_by_name?: string | null;
  created_at: number;
  expires_at: number | null;
}

export interface CloudServiceAccount {
  id: string;
  name: string;
  role: Exclude<CloudRole, "owner">;
  /** Who created it (`null` if they've deleted their account). */
  created_by_name: string | null;
  created_at: number;
  tokens: CloudApiToken[];
}

/** One audit log row; `ip` is a prefix (IPv4 /24, IPv6 /64). */
export interface CloudAuditEntry {
  id: number;
  at: number;
  action: string;
  user_id: string | null;
  user_name: string | null;
  user_avatar_url?: string | null;
  device_id: string | null;
  device_name: string | null;
  machine_id: string | null;
  target: string | null;
  ip: string | null;
  detail: string | null;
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
