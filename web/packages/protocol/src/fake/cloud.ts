// A made-up Raptr Cloud for dev mode and e2e: an account (ada@example.com, signed in with
// an email link, a pretend GitHub, Google or Discord, or a pretend passkey, and a pretend
// second step), its providers, passkeys and authenticator app, its devices, and one machine, "friends-box", with a FakeEngine of its own.
// Sessions to it go through a fake relay socket that runs the real end-to-end handshake
// and sealing (the engine side of @raptr/protocol/link), so the app's `websocket`
// transport is exercised as it is against the real Cloud. Pairing codes and desktop
// sign-in codes that work are in FAKE_CLOUD_CODES.
import type {
  CloudApi,
  CloudDevice,
  CloudIdentity,
  CloudMachine,
  CloudMe,
  CloudProvider,
  HttpMethod,
} from "../cloud";
import { CloudError, normalizeCode } from "../cloud";
import { type Event, LOCAL_ONLY, type MethodName } from "../gen/protocol";
import { b64url, fromB64url, fromUtf8, utf8 } from "../link/b64";
import { type E2EChannel, engineAccept } from "../link/e2e";
import { importSeed, publicKeyOf } from "../link/ed25519";
import { nameProblem } from "../names";
import { type Caller, readPerms } from "../perms";
import type { OrgRole } from "../teams";
import type { Unsubscribe } from "../transport";
import type { CloudSessionSource, WebSocketLike } from "../websocket";
import { FakeEngine } from "./index";
import { FakeTeams, fakePicture } from "./teams";

export { FAKE_TEAM } from "./teams";

/** Codes the fake Cloud accepts. */
export const FAKE_CLOUD_CODES = {
  /** A machine waiting to be claimed ("Add a machine → With a code"). */
  pair: "WXYZ-2345",
  /** A desktop waiting for approval (`/device?code=`). */
  device: "QRST-UVWX",
  /** This computer's own code, from "Link this computer" (link_start). */
  link: "MNPQ-RS67",
  /** An email sign-in link's token (`/signin/email#token=…`), and one for an account with
   *  2FA on, which then asks for the second step. */
  emailLink: "fake-email-link",
  emailLinkTwoStep: "fake-email-2fa",
  /** A link for an address with no account yet: the confirm step asks for a name. */
  emailLinkNew: "fake-email-new",
  /** An email change's link (`/signin/email#confirm=…`). */
  emailConfirm: "fake-email-confirm",
  /** The second step's flow (`/signin?mfa=…`). */
  mfa: "mfa_fakeflow",
  /** The authenticator code the fake takes, and a recovery code. */
  totp: "123456",
  recovery: "abcd-efgh-jkmn",
} as const;

const FAKE_RECOVERY = [
  FAKE_CLOUD_CODES.recovery,
  "bcde-fghj-kmnp",
  "cdef-ghjk-mnpq",
  "defg-hjkm-npqr",
  "efgh-jkmn-pqrs",
  "fghj-kmnp-qrst",
  "ghjk-mnpq-rstu",
  "hjkm-npqr-stuv",
  "jkmn-pqrs-tuvw",
  "kmnp-qrst-uvwx",
];

export interface FakeCloudOptions {
  /** Start signed in. */
  signedIn?: boolean;
  speed?: number;
  /** The app's version (the fake machines run the same). */
  version?: string;
}

interface Machine {
  info: CloudMachine;
  seed: Uint8Array<ArrayBuffer>;
  engine: FakeEngine;
}

const now = () => Math.floor(Date.now() / 1000);

/** What GitHub, Google and Discord would say a picture is (never loaded: Cloud copies). */
const PROVIDER_PICTURE: Record<CloudProvider, string> = {
  github: "https://avatars.githubusercontent.com/u/1?v=4",
  google: "https://lh3.googleusercontent.com/a/fake",
  discord: "https://cdn.discordapp.com/avatars/1/fake.png",
};

function seedOf(n: number): Uint8Array<ArrayBuffer> {
  return Uint8Array.from({ length: 32 }, (_, i) => (i * 7 + n) & 0xff);
}

