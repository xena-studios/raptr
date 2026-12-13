// Raptr Cloud in the app: who's signed in, their devices and machines, and signing in and
// out. Cloud is optional: signed out, nothing about it shows beyond Settings → Raptr Cloud.
// Its answers live in this computer's query cache under ["cloud", …]; Cloud sends no
// events, so the machines list (with who's online) refreshes every 30 seconds.
import {
  type CloudDevice,
  CloudError,
  type CloudMachine,
  type CloudMe,
  type DeviceCode,
  isCloudMachine,
  toCloudError,
} from "@raptr/protocol";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { cloudBackend, setKnownMachines, unpin } from "./cloud-api";
import { devicePublicKey, forgetDeviceKey } from "./device-key";
import { forgetMachine } from "./machine";
import { queryClient } from "./queries";

export { cloudBackend };

const api = async () => (await cloudBackend).api;

export const cloudQ = {
  /** Who's signed in (`null`: nobody). */
  me: () =>
    queryOptions({
      queryKey: ["cloud", "me"],
      queryFn: async (): Promise<CloudMe | null> => {
        try {
          return await (await api()).request<CloudMe>("GET", "/v1/me");
        } catch (e) {
          if (toCloudError(e).status === 401) return null;
          throw e;
        }
      },
      retry: false,
    }),
  devices: () =>
    queryOptions({
      queryKey: ["cloud", "devices"],
      queryFn: async () => (await api()).request<CloudDevice[]>("GET", "/v1/devices"),
    }),
  machines: () =>
    queryOptions({
      queryKey: ["cloud", "machines"],
      queryFn: async () => {
        const list = await (await api()).request<CloudMachine[]>("GET", "/v1/machines");
        setKnownMachines(list);
        return list;
      },
      refetchInterval: 30_000,
      staleTime: 10_000,
    }),
  url: () =>
    queryOptions({
      queryKey: ["cloud", "url"],
      queryFn: async () => (await cloudBackend).url(),
    }),
};

/** Who's signed in to Raptr Cloud: the account, `null` when nobody, `undefined` while
 *  it's being asked. */
export function useCloudMe(): CloudMe | null | undefined {
  return useQuery(cloudQ.me(), queryClient).data;
}

const NONE: CloudMachine[] = [];

/** The account's machines (none while signed out). */
export function useCloudMachines(): { list: CloudMachine[]; ready: boolean } {
  const me = useCloudMe();
  const q = useQuery({ ...cloudQ.machines(), enabled: Boolean(me) }, queryClient);
  // Signed out: its machines' connections go.
  useEffect(() => {
    if (me === null) dropCloudMachines();
  }, [me]);
  return { list: me ? (q.data ?? NONE) : NONE, ready: me === null || q.isSuccess || q.isError };
}

/** Forgets every Cloud machine's connection and cache (signed out). */
function dropCloudMachines(): void {
  for (const m of queryClient.getQueryData<CloudMachine[]>(cloudQ.machines().queryKey) ?? [])
    forgetMachine(m.id);
  queryClient.removeQueries({ queryKey: ["cloud", "machines"] });
}

/** Everything about the account, asked again (after signing in or out). */
export async function refreshCloud(): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: ["cloud"] });
}

/** What this browser or computer is called in the devices list. */
export function deviceName(): string {
  if (typeof navigator === "undefined") return "A browser";
  const ua = navigator.userAgent;
  const os = /iPhone/.test(ua)
    ? "iPhone"
    : /iPad/.test(ua)
      ? "iPad"
      : /Android/.test(ua)
        ? "Android"
        : /Mac/.test(ua)
          ? "Mac"
          : /Windows/.test(ua)
            ? "Windows"
            : /Linux/.test(ua)
              ? "Linux"
              : "";
  const browser = /Edg\//.test(ua)
    ? "Edge"
    : /Firefox\//.test(ua)
      ? "Firefox"
      : /Chrome\//.test(ua)
        ? "Chrome"
        : /Safari\//.test(ua)
          ? "Safari"
          : "A browser";
  return os ? `${browser} on ${os}` : browser;
}

const DEVICE_KEY = "raptr.cloud.device";

function savedDevice(): string | null {
  try {
    return localStorage.getItem(DEVICE_KEY);
  } catch {
    return null;
  }
}

function saveDevice(id: string | null): void {
  try {
    if (id) localStorage.setItem(DEVICE_KEY, id);
    else localStorage.removeItem(DEVICE_KEY);
  } catch {
    // Not remembered: the next sign-in is a new device.
  }
}

/** Runs the browser's passkey prompt (the made-up Cloud needs none). */
async function passkey(kind: "register" | "login", options: unknown): Promise<unknown> {
  if ((await cloudBackend).kind === "fake") return { id: "fake", type: "public-key" };
  const { startAuthentication, startRegistration } = await import("@simplewebauthn/browser");
  try {
    return kind === "register"
      ? await startRegistration({ optionsJSON: options as never })
      : await startAuthentication({ optionsJSON: options as never });
  } catch (e) {
    const name = (e as { name?: string }).name;
    if (name === "NotAllowedError" || name === "AbortError")
      throw new CloudError(0, "cancelled", "Signing in was cancelled.");
    throw e;
  }
}

/** Signs in with a passkey (the web app; the desktop app signs in through the browser). */
export async function signIn(): Promise<void> {
  const cloud = await api();
  const { flow_id, options } = await cloud.request<{ flow_id: string; options: unknown }>(
    "POST",
    "/v1/auth/login/options",
    {},
  );
  const response = await passkey("login", options);
  const device = savedDevice();
  const r = await cloud.request<{ device_id: string }>("POST", "/v1/auth/login/verify", {
    flow_id,
    response,
    ...(device ? { device_id: device } : {}),
    device: { name: deviceName(), public_key: await devicePublicKey() },
  });
  saveDevice(r.device_id);
  await refreshCloud();
}

