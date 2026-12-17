// Raptr Cloud in the app: who's signed in, their devices and machines, and signing in and
// out. Cloud is optional: signed out, nothing about it shows beyond Settings → Raptr Cloud.
// Its answers live in this computer's query cache under ["cloud", …]; Cloud sends no
// events, so the machines list (with who's online) refreshes every 30 seconds.
import {
  type CloudDevice,
  CloudError,
  type CloudMachine,
  type CloudMe,
  type CloudProvider,
  type CloudSecondStep,
  type CloudSignInMethods,
  type CloudSignInResult,
  nameProblem as checkName,
  type DeviceCode,
  isCloudMachine,
  toCloudError,
} from "@raptr/protocol";
import { queryOptions, useQuery } from "@tanstack/react-query";
import { useEffect } from "react";
import { cloudBackend, onUnauthorized, setKnownMachines, unpin } from "./cloud-api";
import { devicePublicKey, forgetDeviceKey } from "./device-key";
import { forgetMachine } from "./machine";
import { webBuild } from "./mode";
import { squarePicture } from "./picture";
import { queryClient } from "./queries";
import { leaveSettings, openSettings } from "./settings-modal";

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
      // Asked even offline (the default would pause it, and the web app would wait
      // forever): it fails at once, and the app says it's offline (components/offline.tsx).
      networkMode: "always",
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
  /** The ways in this Cloud offers (passkeys always; the rest when it's set up for them). */
  methods: () =>
    queryOptions({
      queryKey: ["cloud", "methods"],
      queryFn: async () => (await api()).request<CloudSignInMethods>("GET", "/v1/auth/methods"),
      staleTime: 5 * 60_000,
    }),
};

// A 401 from any Cloud call means the session ended (expired, revoked, signed out
// elsewhere): ask again who's signed in, so the app shows signing in rather than machines
// stuck reconnecting.
onUnauthorized(() => {
  void queryClient.invalidateQueries({ queryKey: ["cloud", "me"] });
});

/** A session that ended: sign in again (the web app's sign-in screen, the desktop's
 *  Settings → Raptr Cloud). */
export function signInAgain(): void {
  void queryClient.invalidateQueries({ queryKey: ["cloud", "me"] });
  if (webBuild) void import("@/router").then(({ router }) => router.navigate({ to: "/signin" }));
  else openSettings("cloud");
}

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

/** Signs in with a passkey alone (the web app; the desktop app signs in through the
 *  browser). No second step: a passkey is two factors already. */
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

export const PROVIDER_LABEL: Record<CloudProvider, string> = {
  github: "GitHub",
  google: "Google",
  discord: "Discord",
};

/** What this browser tells Cloud when it signs in: the device it had, its name and key. */
async function signingIn() {
  const device = savedDevice();
  return {
    ...(device ? { device_id: device } : {}),
    device: { name: deviceName(), public_key: await devicePublicKey() },
  };
}

/** Where Cloud sends this browser back to (the web app's own origin). */
async function returnOrigin(): Promise<{ origin?: string }> {
  return (await cloudBackend).kind === "web" ? { origin: location.origin } : {};
}

/** A sign-in that went through (keep the device), or the second step's flow id. */
async function signedIn(r: CloudSignInResult): Promise<{ mfa: string } | null> {
  if ("mfa" in r) return { mfa: r.mfa };
  saveDevice(r.device_id);
  await refreshCloud();
  return null;
}

/** Goes to GitHub, Google or Discord to sign in (`login`) or to connect it (`link`). It
 *  comes back to /signin with `?done=1`, `?mfa=`, `?linked=` or `?error=`. */
export async function startOAuth(provider: CloudProvider, intent: "login" | "link", proof?: Proof) {
  const { url } = await (await api()).request<{ url: string }>(
    "POST",
    `/v1/auth/oauth/${provider}/start`,
    {
      intent,
      ...(await returnOrigin()),
      ...(await signingIn()),
      ...(await proofBody(proof)),
    },
  );
  // The made-up Cloud sends the app straight back to its own /signin (no reload: it lives
  // in this page).
  if ((await cloudBackend).kind === "fake")
    void import("@/router").then(({ router }) => router.history.push(url));
  else location.assign(url);
}

/** Opens Raptr Cloud's web app in the system browser at a settings section, signed in
 *  there: for what the desktop app's window can't do itself. A passkey belongs to the
 *  browser (the app's window isn't on Cloud's origin), and connecting GitHub, Google or
 *  Discord has to finish in the browser that started it. */
export async function openCloudInBrowser(section = "security"): Promise<void> {
  const base = (await (await cloudBackend).url()).replace(/\/+$/, "");
  // The desktop app sends new windows to the system browser.
  window.open(`${base}/?settings=${encodeURIComponent(section)}`, "_blank", "noopener");
}