export class FakeCloud implements CloudApi {
  signedIn: boolean;
  private readonly speed: number;
  private readonly version: string;
  private readonly machines = new Map<string, Machine>();
  private devices: CloudDevice[];
  /** The browser's E2E key, as registered at sign-in. */
  private deviceKey: string | null = null;
  private pairClaimed = false;
  private deviceAnswered = false;
  /** Tests: the account the engine hears claimed its link code (someone else's, say). */
  claimAs: { id: string; name: string; email: string | null } | null = null;
  private sockets = new Set<FakeRelaySocket>();
  /** This computer, waiting to be claimed (link_start). */
  private offered: {
    engine: FakeEngine;
    name: string;
    claimed: (id: string, account: { id: string; name: string; email: string | null }) => void;
  } | null = null;
  private ready: Promise<void>;
  /** Organisations, members, invites, grants, service accounts and the audit log. */
  readonly teams: FakeTeams;
  /** The account's ways in, and its 2FA. */
  private account = {
    email: "ada@example.com",
    /** Bumped whenever the picture changes (the real Cloud's `?v=<hash>`). */
    avatarVersion: 0,
    pendingEmail: null as string | null,
    identities: [] as CloudIdentity[],
    passkeys: [
      { id: "pk1", name: "iCloud Keychain", created_at: now(), last_used_at: now() },
    ] as CloudMe["passkeys"],
    totp: false,
    recoveryLeft: 10,
  };

  private twoFactor(): boolean {
    return this.account.passkeys.length > 0 || this.account.totp;
  }

  /** The authenticator code the fake takes (or, `recovery`, a recovery code). */
  private checkCode(input: unknown, recovery: boolean): void {
    const code = String(input ?? "")
      .toLowerCase()
      .replace(/[\s-]/g, "");
    if (code === FAKE_CLOUD_CODES.totp) return;
    if (recovery && code === FAKE_CLOUD_CODES.recovery.replace(/-/g, "")) return;
    throw new CloudError(400, "wrong_code", "That code isn't right.");
  }

  /** A fresh check, when 2FA is on (or `always`): a code, or a passkey. */
  private proved(body: Record<string, unknown>, always = false): void {
    if (!always && !this.twoFactor()) return;
    if (body.passkey) return;
    if (body.code === undefined)
      throw new CloudError(403, "second_factor_required", "Confirm it's you first.");
    this.checkCode(body.code, true);
  }

  constructor(options: FakeCloudOptions = {}) {
    this.signedIn = options.signedIn ?? false;
    this.speed = options.speed ?? 1;
    this.version = options.version ?? "1.0.0";
    const t = now();
    this.devices = [
      {
        id: "dev_fakethisbrowser",
        name: "This browser",
        kind: "web",
        key_id: null,
        created_at: t - 86_400,
        last_used_at: t,
        current: true,
      },
      {
        id: "dev_fakeadasphone",
        name: "Ada's iPhone",
        kind: "web",
        key_id: "k1",
        created_at: t - 7 * 86_400,
        last_used_at: t - 3_600,
        current: false,
      },
      {
        id: "dev_fakeadasmac",
        name: "Ada's Mac",
        kind: "desktop",
        key_id: "k2",
        created_at: t - 30 * 86_400,
        last_used_at: t - 600,
        current: false,
      },
    ];
    this.teams = new FakeTeams({
      all: () => [...this.machines.values()].map((m) => m.info),
      get: (id) => this.machines.get(id)?.info,
      reconnect: (id) => {
        for (const s of [...this.sockets]) if (s.machine === id) s.kill(4014, "access_changed");
      },
    });
    this.ready = Promise.all([
      this.addMachine("mch_fakefriendsbox", "friends-box", 1, "cloud"),
      // Bea's machine, in her org: Ada sees it once she joins.
      this.addMachine("mch_fakebeasbox", "beas-box", 4, "box", "org_fakebea"),
    ]).then(() => {});
  }

