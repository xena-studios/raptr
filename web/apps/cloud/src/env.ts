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
  userId: string;
  deviceId: string;
  via: "cookie" | "bearer" | "ticket";
  /** The cookie session's id (hash), when signed in through the browser. */
  sessionId?: string;
}

export interface AppEnv {
  Bindings: Env;
  Variables: { principal: Principal };
}