/** Back from a provider, signed in: remember this browser's device. */
export async function finishRedirectSignIn(): Promise<void> {
  await refreshCloud();
  const me = await queryClient.fetchQuery(cloudQ.me());
  if (me) saveDevice(me.device_id);
}

/** Emails a sign-in link: how accounts are made (named `name`, or the part before @) and
 *  signed in to. */
export async function sendSignInLink(email: string, name?: string): Promise<void> {
  await (await api()).request("POST", "/v1/auth/email/start", {
    email,
    ...(name ? { name } : {}),
    ...(await returnOrigin()),
    ...(await signingIn()),
  });
}

/** What an emailed link is for, without using it (mail scanners open links, so only a
 *  button press posts the token). */
export async function emailLinkInfo(token: string): Promise<{
  kind: "sign_in" | "email_change";
  email: string;
  /** No account has this email yet: the link makes one (and the page asks for a name). */
  new_account?: boolean;
  /** The name a new account would get if none is given. */
  name?: string | null;
}> {
  return (await api()).request("POST", "/v1/auth/email/link", { token });
}

/** Opens an emailed sign-in link's token: signed in, or the second step's flow id. A new
 *  account is named `name` (else after the part of the email before the @). */
export async function openSignInLink(
  token: string,
  name?: string,
): Promise<{ mfa: string } | null> {
  const r = await (await api()).request<CloudSignInResult>("POST", "/v1/auth/email/verify", {
    token,
    ...(name ? { name } : {}),
    ...(await signingIn()),
  });
  return signedIn(r);
}

/** What the second step can take for this account (and its passkey prompt's options). */
export async function secondStepOptions(flowId: string): Promise<CloudSecondStep> {
  return (await api()).request<CloudSecondStep>("POST", "/v1/auth/mfa/options", {
    flow_id: flowId,
  });
}

/** The second step: an authenticator or recovery code, or the account's passkey. */
export async function verifySecondStep(
  flowId: string,
  with_: { code: string } | { passkeyOptions: unknown },
): Promise<void> {
  const proof =
    "code" in with_
      ? { code: with_.code }
      : { response: await passkey("login", with_.passkeyOptions) };
  const r = await (await api()).request<CloudSignInResult>("POST", "/v1/auth/mfa/verify", {
    flow_id: flowId,
    ...proof,
    ...(await signingIn()),
  });
  await signedIn(r);
}

/** A fresh check before a sensitive change: a code (authenticator or recovery), or the
 *  account's passkey (asked for here). */
export type Proof = { code: string } | "passkey";

async function proofBody(proof: Proof | undefined): Promise<object> {
  if (!proof) return {};
  if (proof !== "passkey") return { code: proof.code };
  const cloud = await api();
  const { flow_id, options } = await cloud.request<{ flow_id: string; options: unknown }>(
    "POST",
    "/v1/auth/reauth/options",
    {},
  );
  return { passkey: { flow_id, response: await passkey("login", options) } };
}

/** An emailed sign-in link's token, taken out of the address at startup (main.tsx): the
 *  token to sign in with, or `confirm` for a new email address. */
let emailLink: { kind: "token" | "confirm"; token: string } | null = null;

export function holdEmailLink(link: { kind: "token" | "confirm"; token: string }): void {
  emailLink = link;
}

/** The link held at startup (kept in memory only, so a reload forgets it). */
export function heldEmailLink(): { kind: "token" | "confirm"; token: string } | null {
  return emailLink;
}

// The account's ways in ----------------------------------------------------------------------

const me = async <T>(work: Promise<T>): Promise<T> => {
  const r = await work;
  await queryClient.invalidateQueries({ queryKey: ["cloud", "me"] });
  return r;
};

/** Adds a passkey made on this device (with 2FA on, `proof` first); the recovery codes if
 *  it's the first second factor (else null). */
export async function addPasskey(proof?: Proof): Promise<string[] | null> {
  const cloud = await api();
  const { flow_id, options } = await cloud.request<{ flow_id: string; options: unknown }>(
    "POST",
    "/v1/auth/passkeys/options",
    await proofBody(proof),
  );
  const response = await passkey("register", options);
  const r = await me(
    cloud.request<{ recovery_codes: string[] | null }>("POST", "/v1/auth/passkeys", {
      flow_id,
      response,
      name: deviceName(),
    }),
  );
  return r.recovery_codes;
}

/** Removes a passkey, after `proof` (a passkey means 2FA is on). */
export async function removePasskey(id: string, proof?: Proof): Promise<void> {
  const body = await proofBody(proof);
  await me((await api()).request("DELETE", `/v1/auth/passkeys/${encodeURIComponent(id)}`, body));
}

/** Disconnects a provider (with 2FA on, `proof` first). */
export async function disconnectProvider(provider: CloudProvider, proof?: Proof): Promise<void> {
  const body = await proofBody(proof);
  await me((await api()).request("DELETE", `/v1/auth/identities/${provider}`, body));
}