  private async addMachine(
    id: string,
    name: string,
    n: number,
    seed: "cloud" | "empty" | "box" | FakeEngine,
    org = "org_fakeada",
  ): Promise<CloudMachine> {
    const key = seedOf(n);
    const info: CloudMachine = {
      id,
      org_id: org,
      name,
      os: "linux",
      arch: "x86_64",
      version: this.version,
      public_key: await publicKeyOf(await importSeed(key)),
      online: true,
      last_seen: now(),
      created_at: now() - 86_400,
      role: "owner",
    };
    this.machines.set(id, {
      info,
      seed: key,
      engine:
        seed instanceof FakeEngine
          ? seed
          : new FakeEngine({ seed, speed: this.speed, hostname: name, version: this.version }),
    });
    return info;
  }

  // For tests and dev mode -------------------------------------------------------------

  /** Takes a machine's engine off Cloud (or brings it back). */
  setOnline(id: string, online: boolean): void {
    const m = this.machines.get(id);
    if (!m) return;
    m.info.online = online;
    if (!online) for (const s of [...this.sockets]) if (s.machine === id) s.kill(4010, "offline");
  }

  /** This computer's engine offers itself for linking (the fake link_start): claiming
   *  FAKE_CLOUD_CODES.link adds it, and `claimed` hears its machine id. */
  offerLink(
    engine: FakeEngine,
    name: string,
    claimed: (id: string, account: { id: string; name: string; email: string | null }) => void,
  ): string {
    this.offered = { engine, name, claimed };
    return FAKE_CLOUD_CODES.link;
  }

  /** This computer was unlinked (the fake `unlink`). */
  dropLink(id: string): void {
    this.offered = null;
    this.machines.delete(id);
  }

  /** Tests: makes Ada a member of Bea's org with `role` (and these grants), with
   *  friends-box moved there, so its sessions run with that role's permissions. */
  actAs(
    role: OrgRole,
    grants: {
      target: `server:${string}` | `group:${string}` | "machine";
      permissions: string[];
    }[] = [],
  ): void {
    this.teams.actAs("mch_fakefriendsbox", role, grants);
  }

  /** The machine's engine, to drive it from a test. */
  engineOf(id: string): FakeEngine | undefined {
    return this.machines.get(id)?.engine;
  }

  // The session pieces the websocket transport needs ----------------------------------

  /** Everything a CloudSession needs, against this fake. */
  sessionSource(deviceKey: () => Promise<CryptoKey>): CloudSessionSource {
    return {
      sessionUrl: async (machine) => {
        const r = await this.request<{ ticket: string }>("POST", `/v1/machines/${machine}/ticket`);
        return `wss://fake.cloud/v1/machines/${machine}/session?ticket=${r.ticket}`;
      },
      token: async (machine) =>
        this.request<{ token: string; expires_in: number }>(
          "POST",
          `/v1/machines/${machine}/token`,
        ),
      deviceKey,
      machineKey: async (machine) => {
        await this.ready;
        const m = this.machines.get(machine);
        if (!m) throw new CloudError(404, "not_found", "No such machine.");
        return m.info.public_key;
      },
      socket: (url) => {
        const id = /\/v1\/machines\/([^/]+)\/session/.exec(url)?.[1] ?? "";
        const m = this.machines.get(id);
        const socket = new FakeRelaySocket(id, m ?? null, this.speed, () =>
          this.sockets.delete(socket),
        );
        this.sockets.add(socket);
        return socket;
      },
    };
  }

  // CloudApi --------------------------------------------------------------------------

  async request<T>(method: HttpMethod, path: string, body: object = {}): Promise<T> {
    await this.ready;
    await new Promise((r) => setTimeout(r, 60 * this.speed));
    return (await this.route(method, path, body as Record<string, unknown>)) as T;
  }

  /** `PUT /v1/me/avatar`: the picture's bytes, as the real Cloud takes them. */
  async upload<T>(method: HttpMethod, path: string, body: Blob, contentType: string): Promise<T> {
    await this.ready;
    await new Promise((r) => setTimeout(r, 60 * this.speed));
    if (`${method} ${path}` !== "PUT /v1/me/avatar")
      throw new CloudError(404, "not_found", `No such endpoint: ${method} ${path}`);
    this.signedInOnly();
    if (!["image/webp", "image/png", "image/jpeg"].includes(contentType))
      throw new CloudError(
        415,
        "unsupported_media_type",
        "Send the picture as image/webp, image/png or image/jpeg.",
      );
    if (body.size === 0) throw new CloudError(400, "bad_image", "That picture is empty.");
    if (body.size > 32 * 1024)
      throw new CloudError(413, "payload_too_large", "That picture is too big (32 KB at most).");
    const bytes = new Uint8Array(await body.arrayBuffer());
    let bin = "";
    for (const b of bytes) bin += String.fromCharCode(b);
    return this.setPicture(`data:${contentType};base64,${btoa(bin)}`) as T;
  }