/** Makes an account with a new passkey, and signs in. */
export async function signUp(name: string, email?: string): Promise<void> {
  const cloud = await api();
  const { flow_id, options } = await cloud.request<{ flow_id: string; options: unknown }>(
    "POST",
    "/v1/auth/register/options",
    { name, ...(email ? { email } : {}) },
  );
  const response = await passkey("register", options);
  const r = await cloud.request<{ device_id: string }>("POST", "/v1/auth/register/verify", {
    flow_id,
    response,
    passkey_name: deviceName(),
    device: { name: deviceName(), public_key: await devicePublicKey() },
  });
  saveDevice(r.device_id);
  await refreshCloud();
}

/** Signs out: Cloud revokes this device, and its machines' connections go. */
export async function signOut(): Promise<void> {
  const backend = await cloudBackend;
  try {
    if (backend.kind === "desktop") {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("cloud_sign_out");
    } else await backend.api.request("POST", "/v1/auth/logout", {});
  } catch (e) {
    // Already signed out there: carry on here.
    if (toCloudError(e).status !== 401) throw e;
  }
  if (backend.kind !== "desktop") {
    saveDevice(null);
    await forgetDeviceKey();
  }
  dropCloudMachines();
  queryClient.setQueryData(cloudQ.me().queryKey, null);
  await refreshCloud();
}

/** Revokes another device (or this one, which signs out). */
export async function revokeDevice(id: string): Promise<void> {
  const me = queryClient.getQueryData<CloudMe | null>(cloudQ.me().queryKey);
  if (me && me.device_id === id) return signOut();
  await (await api()).request("DELETE", `/v1/devices/${encodeURIComponent(id)}`);
  await queryClient.invalidateQueries({ queryKey: ["cloud", "devices"] });
}

/** Adds the machine showing `code` to the account. */
export async function claimCode(code: string, name?: string): Promise<CloudMachine> {
  const machine = await (await api()).request<CloudMachine>("POST", "/v1/pair/claim", {
    code,
    ...(name ? { name } : {}),
  });
  await queryClient.invalidateQueries({ queryKey: ["cloud", "machines"] });
  return machine;
}

export interface PendingSignIn {
  name: string;
  created_at: number;
  ip: string | null;
  location: string | null;
}

/** What's asking to sign in with this code, before it's approved. */
export async function lookUpDevice(code: string): Promise<PendingSignIn> {
  return (await api()).request<PendingSignIn>("POST", "/v1/device/lookup", { user_code: code });
}

/** Approves (or declines) a desktop's sign-in by its code. */
export async function approveDevice(
  code: string,
  deny = false,
): Promise<{ name: string; approved: boolean }> {
  const r = await (await api()).request<{ name: string; approved: boolean }>(
    "POST",
    "/v1/device/approve",
    { user_code: code, ...(deny ? { deny: true } : {}) },
  );
  await queryClient.invalidateQueries({ queryKey: ["cloud", "devices"] });
  return r;
}

/** Renames a Cloud machine. */
export async function renameCloudMachine(id: string, name: string): Promise<void> {
  await (await api()).request("PATCH", `/v1/machines/${encodeURIComponent(id)}`, { name });
  await queryClient.invalidateQueries({ queryKey: ["cloud", "machines"] });
}

/** Unlinks a Cloud machine: it leaves the account, and forgets its link. */
export async function unlinkCloudMachine(id: string): Promise<void> {
  await (await api()).request("DELETE", `/v1/machines/${encodeURIComponent(id)}`);
  forgetMachine(id);
  unpin(id);
  await queryClient.invalidateQueries({ queryKey: ["cloud", "machines"] });
}

/** Changes the Cloud URL (self-hosting); signs out of the old one first. */
export async function setCloudUrl(url: string): Promise<void> {
  const backend = await cloudBackend;
  const me = queryClient.getQueryData<CloudMe | null>(cloudQ.me().queryKey);
  if (me) await signOut().catch(() => {});
  await backend.setUrl(url.trim());
  await refreshCloud();
}

// Desktop sign-in (RFC 8628): Rust asks Cloud for a code, opens the browser, and polls.

export type DesktopSignIn = Pick<
  DeviceCode,
  "user_code" | "verification_uri_complete" | "expires_in"
>;

/** Starts signing in the desktop app through the system browser. */
export async function startDesktopSignIn(): Promise<DesktopSignIn> {
  const backend = await cloudBackend;
  if (backend.kind === "fake") {
    // The made-up Cloud approves at once, after a moment.
    const code = await backend.api.request<DeviceCode>("POST", "/v1/device/code", {});
    setTimeout(() => {
      if (backend.fake) backend.fake.signedIn = true;
      void refreshCloud();
    }, 1500);
    return code;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<DesktopSignIn>("cloud_sign_in_start");
}

/** Stops waiting for the browser. */
export async function cancelDesktopSignIn(): Promise<void> {
  const backend = await cloudBackend;
  if (backend.kind !== "desktop") return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("cloud_sign_in_cancel");
}

/** The desktop's sign-in finished (Rust's `cloud-changed` event): ask again who it is. */
export function watchDesktopCloud(): void {
  void cloudBackend.then(async (b) => {
    if (b.kind !== "desktop") return;
    const { listen } = await import("@tauri-apps/api/event");
    void listen("cloud-changed", () => void refreshCloud());
  });
}

/** Whether a route's machine id is Raptr Cloud's. */
export { isCloudMachine };
