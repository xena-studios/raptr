// How the app reaches Raptr Cloud, decided once at startup:
// - the web app (cloud.raptr.dev) calls the API with fetch and its session cookie, and runs
//   each machine's session itself (the `websocket` transport, end-to-end in WebCrypto);
// - the desktop app asks Rust, which holds the device token and key in the data folder
//   (0600) and runs the sessions there, so neither ever enters the web view;
// - dev mode and e2e use the made-up Cloud (@raptr/protocol/fake).
// Nothing here imports the query cache, so lib/raptr.ts can build machines from it.
import {
  type CloudApi,
  CloudError,
  type CloudMachine,
  type CloudSessionSource,
  DEFAULT_CLOUD_URL,
  type HttpMethod,
  httpCloud,
  SessionStop,
  toCloudError,
  wsUrl,
} from "@raptr/protocol";
import type { FakeCloud } from "@raptr/protocol/fake";
import { deviceKeyPair, devicePublicKey } from "./device-key";
import { inDesktop, usingFake, webBuild } from "./mode";

export interface CloudBackend {
  kind: "web" | "desktop" | "fake";
  api: CloudApi;
  /** The Cloud URL in use. */
  url(): Promise<string>;
  /** Whether the Cloud URL can be changed here (not in the web app: its CSP names one). */
  canSetUrl: boolean;
  setUrl(url: string): Promise<void>;
  /** What the web view's own sessions need (`null` on the desktop: Rust runs them). */
  source: CloudSessionSource | null;
  /** The made-up Cloud, in dev mode and e2e. */
  fake?: FakeCloud;
}

const URL_KEY = "raptr.cloud.url";
const PINS_KEY = "raptr.cloud.pins";

/** The machines last listed, for their keys (lib/cloud.ts keeps it fresh). */
let known: CloudMachine[] = [];
export function setKnownMachines(list: CloudMachine[]): void {
  known = list;
}

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string | null): void {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Not remembered.
  }
}

/** The web view's Cloud URL: the build's (cloud.raptr.dev, or a self-hoster's), or in dev a
 *  saved one (to try against `pnpm cloud`). */
function webUrl(): string {
  const built = (import.meta.env.VITE_RAPTR_CLOUD_URL as string | undefined) || DEFAULT_CLOUD_URL;
  // The web app is served by Raptr Cloud itself: its API is this origin.
  if (webBuild && import.meta.env.PROD)
    return typeof location === "undefined" ? built : location.origin;
  return read(URL_KEY) || built;
}

/**
 * The machine's Ed25519 key, pinned the first time this browser saw it: a Cloud that later
 * hands out another key for the same machine (re-linked, or a hostile relay) is refused
 * until the machine is removed and added again.
 */
async function pinnedKey(api: CloudApi, machine: string): Promise<string> {
  let m = known.find((x) => x.id === machine);
  if (!m) {
    known = await api.request<CloudMachine[]>("GET", "/v1/machines");
    m = known.find((x) => x.id === machine);
  }
  if (!m) throw new SessionStop("This machine isn't in your Raptr Cloud account any more.");
  const pins = pinsOf();
  const pin = pins[machine];
  if (pin && pin !== m.public_key)
    throw new SessionStop(
      "This machine's key changed since it was linked, so Raptr didn't connect. If you linked it again, remove it here and add it back.",
    );
  if (!pin) {
    pins[machine] = m.public_key;
    write(PINS_KEY, JSON.stringify(pins));
  }
  return m.public_key;
}

function pinsOf(): Record<string, string> {
  try {
    return JSON.parse(read(PINS_KEY) ?? "{}") as Record<string, string>;
  } catch {
    return {};
  }
}

/** Forgets a machine's pinned key (it was removed). */
export function unpin(machine: string): void {
  const pins = pinsOf();
  delete pins[machine];
  write(PINS_KEY, JSON.stringify(pins));
}

function webSource(api: CloudApi, base: () => string): CloudSessionSource {
  return {
    sessionUrl: async (machine) => {
      const { ticket } = await api.request<{ ticket: string }>(
        "POST",
        `/v1/machines/${encodeURIComponent(machine)}/ticket`,
      );
      return wsUrl(
        base(),
        `/v1/machines/${encodeURIComponent(machine)}/session?ticket=${encodeURIComponent(ticket)}`,
      );
    },
    token: (machine) =>
      api.request("POST", `/v1/machines/${encodeURIComponent(machine)}/token`, {}),
    deviceKey: async () => (await deviceKeyPair()).privateKey,
    machineKey: (machine) => pinnedKey(api, machine),
  };
}

const unauthorized = new Set<() => void>();

/** Any Cloud call answered 401 (the session ended: revoked, expired, signed out
 *  elsewhere). lib/cloud.ts asks again who's signed in. */
export function onUnauthorized(listener: () => void): () => void {
  unauthorized.add(listener);
  return () => {
    unauthorized.delete(listener);
  };
}