  /** Ada's picture changes (null: none). */
  private setPicture(url: string | null): { avatar_url: string | null } {
    this.account.avatarVersion++;
    const me = this.teams.people.usr_fakeada;
    if (me) me.avatar_url = url;
    return { avatar_url: url };
  }

  private me() {
    return this.teams.people.usr_fakeada ?? { name: "Ada", email: null, avatar_url: null };
  }

  private signedInOnly(): void {
    if (!this.signedIn) throw new CloudError(401, "unauthorized", "Sign in to Raptr Cloud first.");
  }

  private async route(
    method: HttpMethod,
    path: string,
    body: Record<string, unknown>,
  ): Promise<unknown> {
    const team = this.teams.route(method, path, body, () => this.signedInOnly());
    if (team !== undefined) return team;
    const route = `${method} ${path.split("?")[0]}`;
    switch (route) {
      case "POST /v1/auth/passkeys/options":
        // Adding a factor with 2FA on takes a fresh check with one the account has.
        this.signedInOnly();
        this.proved(body);
        return { flow_id: "flow_fake", options: { challenge: "fake", fake: true } };
      case "POST /v1/auth/login/options":
      case "POST /v1/auth/reauth/options":
        return { flow_id: "flow_fake", options: { challenge: "fake", fake: true } };
      case "POST /v1/auth/login/verify": {
        const device = body.device as { public_key?: string } | undefined;
        if (device?.public_key) this.deviceKey = device.public_key;
        this.signedIn = true;
        return { user_id: "usr_fakeada", device_id: "dev_fakethisbrowser" };
      }
      case "GET /v1/auth/methods":
        return { passkey: true, github: true, google: true, discord: true, email: true };
      case "POST /v1/auth/email/start":
        return { ok: true };
      case "POST /v1/auth/email/link": {
        // What a link is for, without using it.
        const token = String(body.token ?? "");
        if (token === FAKE_CLOUD_CODES.emailConfirm)
          return { kind: "email_change", email: this.account.pendingEmail ?? "ada@new.example" };
        if (token === FAKE_CLOUD_CODES.emailLink || token === FAKE_CLOUD_CODES.emailLinkTwoStep)
          return { kind: "sign_in", email: "ada@example.com", new_account: false, name: null };
        if (token === FAKE_CLOUD_CODES.emailLinkNew)
          return { kind: "sign_in", email: "new@example.com", new_account: true, name: "new" };
        throw new CloudError(
          400,
          "invalid_token",
          "That link has expired or was already used. Ask for a new one.",
        );
      }
      case "POST /v1/auth/email/verify": {
        const token = String(body.token ?? "");
        if (token === FAKE_CLOUD_CODES.emailLinkTwoStep) return { mfa: FAKE_CLOUD_CODES.mfa };
        if (token === FAKE_CLOUD_CODES.emailLinkNew) {
          // A new account: named on the confirm step, or after the part before the @.
          this.account.email = "new@example.com";
          this.me().name =
            String(body.name ?? "")
              .trim()
              .slice(0, 60) || "new";
          this.signedIn = true;
          return { user_id: "usr_fakeada", device_id: "dev_fakethisbrowser" };
        }
        if (token !== FAKE_CLOUD_CODES.emailLink)
          throw new CloudError(
            400,
            "invalid_token",
            "That link has expired or was already used. Ask for a new one.",
          );
        this.signedIn = true;
        return { user_id: "usr_fakeada", device_id: "dev_fakethisbrowser" };
      }
      case "POST /v1/auth/mfa/options":
        if (body.flow_id !== FAKE_CLOUD_CODES.mfa)
          throw new CloudError(400, "mfa_expired", "That sign-in expired. Start again.");
        // The two-step account has a passkey, the authenticator app and recovery codes.
        return { passkey: true, totp: true, recovery: true, options: { challenge: "fake" } };
      case "POST /v1/auth/mfa/verify": {
        if (body.flow_id !== FAKE_CLOUD_CODES.mfa)
          throw new CloudError(400, "mfa_expired", "That sign-in expired. Start again.");
        if (body.response === undefined) this.checkCode(body.code, true);
        this.signedIn = true;
        return { user_id: "usr_fakeada", device_id: "dev_fakethisbrowser" };
      }
      case "POST /v1/auth/email/change":
        this.signedInOnly();
        this.proved(body);
        this.account.pendingEmail = String(body.email ?? "").toLowerCase();
        return { ok: true };
      case "POST /v1/auth/email/confirm": {
        this.signedInOnly();
        if (body.token !== FAKE_CLOUD_CODES.emailConfirm)
          throw new CloudError(400, "invalid_token", "That link has expired or was already used.");
        this.account.email = this.account.pendingEmail ?? "ada@example.com";
        return { email: this.account.email };
      }
      case "POST /v1/auth/totp/setup":
        this.signedInOnly();
        this.proved(body);
        return {
          secret: "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP",
          uri: "otpauth://totp/Raptr:ada%40example.com?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=Raptr",
        };
      case "POST /v1/auth/totp/enable": {
        this.signedInOnly();
        this.checkCode(body.code, false);
        const first = !this.twoFactor();
        this.account.totp = true;
        if (first) this.account.recoveryLeft = 10;
        return { recovery_codes: first ? FAKE_RECOVERY : null };
      }
      case "POST /v1/auth/recovery-codes":
        this.signedInOnly();
        this.proved(body);
        this.account.recoveryLeft = 10;
        return { recovery_codes: FAKE_RECOVERY };
      case "DELETE /v1/auth/totp":
        this.signedInOnly();
        this.proved(body, true);
        this.account.totp = false;
        if (!this.twoFactor()) this.account.recoveryLeft = 0;
        return { ok: true, two_factor: this.twoFactor() };
      case "POST /v1/auth/passkeys": {
        this.signedInOnly();
        const name = body.name === undefined ? "Passkey" : String(body.name);
        const problem = nameProblem(name, "A passkey's name", 100);
        if (problem) throw new CloudError(400, "bad_request", problem);
        const first = !this.twoFactor();
        const added = {
          id: `pk${this.account.passkeys.length + 1}`,
          name: name.normalize("NFC").trim(),
          created_at: now(),
          last_used_at: null,
        };
        this.account.passkeys.push(added);
        if (first) this.account.recoveryLeft = 10;
        return { id: added.id, name: added.name, recovery_codes: first ? FAKE_RECOVERY : null };
      }
      case "POST /v1/auth/logout":
        this.signedInOnly();
        this.signedIn = false;
        return { ok: true };
      case "GET /v1/me": {
        this.signedInOnly();
        const personal = this.teams.personalOrg();
        const a = this.account;
        return {
          user: {
            id: "usr_fakeada",
            name: this.me().name,
            email: a.email,
            created_at: now() - 86_400,
            avatar_url: this.me().avatar_url,
          },
          org: { id: personal.id, name: personal.name, role: "owner" },
          device_id: "dev_fakethisbrowser",
          passkeys: a.passkeys,
          identities: a.identities,
          totp: a.totp,
          two_factor: this.twoFactor(),
          recovery_codes_left: a.recoveryLeft,
        };
      }
      case "PATCH /v1/me": {
        this.signedInOnly();
        const problem = nameProblem(String(body.name ?? ""));
        if (problem) throw new CloudError(400, "bad_request", problem);
        const name = String(body.name).normalize("NFC").trim();
        this.me().name = name;
        this.teams.log("profile_renamed", { detail: name });
        return { user: { id: "usr_fakeada", name, email: this.account.email } };
      }
      case "POST /v1/me/avatar/from-provider": {
        this.signedInOnly();
        const identity = this.account.identities.find((i) => i.provider === body.provider);
        if (!identity?.avatar_url)
          throw new CloudError(
            404,
            "no_avatar",
            "That account has no picture. Upload one instead.",
          );
        const colour = { github: "#24292f", google: "#1a73e8", discord: "#5865f2" }[
          identity.provider
        ];
        return this.setPicture(fakePicture(colour, identity.provider[0] ?? "?"));
      }
      case "DELETE /v1/me/avatar":
        this.signedInOnly();
        this.setPicture(null);
        return { ok: true };
      case "DELETE /v1/me": {
        this.signedInOnly();
        if (
          String(body.email ?? "")
            .trim()
            .toLowerCase() !== this.account.email
        )
          throw new CloudError(400, "email_mismatch", "Type your account's email to confirm.");
        this.proved(body);
        const stuck = this.teams.soleOwnerOf();
        if (stuck)
          throw new CloudError(
            409,
            "sole_owner",
            `You're the only owner of ${stuck}. Make someone else an owner, or delete it, first.`,
          );
        this.signedIn = false;
        return { ok: true };
      }
      case "GET /v1/devices":
        this.signedInOnly();
        return this.devices;
      case "GET /v1/machines":
        this.signedInOnly();
        return this.teams.visibleMachines();
      case "POST /v1/pair/claim": {
        this.signedInOnly();
        const code = normalizeCode(String(body.code ?? ""));
        if (code === FAKE_CLOUD_CODES.link && this.offered) {
          const { engine, name, claimed } = this.offered;
          this.offered = null;
          const info = await this.addMachine(
            "mch_fakethiscomputer",
            String(body.name ?? "") || name,
            3,
            engine,
          );
          claimed(info.id, this.claimAs ?? { id: "usr_fakeada", name: "Ada", email: null });
          return info;
        }
        if (code !== FAKE_CLOUD_CODES.pair || this.pairClaimed)
          throw new CloudError(404, "invalid_code", "That code is wrong or has expired.");
        this.pairClaimed = true;
        return this.addMachine("mch_fakeadaspc", String(body.name ?? "") || "adas-pc", 2, "empty");
      }
      case "POST /v1/device/lookup":
      case "POST /v1/device/approve": {
        this.signedInOnly();
        const code = normalizeCode(String(body.user_code ?? ""));
        if (code !== FAKE_CLOUD_CODES.device || this.deviceAnswered)
          throw new CloudError(404, "invalid_code", "That code is wrong or has expired.");
        if (route.endsWith("lookup"))
          return {
            name: "Ada's MacBook",
            created_at: now() - 30,
            ip: "203.0.113.7",
            location: "Lyon, FR",
          };
        // Approving a desktop with 2FA on takes a fresh check; declining never does.
        if (!body.deny) this.proved(body);
        this.deviceAnswered = true;
        return { ok: true, name: "Ada's MacBook", approved: !body.deny };
      }
      case "POST /v1/device/code":
        return {
          device_code: "dc_fake",
          user_code: FAKE_CLOUD_CODES.device,
          verification_uri: "https://cloud.raptr.dev/device",
          verification_uri_complete: `https://cloud.raptr.dev/device?code=${FAKE_CLOUD_CODES.device}`,
          expires_in: 600,
          interval: 5,
        };
    }
    const start = /^POST \/v1\/auth\/oauth\/(github|google|discord)\/start$/.exec(route);
    if (start) {
      const provider = start[1] as CloudProvider;
      // No provider to visit: straight back to the app, as the callback would send you.
      if (body.intent === "link") {
        this.signedInOnly();
        this.proved(body);
        if (!this.account.identities.some((i) => i.provider === provider))
          this.account.identities.push({
            provider,
            email: null,
            avatar_url: PROVIDER_PICTURE[provider],
            created_at: now(),
            last_used_at: null,
          });
        // Where the real Cloud's callback sends the browser back to (a path in the app).
        return { url: `/signin?linked=${provider}` };
      }
      this.signedIn = true;
      return { url: "/signin?done=1" };
    }
    const unlink = /^DELETE \/v1\/auth\/identities\/([^/]+)$/.exec(route);
    if (unlink) {
      this.signedInOnly();
      this.proved(body);
      this.account.identities = this.account.identities.filter((i) => i.provider !== unlink[1]);
      return { ok: true };
    }
    const unpasskey = /^DELETE \/v1\/auth\/passkeys\/([^/]+)$/.exec(route);
    if (unpasskey) {
      this.signedInOnly();
      const a = this.account;
      const last = a.passkeys.length === 1 && !a.totp;
      // Any passkey: a passkey means 2FA is on.
      this.proved(body, true);
      a.passkeys = a.passkeys.filter((p) => p.id !== unpasskey[1]);
      if (last) a.recoveryLeft = 0;
      return { ok: true, two_factor: !last };
    }
    const dev = /^DELETE \/v1\/devices\/([^/]+)$/.exec(route);
    if (dev) {
      this.signedInOnly();
      const id = dev[1];
      if (!this.devices.some((d) => d.id === id))
        throw new CloudError(404, "not_found", "No such device.");
      this.devices = this.devices.filter((d) => d.id !== id);
      if (id === "dev_fakethisbrowser") this.signedIn = false;
      return { ok: true };
    }
    // Renaming and unlinking: a machine Ada can see, as an owner or admin of its org.
    const own = /^(DELETE|PATCH) \/v1\/machines\/([^/]+)$/.exec(route);
    if (own) {
      this.signedInOnly();
      const id = own[2] as string;
      const seen = this.teams.visibleMachines().find((m) => m.id === id);
      const machine = this.machines.get(id);
      if (!seen || !machine) throw new CloudError(404, "not_found", "No such machine.");
      if (seen.role !== "owner" && seen.role !== "admin")
        throw new CloudError(
          403,
          "forbidden",
          own[1] === "PATCH" ? "You can't rename this machine." : "You can't unlink this machine.",
        );
      if (own[1] === "DELETE") {
        this.machines.delete(id);
        return { ok: true };
      }
      // A machine's name may be its hostname (it never reaches an email).
      const name = String(body.name ?? "");
      const problem = nameProblem(name, "A machine's name", 100, { links: true });
      if (problem) throw new CloudError(400, "bad_request", problem);
      machine.info.name = name.normalize("NFC").trim();
      return { ...seen, name: machine.info.name };
    }
    const tok = /^POST \/v1\/machines\/([^/]+)\/(ticket|token)$/.exec(route);
    if (tok) {
      this.signedInOnly();
      if (!this.teams.visibleMachines().some((m) => m.id === tok[1]))
        throw new CloudError(404, "not_found", "No such machine.");
      if (tok[2] === "ticket")
        return { ticket: `tkt_${Math.random().toString(36).slice(2)}`, expires_in: 60 };
      if (!this.deviceKey)
        throw new CloudError(409, "device_key_missing", "This device has no encryption key yet.");
      const granted = this.teams.tokenClaims(tok[1] as string);
      if (!granted) throw new CloudError(403, "forbidden", "You have no access to this machine.");
      const claims = {
        aud: tok[1],
        sub: "usr_fakeada",
        dev: "dev_fakethisbrowser",
        dk: { pub: this.deviceKey },
        name: "Ada",
        dn: "This browser",
        ...granted,
      };
      return {
        token: `fake.${b64url(utf8(JSON.stringify(claims)))}.sig`,
        expires_at: now() + 600,
        expires_in: 600,
      };
    }
    throw new CloudError(404, "not_found", `No such endpoint: ${route}`);
  }
}