/** Sends a link to `email`; opening it (signed in) makes it the account's email. With 2FA
 *  on, `proof` first. */
export async function changeEmail(email: string, proof?: Proof): Promise<void> {
  await (await api()).request("POST", "/v1/auth/email/change", {
    email,
    ...(await returnOrigin()),
    ...(await proofBody(proof)),
  });
}

export async function confirmEmail(token: string): Promise<string> {
  const r = await me(
    (await api()).request<{ email: string }>("POST", "/v1/auth/email/confirm", { token }),
  );
  return r.email;
}

/** A new authenticator secret, pending until `enableTotp` sees a code from it (with 2FA
 *  on, `proof` first). */
export async function setUpTotp(proof?: Proof): Promise<{ secret: string; uri: string }> {
  return (await api()).request("POST", "/v1/auth/totp/setup", await proofBody(proof));
}

/** Turns the authenticator on; the recovery codes if it's the first second factor. */
export async function enableTotp(code: string): Promise<string[] | null> {
  const r = await me(
    (await api()).request<{ recovery_codes: string[] | null }>("POST", "/v1/auth/totp/enable", {
      code,
    }),
  );
  return r.recovery_codes;
}

export async function renewRecoveryCodes(proof: Proof): Promise<string[]> {
  const body = await proofBody(proof);
  const r = await me(
    (await api()).request<{ recovery_codes: string[] }>("POST", "/v1/auth/recovery-codes", body),
  );
  return r.recovery_codes;
}

export async function disableTotp(proof: Proof): Promise<void> {
  const body = await proofBody(proof);
  await me((await api()).request("DELETE", "/v1/auth/totp", body));
}

// The profile: a display name and a picture -------------------------------------------------

/** Everything that shows a person: the account, and the team lists it's in. */
async function profileChanged(): Promise<void> {
  await queryClient.invalidateQueries({ queryKey: ["cloud", "me"] });
  await queryClient.invalidateQueries({ queryKey: ["cloud", "orgs"] });
}

/** What's wrong with a display name, as Raptr Cloud would say it (it has the last word). */
export const nameProblem = (name: string): string | null => checkName(name);

export async function setDisplayName(name: string): Promise<void> {
  await (await api()).request("PATCH", "/v1/me", { name: name.trim() });
  await profileChanged();
}

/** Resizes a picture to 256×256 here, then uploads it. */
export async function uploadPicture(file: Blob): Promise<void> {
  const cloud = await api();
  const { blob, type } = await squarePicture(file);
  await cloud.upload("PUT", "/v1/me/avatar", blob, type);
  await profileChanged();
}

/** Copies the picture of a connected GitHub, Google or Discord account. */
export async function pictureFromProvider(provider: CloudProvider): Promise<void> {
  await (await api()).request("POST", "/v1/me/avatar/from-provider", { provider });
  await profileChanged();
}

export async function removePicture(): Promise<void> {
  await (await api()).request("DELETE", "/v1/me/avatar");
  await profileChanged();
}

/** Deletes the account for good (its email typed to confirm; with 2FA on, `proof` too),
 *  then signs this app out. */
export async function deleteAccount(email: string, proof?: Proof): Promise<void> {
  const body = { email, ...(await proofBody(proof)) };
  await (await api()).request("DELETE", "/v1/me", body);
  await signOut();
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
  // The web app is nothing but its sign-in screen now: close the settings over it. The
  // desktop keeps them open, at Raptr Cloud, where you'd sign in again.
  if (webBuild) leaveSettings("/");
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

/** Approves (or declines) a desktop's sign-in by its code. With 2FA on, approving takes a
 *  fresh check (`proof`); declining never does. */
export async function approveDevice(
  code: string,
  deny = false,
  proof?: Proof,
): Promise<{ name: string; approved: boolean }> {
  const r = await (await api()).request<{ name: string; approved: boolean }>(
    "POST",
    "/v1/device/approve",
    { user_code: code, ...(deny ? { deny: true } : await proofBody(proof)) },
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

/** Why the desktop's last sign-in didn't go through (declined, expired), for the card
 *  that's waiting on it. */
const signInFailed = new Set<(error: string) => void>();

export function onDesktopSignInFailed(listener: (error: string) => void): () => void {
  signInFailed.add(listener);
  return () => {
    signInFailed.delete(listener);
  };
}

/** The desktop's sign-in finished (Rust's `cloud-changed` event): ask again who it is. */
export function watchDesktopCloud(): void {
  void cloudBackend.then(async (b) => {
    if (b.kind !== "desktop") return;
    const { listen } = await import("@tauri-apps/api/event");
    void listen<{ signed_in?: boolean; error?: string }>("cloud-changed", (e) => {
      const error = e.payload?.error;
      if (error) for (const l of signInFailed) l(error);
      void refreshCloud();
    });
  });
}

/** Whether a route's machine id is Raptr Cloud's. */
export { isCloudMachine };
