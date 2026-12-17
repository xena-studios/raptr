import type { MachineRelay } from "./relay.ts";

export interface Env {
  DB: D1Database;
  MACHINE: DurableObjectNamespace<MachineRelay>;
  /** The Ed25519 signing key: a private JWK or PKCS#8 (a Worker secret). */
  LINK_SIGNING_KEY: string;
  /** This service's public URL, the `iss` of every token (https://cloud.raptr.dev). */
  CLOUD_URL: string;
  /** The web app's origin(s), comma-separated: its own, https://cloud.raptr.dev (passkeys, the
   *  links Cloud makes), then any others that get CORS (the Vite dev server). */
  APP_ORIGIN: string;
  /** The passkey relying party id (raptr.dev). */
  RP_ID: string;
  RP_NAME: string;
  // Optional sign-in providers: each is off until its settings are there
  // (docs/link-protocol.md, "Deploying"). OAuth callbacks are
  // `${CLOUD_URL}/v1/auth/oauth/<provider>/callback`.
  /** A GitHub OAuth app's client id (a var) and secret (a secret). */
  GITHUB_CLIENT_ID?: string;
  GITHUB_CLIENT_SECRET?: string;
  /** A Google OAuth client (web application) id and secret. */
  GOOGLE_CLIENT_ID?: string;
  GOOGLE_CLIENT_SECRET?: string;
  /** A Discord application's OAuth2 client id and secret. */
  DISCORD_CLIENT_ID?: string;
  DISCORD_CLIENT_SECRET?: string;
  /** Resend's API key (a secret). Accounts are email-based: without a sender, email
   *  sign-in answers 503 `email_not_configured`. */
  RESEND_API_KEY?: string;
  /** Who emails come from, like `Raptr Cloud <notifications@cloud.raptr.dev>` (a subdomain
   *  verified at Resend, with open and click tracking off). */
  EMAIL_FROM?: string;
  /** Where replies go: a monitored address (support@raptr.dev), never a no-reply one. */
  EMAIL_REPLY_TO?: string;
  /** The whole Cloud's emails a day (a whole number, default 90): kept below the sender's
   *  own quota, with a fifth held for security notices (src/outbox.ts). */
  EMAIL_DAILY_LIMIT?: string;
  /** "1": write emails to the log instead of sending them (tests, local development; a
   *  loopback CLOUD_URL without a sender does the same). */
  EMAIL_DEV_LOG?: string;
}

export interface Principal {
  /** The user, or for an API token its service account (`sva_…`). */
  userId: string;
  /** The device, or for an API token the token (`apt_…`). */
  deviceId: string;
  via: "cookie" | "bearer" | "ticket" | "api_token";
  /** The cookie session's id (hash), when signed in through the browser. */
  sessionId?: string;
  /** API tokens only: true. They reach just the machine list, link tokens and sessions. */
  service?: boolean;
}

export interface AppEnv {
  Bindings: Env;
  Variables: {
    principal: Principal;
    /** When the request came in (unix seconds), before anything was read for it. */
    t0: number;
  };
}