function heard(e: unknown): void {
  if (toCloudError(e).status === 401) for (const l of unauthorized) l();
}

/** The API, telling the listeners about a 401. Asking who's signed in is left out: it
 *  answers 401 when nobody is, and that's its answer, not news. */
function watched(api: CloudApi): CloudApi {
  const check = (method: HttpMethod, path: string) => (e: unknown) => {
    if (!(method === "GET" && path === "/v1/me")) heard(e);
    throw e;
  };
  return {
    request: <T>(method: HttpMethod, path: string, body?: object) =>
      api.request<T>(method, path, body).catch(check(method, path)),
    upload: <T>(method: HttpMethod, path: string, body: Blob, type: string) =>
      api.upload<T>(method, path, body, type).catch(check(method, path)),
  };
}

/** `?cloud` starts the made-up Cloud signed in (dev mode); e2e signs in through the page.
 *  Read now, before main.tsx moves a /pair or /device link's query into the hash.
 *  (`location` is missing in unit tests, which run in Node.) */
const startSignedIn =
  typeof location !== "undefined" && new URLSearchParams(location.search).has("cloud");

// Spelled out (not imported) so the web app's bundler drops the fake Cloud (lib/raptr.ts).
const fakeShips = !(import.meta.env.VITE_RAPTR_WEB === "1" && import.meta.env.PROD);

async function load(): Promise<CloudBackend> {
  if (fakeShips && usingFake) return loadFake();
  return inDesktop ? desktopBackend() : webBackend();
}

/** The made-up Cloud (dev mode and e2e; never in the web app's build). */
async function loadFake(): Promise<CloudBackend> {
  const { FakeCloud } = await import("@raptr/protocol/fake");
  const fake = new FakeCloud();
  const api = watched(offlineLikeFetch(fake));
  // Signed in already: as if this browser signed in, with its key registered.
  if (startSignedIn)
    await fake.request("POST", "/v1/auth/login/verify", {
      device: { public_key: await devicePublicKey() },
    });
  const source = fake.sessionSource(async () => (await deviceKeyPair()).privateKey);
  return {
    kind: "fake",
    api,
    url: async () => webUrl(),
    canSetUrl: true,
    setUrl: async (url) => write(URL_KEY, url || null),
    // Its sessions ask the made-up Cloud directly; a 401 there is heard too.
    source: {
      ...source,
      sessionUrl: (m) =>
        source.sessionUrl(m).catch((e: unknown) => {
          heard(e);
          throw e;
        }),
      machineKey: (m) => pinnedKey(api, m),
    },
    fake,
  };
}

/** The made-up Cloud, unreachable while the browser says it's offline, as fetch would be
 *  (e2e takes the page offline this way). */
function offlineLikeFetch(api: CloudApi): CloudApi {
  const reachable = () => {
    if (typeof navigator !== "undefined" && !navigator.onLine)
      throw new CloudError(0, "network", "Couldn't reach Raptr Cloud. Check your connection.");
  };
  return {
    request: async <T>(method: HttpMethod, path: string, body?: object) => {
      reachable();
      return api.request<T>(method, path, body);
    },
    upload: async <T>(method: HttpMethod, path: string, body: Blob, type: string) => {
      reachable();
      return api.upload<T>(method, path, body, type);
    },
  };
}

async function desktopBackend(): Promise<CloudBackend> {
  const { invoke } = await import("@tauri-apps/api/core");
  const api: CloudApi = watched({
    async request<T>(method: HttpMethod, path: string, body?: object): Promise<T> {
      try {
        return await invoke<T>("cloud_request", { method, path, body: body ?? null });
      } catch (e) {
        throw toCloudError(e);
      }
    },
    // Raw bytes (a picture): Rust adds the token and sends them as they are.
    async upload<T>(method: HttpMethod, path: string, body: Blob, contentType: string): Promise<T> {
      const bytes = new Uint8Array(await body.arrayBuffer());
      try {
        return await invoke<T>("cloud_upload", bytes, {
          headers: {
            "Raptr-Method": method,
            "Raptr-Path": path,
            "Raptr-Content-Type": contentType,
          },
        });
      } catch (e) {
        throw toCloudError(e);
      }
    },
  });
  return {
    kind: "desktop",
    api,
    url: () => invoke<string>("cloud_url"),
    canSetUrl: true,
    setUrl: (url) => invoke("cloud_set_url", { url }),
    source: null,
  };
}

async function webBackend(): Promise<CloudBackend> {
  const base = webUrl();
  const api = watched(httpCloud(base));
  return {
    kind: "web",
    api,
    url: async () => webUrl(),
    canSetUrl: !(webBuild && import.meta.env.PROD),
    setUrl: async (url) => {
      write(URL_KEY, url || null);
      location.reload();
    },
    source: webSource(api, webUrl),
  };
}

/** How the app reaches Raptr Cloud (decided once, lazily). */
export const cloudBackend: Promise<CloudBackend> = load();