/** A client socket through the fake relay, straight to the machine's fake engine, with
 *  the engine's half of the end-to-end encryption. */
class FakeRelaySocket implements WebSocketLike {
  onopen: ((ev: unknown) => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: ((ev: { code: number; reason: string }) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  private readonly session = `ses_${Math.random().toString(36).slice(2, 10)}`;
  private devicePub: string | null = null;
  /** Who's calling, from the link token (the engine's own reading of its perms). */
  private caller: Caller | null = null;
  private channel: E2EChannel | null = null;
  private closed = false;
  private stop: Unsubscribe | null = null;
  private inq: Promise<void> = Promise.resolve();
  private outq: Promise<void> = Promise.resolve();

  constructor(
    readonly machine: string,
    private readonly target: Machine | null,
    private readonly speed: number,
    private readonly gone: () => void,
  ) {
    setTimeout(() => this.onopen?.({}), 20 * speed);
  }

  send(data: string): void {
    if (this.closed) return;
    this.inq = this.inq.then(() => this.handle(data)).catch(() => this.kill(4002, "protocol"));
  }

  close(code = 1000, reason = ""): void {
    this.kill(code, reason);
  }

  /** The relay (or engine) ends the session. */
  kill(code: number, reason: string): void {
    if (this.closed) return;
    this.closed = true;
    this.stop?.();
    this.gone();
    setTimeout(() => this.onclose?.({ code, reason }), 0);
  }

  private deliver(frame: object): void {
    if (this.closed) return;
    const data = JSON.stringify(frame);
    setTimeout(() => !this.closed && this.onmessage?.({ data }), 5 * this.speed);
  }

  private sealed(text: string): void {
    const channel = this.channel;
    if (!channel) return;
    this.outq = this.outq.then(async () => {
      this.deliver({ t: "data", session: this.session, body: await channel.seal(text) });
    });
  }

  private async handle(data: string): Promise<void> {
    const f = JSON.parse(data) as { t?: string; token?: string; body?: string };
    const engine: FakeEngine | undefined = this.target?.engine;
    if (f.t === "ping") return this.deliver({ t: "pong" });
    if (f.t === "close") return this.kill(1000, "");
    if (f.t === "open") {
      if (!this.target || !engine) return this.kill(4004, "unlinked");
      if (!this.target.info.online) {
        this.deliver({ t: "refused", reason: "offline" });
        return this.kill(4010, "offline");
      }
      const claims = JSON.parse(fromUtf8(fromB64url(String(f.token).split(".")[1] ?? ""))) as {
        dk: { pub: string };
        perms?: unknown;
        role?: string;
        name?: string;
      };
      this.devicePub = claims.dk.pub;
      this.caller = {
        kind: "link",
        perms: readPerms(claims.perms ?? ["*"]),
        role: claims.role ?? null,
        name: claims.name ?? null,
      };
      return this.deliver({ t: "opened", session: this.session });
    }
    if (f.t !== "data" || typeof f.body !== "string" || !this.target || !engine) return;
    if (!this.channel) {
      const hello = JSON.parse(f.body) as { e2e: 1; epk: string };
      const { reply, channel } = await engineAccept({
        hello,
        devicePub: this.devicePub ?? "",
        machineId: this.machine,
        session: this.session,
        machineKey: await importSeed(this.target.seed),
      });
      this.deliver({ t: "data", session: this.session, body: JSON.stringify(reply) });
      this.channel = channel;
      return;
    }
    const text = await this.channel.open(f.body);
    const message = JSON.parse(text) as {
      t?: string;
      id?: number;
      method?: string;
      params?: object;
    };
    if (message.t === "renew")
      return this.sealed(JSON.stringify({ t: "renewed", exp: now() + 600 }));
    const { id, method = "", params = {} } = message;
    const answer = (reply: object) => this.sealed(JSON.stringify({ jsonrpc: "2.0", id, ...reply }));
    if (method === "subscribe") {
      this.stop?.();
      this.stop = engine.subscribe(params as never, (event: Event) => {
        if (this.caller && !engine.hears(this.caller, event)) return;
        this.sealed(JSON.stringify({ jsonrpc: "2.0", method: "event", params: event }));
      });
      return answer({ result: { subscribed: true } });
    }
    if (method === "unsubscribe") {
      this.stop?.();
      this.stop = null;
      return answer({ result: { unsubscribed: true } });
    }
    // Link callers never get the methods that mean "this computer" (as the engine decides).
    if (LOCAL_ONLY.has(method as MethodName))
      return answer({
        error: { code: -32002, message: `${method} only works on the machine itself.` },
      });
    const caller = this.caller;
    (caller ? engine.callAs(caller, method, params) : engine.call(method, params)).then(
      (result) => answer({ result: result ?? null }),
      (e: { code?: number; message?: string }) =>
        answer({ error: { code: e.code ?? -32000, message: e.message ?? String(e) } }),
    );
  }
}
