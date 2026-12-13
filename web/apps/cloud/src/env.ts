import type { MachineRelay } from "./relay.ts";

export interface Env {
  DB: D1Database;
  MACHINE: DurableObjectNamespace<MachineRelay>;
  /** The Ed25519 signing key: a private JWK or PKCS#8 (a Worker secret). */
  LINK_SIGNING_KEY: string;
  /** This service's public URL, the `iss` of every token (https://api.raptr.dev). */
  CLOUD_URL: string;
  /** The web app's origin(s), comma-separated (https://app.raptr.dev): CORS and passkeys. */
  APP_ORIGIN: string;
  /** The passkey relying party id (raptr.dev). */
  RP_ID: string;
  RP_NAME: string;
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
  Variables: { principal: Principal };
}
