// Profiles: display names (and what they may not contain), pictures (uploads checked by
// their magic bytes and size, served with headers that keep them images), copying a
// provider's picture without reaching anywhere else (no SSRF), the names a new account
// gets, and names and pictures in member lists, invites and the audit log.
import { env, exports } from "cloudflare:workers";
import { beforeAll, beforeEach, describe, expect, it } from "vitest";
import { cleanName, imageSize, providerAvatarUrl, sniffImage } from "../src/profile.ts";
import { Api, signUp } from "./helpers/api.ts";
import { lastLink } from "./helpers/mailbox.ts";
import { Passkey } from "./helpers/passkey.ts";
import {
  fetchedImages,
  images,
  installProviders,
  jpegBytes,
  oauth,
  outbound,
  pngBytes,
  webpBytes,
} from "./helpers/providers.ts";

beforeAll(() => installProviders());
beforeEach(() => {
  images.clear();
  fetchedImages.length = 0;
});

let subjects = 9000;
const subject = () => String(++subjects);
let n = 0;
const uniqueEmail = (tag = "pf") => `${tag}${++n}@example.com`;

/** The cap: 32 KB (CL-3). */
const CAP = 32 * 1024;

/** An image response from a picture host. */
const imageResponse =
  (bytes: Uint8Array<ArrayBuffer>, type = "image/png", extra: Record<string, string> = {}) =>
  () =>
    new Response(bytes, { headers: { "content-type": type, ...extra } });

/** GETs a picture URL from the Worker, as raw bytes. */
async function getAvatar(url: string) {
  const res = await exports.default.fetch(url);
  return { res, bytes: new Uint8Array(await res.arrayBuffer()) };
}

const upload = (api: Api, bytes: BodyInit, type = "image/png", headers = {}) =>
  api.send("PUT", "/v1/me/avatar", bytes, { "content-type": type, ...headers });

describe("display names", () => {
  it("changes the name, trimmed, and the personal org still named after it follows", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const before = await ada.api.get("/v1/me");
    expect(before.body.user.avatar_url).toBeNull();
    expect(before.body.org.name).toBe("Ada");
    const r = await ada.api.patch("/v1/me", { name: "  Ada Lovelace  " });
    expect(r.status).toBe(200);
    expect(r.body.user).toEqual({
      id: ada.userId,
      name: "Ada Lovelace",
      email: ada.email,
      created_at: expect.any(Number),
      avatar_url: null,
    });
    const me = await ada.api.get("/v1/me");
    expect(me.body.user.name).toBe("Ada Lovelace");
    expect(me.body.org.name).toBe("Ada Lovelace");
    // A personal org renamed by hand keeps its own name.
    await ada.api.patch(`/v1/orgs/${me.body.org.id}`, { name: "Ada's servers" });
    await ada.api.patch("/v1/me", { name: "Countess" });
    expect((await ada.api.get("/v1/me")).body.org.name).toBe("Ada's servers");
    const row = await env.DB.prepare(
      "SELECT detail FROM audit WHERE user_id = ? AND action = 'profile_renamed' ORDER BY id",
    )
      .bind(ada.userId)
      .all<{ detail: string }>();
    expect(row.results.map((x) => x.detail)).toEqual([
      "Ada → Ada Lovelace",
      "Ada Lovelace → Countess",
    ]);
  });

  it("refuses empty, too long, control characters and direction overrides", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const bad: unknown[] = [
      "",
      "   ",
      "x".repeat(61),
      "Ada\u0007",
      "Ada\nLovelace",
      "Ada\u0000",
      "\u202Egnp.exe",
      "Ada\u2066x\u2069",
      "Ada\u2028Lovelace",
      42,
      null,
      ["Ada"],
    ];
    for (const name of bad) {
      const r = await ada.api.patch("/v1/me", { name });
      expect(r.status, JSON.stringify(name)).toBe(400);
      expect(r.body.error).toBe("bad_request");
    }
    expect((await ada.api.get("/v1/me")).body.user.name).toBe("Ada");
    // 60 characters (emoji count as one each, joiners and all) are fine.
    expect((await ada.api.patch("/v1/me", { name: "é".repeat(60) })).status).toBe(200);
    expect((await ada.api.patch("/v1/me", { name: "👩‍💻 Ada" })).body.user.name).toBe("👩‍💻 Ada");
    // Signed out, an API-less browser, or without the CSRF header: no.
    expect((await new Api().patch("/v1/me", { name: "Eve" })).status).toBe(401);
    expect((await ada.api.req("PATCH", "/v1/me", { name: "Eve" }, { "x-raptr": "0" })).status).toBe(
      403,
    );
  });

  it("cleans names from elsewhere instead of refusing them", () => {
    expect(cleanName("  Grace\u0000 Hopper\u202E ")).toBe("Grace Hopper");
    expect(cleanName("y".repeat(80))).toBe("y".repeat(60));
    expect(cleanName("\u0007\u0008")).toBeNull();
    expect(cleanName(null)).toBeNull();
  });

  it("names an email sign-up from the confirm step, else the address", async () => {
    const email = uniqueEmail("grace");
    const api = new Api();
    await api.post("/v1/auth/email/start", { email });
    const { token } = lastLink(email);
    const look = await new Api().post("/v1/auth/email/link", { token });
    expect(look.body).toMatchObject({
      kind: "sign_in",
      new_account: true,
      name: email.split("@")[0],
    });
    // A bad name is refused before the link is used up.
    const bad = await api.post("/v1/auth/email/verify", { token, name: "x\u0000" });
    expect(bad.status).toBe(400);
    const ok = await api.post("/v1/auth/email/verify", { token, name: " Grace Hopper " });
    expect(ok.status).toBe(200);
    expect((await api.get("/v1/me")).body.user.name).toBe("Grace Hopper");
    // Signing in again: the link says it's not new, and a name is ignored.
    await api.post("/v1/auth/email/start", { email });
    const again = lastLink(email).token;
    expect((await new Api().post("/v1/auth/email/link", { token: again })).body.new_account).toBe(
      false,
    );
    expect((await api.post("/v1/auth/email/verify", { token: again, name: "Other" })).status).toBe(
      200,
    );
    expect((await api.get("/v1/me")).body.user.name).toBe("Grace Hopper");
  });
});

describe("uploading a picture", () => {
  it("stores a PNG, JPEG or WebP and serves it as an image only", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const png = pngBytes(300);
    const r = await upload(ada.api, png);
    expect(r.status).toBe(200);
    const url = new URL(r.body.avatar_url);
    expect(url.origin + url.pathname).toBe(`https://cloud.raptr.dev/v1/avatars/${ada.userId}`);
    expect(url.searchParams.get("v")).toMatch(/^[\w-]{16}$/);
    expect((await ada.api.get("/v1/me")).body.user.avatar_url).toBe(r.body.avatar_url);

    // No auth needed to see it.
    const { res, bytes } = await getAvatar(r.body.avatar_url);
    expect(res.status).toBe(200);
    expect(bytes).toEqual(png);
    expect(res.headers.get("content-type")).toBe("image/png");
    expect(res.headers.get("cache-control")).toBe("public, max-age=31536000, immutable");
    expect(res.headers.get("x-content-type-options")).toBe("nosniff");
    expect(res.headers.get("content-security-policy")).toBe("default-src 'none'");

    // A new picture gets a new URL.
    const jpeg = await upload(ada.api, jpegBytes(), "image/jpeg");
    expect(jpeg.status).toBe(200);
    expect(jpeg.body.avatar_url).not.toBe(r.body.avatar_url);
    expect((await getAvatar(jpeg.body.avatar_url)).res.headers.get("content-type")).toBe(
      "image/jpeg",
    );
    const webp = await upload(ada.api, webpBytes(), "image/webp; charset=binary");
    expect(webp.status).toBe(200);

    // Removing it.
    expect((await ada.api.del("/v1/me/avatar")).body).toEqual({ ok: true });
    expect((await ada.api.get("/v1/me")).body.user.avatar_url).toBeNull();
    expect((await getAvatar(webp.body.avatar_url)).res.status).toBe(404);
    expect(
      (await getAvatar(`https://cloud.raptr.dev/v1/avatars/${"x".repeat(200)}`)).res.status,
    ).toBe(404);
  });

  it("checks the magic bytes, not what the client says", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const html = new TextEncoder().encode("<html><script>alert(1)</script></html>");
    const svg = new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg"></svg>');
    const gif = new TextEncoder().encode("GIF89a\u0001\u0000\u0001\u0000");
    for (const body of [html, svg, gif, new Uint8Array(0)]) {
      const r = await upload(ada.api, body as Uint8Array<ArrayBuffer>, "image/png");
      expect(r.status).toBe(400);
      expect(r.body.error).toBe("bad_image");
    }
    // A real PNG called a JPEG: refused.
    expect((await upload(ada.api, pngBytes(), "image/jpeg")).body.error).toBe("bad_image");
    // Types that aren't pictures, or not ours: 415.
    for (const type of ["text/html", "image/svg+xml", "image/gif", "application/octet-stream"]) {
      const r = await upload(ada.api, pngBytes(), type);
      expect(r.status, type).toBe(415);
      expect(r.body.error).toBe("unsupported_media_type");
    }
    expect((await ada.api.get("/v1/me")).body.user.avatar_url).toBeNull();
    expect(sniffImage(pngBytes())).toBe("image/png");
    expect(sniffImage(new TextEncoder().encode("RIFF0000WAVE"))).toBeNull();
  });

  it("refuses more than 32 KB, even without a length up front", async () => {
    const ada = await signUp("Ada", { passkey: false });
    expect((await upload(ada.api, pngBytes(CAP))).status).toBe(200);
    const big = await upload(ada.api, pngBytes(CAP + 1));
    expect(big.status).toBe(413);
    expect(big.body.error).toBe("payload_too_large");
    // A streamed body with no Content-Length stops at the cap.
    const chunk = pngBytes(16 * 1024);
    let sent = 0;
    const stream = new ReadableStream<Uint8Array>({
      pull(ctl) {
        if (sent >= 10) return ctl.close();
        sent++;
        ctl.enqueue(chunk);
      },
    });
    const streamed = await upload(ada.api, stream);
    expect(streamed.status).toBe(413);
    expect(sent).toBeLessThan(10);
  });

  it("needs a signed-in person and the CSRF header", async () => {
    const ada = await signUp("Ada", { passkey: false });
    expect((await upload(new Api(), pngBytes())).status).toBe(401);
    expect((await upload(ada.api, pngBytes(), "image/png", { "x-raptr": "0" })).status).toBe(403);
  });
});

describe("a provider's picture", () => {
  const GH = "https://avatars.githubusercontent.com/u/4242?v=4";
  const GH_SIZED = "https://avatars.githubusercontent.com/u/4242?v=4&s=256";

  it("is copied when an account is made, and offered again later", async () => {
    const png = pngBytes(500);
    images.set(GH_SIZED, imageResponse(png));
    const api = new Api();
    const r = await oauth(api, "github", {
      subject: subject(),
      email: uniqueEmail("octo"),
      name: "Octo Cat",
      avatar: GH,
    });
    expect(r.query.get("done")).toBe("1");
    const me = (await api.get("/v1/me")).body;
    expect(me.user.name).toBe("Octo Cat");
    expect(me.identities).toEqual([
      expect.objectContaining({ provider: "github", avatar_url: GH_SIZED }),
    ]);
    expect(me.user.avatar_url).toMatch(/\/v1\/avatars\/usr_\w+\?v=/);
    expect((await getAvatar(me.user.avatar_url)).bytes).toEqual(png);
    expect(fetchedImages).toEqual([GH_SIZED]);

    // Removed, then copied again on request.
    await api.del("/v1/me/avatar");
    const again = await api.post("/v1/me/avatar/from-provider", { provider: "github" });
    expect(again.status).toBe(200);
    expect(again.body.avatar_url).toBe(me.user.avatar_url);
    // A provider that isn't connected.
    expect((await api.post("/v1/me/avatar/from-provider", { provider: "google" })).status).toBe(
      404,
    );
    expect((await api.post("/v1/me/avatar/from-provider", {})).status).toBe(400);
  });

  it("asks Google and Discord for 256 pixels", async () => {
    const g = new Api();
    await oauth(g, "google", {
      subject: subject(),
      email: uniqueEmail("goo"),
      avatar: "https://lh3.googleusercontent.com/a/ACg8ocK=s96-c",
    });
    expect((await g.get("/v1/me")).body.identities[0].avatar_url).toBe(
      "https://lh3.googleusercontent.com/a/ACg8ocK=s256-c",
    );
    const d = new Api();
    const id = "80351110224678912";
    await oauth(d, "discord", {
      subject: id,
      email: uniqueEmail("disc"),
      avatar: "8342729096ea3675442027381ff50dfe",
    });
    expect((await d.get("/v1/me")).body.identities[0].avatar_url).toBe(
      `https://cdn.discordapp.com/avatars/${id}/8342729096ea3675442027381ff50dfe.webp?size=256`,
    );
    // A Discord "hash" that tries to change the path is dropped.
    const d2 = new Api();
    await oauth(d2, "discord", {
      subject: "80351110224678913",
      email: uniqueEmail("disc"),
      avatar: "../../evil",
    });
    expect((await d2.get("/v1/me")).body.identities[0].avatar_url).toBeNull();
    // The sign-ups had no picture to copy (none was served): they still worked, with none.
    expect((await g.get("/v1/me")).body.user.avatar_url).toBeNull();
  });

  it("never fetches from anywhere but the providers' image hosts", async () => {
    const hostile = [
      "http://avatars.githubusercontent.com/u/1",
      "https://avatars.githubusercontent.com:8443/u/1",
      "https://user:pw@avatars.githubusercontent.com/u/1",
      "https://avatars.githubusercontent.com.evil.example/u/1",
      "https://evil.example/avatars.githubusercontent.com/u/1",
      "https://169.254.169.254/latest/meta-data/",
      "https://localhost/x.png",
      "https://[::1]/x.png",
      "file:///etc/passwd",
      "javascript:alert(1)",
    ];
    for (const url of hostile) expect(providerAvatarUrl(url), url).toBeNull();
    // A provider profile with such a URL: recorded as none, and nothing is fetched.
    const api = new Api();
    await oauth(api, "github", {
      subject: subject(),
      email: uniqueEmail("ssrf"),
      avatar: "https://169.254.169.254/latest/meta-data/",
    });
    const me = (await api.get("/v1/me")).body;
    expect(me.identities[0].avatar_url).toBeNull();
    const none = await api.post("/v1/me/avatar/from-provider", { provider: "github" });
    expect(none.status).toBe(404);
    expect(none.body.error).toBe("no_avatar");
    // Even a stored URL that was somehow changed is checked again before fetching.
    await env.DB.prepare("UPDATE identities SET avatar_url = ? WHERE user_id = ?")
      .bind("https://internal.example/admin", me.user.id)
      .run();
    const tampered = await api.post("/v1/me/avatar/from-provider", { provider: "github" });
    expect(tampered.status).toBe(502);
    expect(tampered.body.error).toBe("avatar_fetch_failed");
    expect(fetchedImages).toEqual([]);
  });

  it("refuses redirects, non-images, pictures too big and bytes that aren't images", async () => {
    const api = new Api();
    const url = "https://avatars.githubusercontent.com/u/31337?v=4&s=256";
    await oauth(api, "github", {
      subject: subject(),
      email: uniqueEmail("limits"),
      avatar: "https://avatars.githubusercontent.com/u/31337?v=4",
    });
    const tryWith = async (answer: () => Response) => {
      images.set(url, answer);
      return api.post("/v1/me/avatar/from-provider", { provider: "github" });
    };
    const cases: [string, () => Response][] = [
      [
        "a redirect elsewhere",
        () => new Response(null, { status: 302, headers: { location: "http://169.254.169.254/" } }),
      ],
      ["not found", () => new Response("nope", { status: 404 })],
      ["HTML", imageResponse(pngBytes(), "text/html")],
      ["no type", () => new Response(pngBytes())],
      ["too big, said up front", imageResponse(pngBytes(CAP + 1))],
      [
        "too big, streamed without a length",
        () =>
          new Response(
            new ReadableStream({
              start(ctl) {
                for (let i = 0; i < 5; i++) ctl.enqueue(pngBytes(64 * 1024));
                ctl.close();
              },
            }),
            { headers: { "content-type": "image/png" } },
          ),
      ],
      [
        "an image type over HTML bytes",
        imageResponse(new TextEncoder().encode("<svg onload=x>") as Uint8Array<ArrayBuffer>),
      ],
      [
        "a GIF",
        imageResponse(
          new TextEncoder().encode("GIF89a....") as Uint8Array<ArrayBuffer>,
          "image/gif",
        ),
      ],
    ];
    for (const [what, answer] of cases) {
      const r = await tryWith(answer);
      expect(r.status, what).toBe(502);
      expect(r.body.error, what).toBe("avatar_fetch_failed");
    }
    expect((await api.get("/v1/me")).body.user.avatar_url).toBeNull();
    // Only ever that one URL, and the redirect wasn't followed.
    expect(new Set(fetchedImages)).toEqual(new Set([url]));
    // And a good one works.
    expect((await tryWith(imageResponse(pngBytes(), "image/png"))).status).toBe(200);
  });
});

describe("names and pictures where people appear", () => {
  it("shows them in members, invites, the invite preview and the audit log", async () => {
    const olive = await signUp("Olive", { passkey: false });
    const pic = (await upload(olive.api, pngBytes(100))).body.avatar_url;
    const org = (await olive.api.post("/v1/orgs", { name: "Crew" })).body.id;
    const inv = await olive.api.post(`/v1/orgs/${org}/invites`, { role: "viewer" });
    const list = await olive.api.get(`/v1/orgs/${org}/invites`);
    expect(list.body[0]).toMatchObject({ created_by_name: "Olive", created_by_avatar_url: pic });
    expect(list.body[0]).not.toHaveProperty("created_by");
    expect((await new Api().get(`/v1/invites/${inv.body.token}`)).body.inviter).toEqual({
      name: "Olive",
      avatar_url: pic,
    });
    const bob = await signUp("Bob", { passkey: false });
    await bob.api.post(`/v1/invites/${inv.body.token}/accept`);
    const members = await bob.api.get(`/v1/orgs/${org}/members`);
    expect(
      members.body.map((m: { name: string; avatar_url: string | null }) => [m.name, m.avatar_url]),
    ).toEqual([
      ["Olive", pic],
      ["Bob", null],
    ]);
    const audit = await olive.api.get(`/v1/orgs/${org}/audit`);
    const created = audit.body.find((r: { action: string }) => r.action === "org_created");
    expect(created).toMatchObject({ user_name: "Olive", user_avatar_url: pic });
  });
});

// Characters built from code points, so the test file holds no invisible ones itself.
const ch = (...cps: number[]) => String.fromCodePoint(...cps);

describe("names that hide or pose (review M1, M2, L5)", () => {
  it("refuses invisible names, filler letters and format characters", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const bad = [
      ch(0x200b), // zero-width space
      `Ada${ch(0x200b)}`,
      ch(0x3164), // Hangul filler
      ch(0x2800), // braille blank
      ch(0x115f, 0x1160),
      ch(0xffa0),
      `${ch(0x2060)}Ada`, // word joiner
      `A${ch(0x00ad)}da`, // soft hyphen
      `Ada${ch(0x061c)}`, // Arabic letter mark
      `${ch(0x202e)}gnp.exe`,
      "...",
      "- -",
    ];
    for (const name of bad) {
      const r = await ada.api.patch("/v1/me", { name });
      expect(r.status, JSON.stringify(name)).toBe(400);
    }
    // Emoji sequences keep their joiners and tags.
    const coder = `${ch(0x1f469, 0x200d, 0x1f4bb)} Ada`;
    const england = ch(0x1f3f4, 0xe0067, 0xe0062, 0xe0065, 0xe006e, 0xe0067, 0xe007f);
    for (const name of [coder, england, "Dr. Who", "J.R.R. Tolkien", "v1.2", "李小龍", "★"])
      expect((await ada.api.patch("/v1/me", { name })).status, name).toBe(200);
  });

  it("refuses names that read as links or domains", async () => {
    const ada = await signUp("Ada", { passkey: false });
    for (const name of [
      "https://raptr-support.example",
      "Visit raptr-support.com now",
      "evil.io",
      "ftp://x",
      "support.raptr.dev",
    ]) {
      const r = await ada.api.patch("/v1/me", { name });
      expect(r.status, name).toBe(400);
      expect(r.body.message).toMatch(/web address/);
    }
    // Names from providers are cleaned instead: a domain-like one falls back.
    expect(cleanName("www.evil.com")).toBeNull();
    expect(cleanName(` ${ch(0x200b)}Grace `)).toBe("Grace");
  });

  it("checks org names the same way, on create and rename", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const bad = [
      "Crew\r\nBcc: x@evil.test",
      `Crew ${ch(0x202e)}gnp.exe`,
      ch(0x3164),
      "raptr-billing.com",
      "",
      "x".repeat(101),
    ];
    for (const name of bad) {
      const r = await ada.api.post("/v1/orgs", { name });
      expect(r.status, JSON.stringify(name)).toBe(400);
    }
    const org = await ada.api.post("/v1/orgs", { name: "  SMP staff  " });
    expect(org.body.name).toBe("SMP staff");
    for (const name of bad)
      expect((await ada.api.patch(`/v1/orgs/${org.body.id}`, { name })).status).toBe(400);
    expect((await ada.api.patch(`/v1/orgs/${org.body.id}`, { name: "x".repeat(100) })).status).toBe(
      200,
    );
  });
});

describe("picture sizes in pixels (review L4)", () => {
  it("reads PNG, JPEG and WebP sizes, and refuses past 1024×1024", async () => {
    expect(imageSize(pngBytes(64, 300, 200), "image/png")).toEqual({ width: 300, height: 200 });
    expect(imageSize(jpegBytes(640, 480), "image/jpeg")).toEqual({ width: 640, height: 480 });
    expect(imageSize(webpBytes(1024, 768), "image/webp")).toEqual({ width: 1024, height: 768 });
    // VP8 (a key frame) and VP8L (lossless) headers too.
    const vp8 = webpBytes();
    vp8.set([0x56, 0x50, 0x38, 0x20], 12);
    vp8.set([0x9d, 0x01, 0x2a, 0x00, 0x02, 0x80, 0x01], 23);
    expect(imageSize(vp8, "image/webp")).toEqual({ width: 512, height: 384 });
    const vp8l = webpBytes();
    vp8l.set([0x56, 0x50, 0x38, 0x4c], 12);
    // width-1 = 99, height-1 = 49, packed in 14 bits each.
    const bits = 99 | (49 << 14);
    vp8l.set([0x2f, bits & 255, (bits >> 8) & 255, (bits >> 16) & 255, (bits >> 24) & 255], 20);
    expect(imageSize(vp8l, "image/webp")).toEqual({ width: 100, height: 50 });

    const ada = await signUp("Ada", { passkey: false });
    expect((await upload(ada.api, pngBytes(64, 1024, 1024))).status).toBe(200);
    const huge: [Uint8Array<ArrayBuffer>, string][] = [
      [pngBytes(64, 1025, 10), "image/png"],
      [pngBytes(64, 65535, 65535), "image/png"],
      [jpegBytes(2000, 100), "image/jpeg"],
      [webpBytes(4096, 4096), "image/webp"],
    ];
    for (const [bytes, type] of huge) {
      const r = await upload(ada.api, bytes, type);
      expect(r.status, type).toBe(400);
      expect(r.body.error).toBe("bad_image");
      expect(r.body.message).toMatch(/1024×1024/);
    }
    // Sizes that can't be read, or are zero, are refused too.
    const noIhdr = pngBytes(64);
    noIhdr.set([0x58, 0x58, 0x58, 0x58], 12);
    for (const [bytes, type] of [
      [noIhdr, "image/png"],
      [pngBytes(64, 0, 0), "image/png"],
      [new Uint8Array([0xff, 0xd8, 0xff, 0xd9]), "image/jpeg"],
      [webpBytes().slice(0, 20), "image/webp"],
    ] as [Uint8Array<ArrayBuffer>, string][]) {
      const r = await upload(ada.api, bytes, type);
      expect(r.status, type).toBe(400);
      expect(r.body.error).toBe("bad_image");
    }
  });

  it("refuses a provider picture that's too large in pixels", async () => {
    const url = "https://avatars.githubusercontent.com/u/777?v=4&s=256";
    images.set(url, imageResponse(pngBytes(64, 5000, 5000)));
    const api = new Api();
    await oauth(api, "github", {
      subject: subject(),
      email: uniqueEmail("big"),
      avatar: "https://avatars.githubusercontent.com/u/777?v=4",
    });
    expect((await api.get("/v1/me")).body.user.avatar_url).toBeNull();
    const r = await api.post("/v1/me/avatar/from-provider", { provider: "github" });
    expect(r.status).toBe(502);
  });
});

describe("serving pictures (review L3)", () => {
  it("caches for good only at the current version, and 404s with no-store once gone", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const first = (await upload(ada.api, pngBytes(80))).body.avatar_url as string;
    const a = await getAvatar(first);
    expect(a.res.headers.get("cache-control")).toBe("public, max-age=31536000, immutable");
    // Again (from the edge's copy now): the same answer.
    const again = await getAvatar(first);
    expect(again.bytes).toEqual(pngBytes(80));
    expect(again.res.headers.get("cache-control")).toBe("public, max-age=31536000, immutable");
    expect(again.res.headers.get("x-content-type-options")).toBe("nosniff");
    // A made-up or missing version: the current picture, not to be kept.
    const base = first.split("?")[0] as string;
    for (const url of [base, `${base}?v=AAAAAAAAAAAAAAAA`, `${base}?v=<script>`]) {
      const r = await getAvatar(url);
      expect(r.res.status, url).toBe(200);
      expect(r.res.headers.get("cache-control"), url).toBe("no-cache");
    }
    // A new picture: the old URL serves the new one, uncached.
    const second = (await upload(ada.api, pngBytes(90))).body.avatar_url as string;
    const old = await getAvatar(first);
    expect(old.bytes).toEqual(pngBytes(90));
    expect(old.res.headers.get("cache-control")).toBe("no-cache");
    await getAvatar(second); // now at the edge
    // Removed: 404 at every URL, not stored anywhere.
    await ada.api.del("/v1/me/avatar");
    for (const url of [first, second, base]) {
      const r = await getAvatar(url);
      expect(r.res.status, url).toBe(404);
      expect(r.res.headers.get("cache-control"), url).toBe("no-store");
    }
  });

  it("marks every API answer nosniff", async () => {
    for (const path of ["/health", "/v1/health", "/v1/me", "/v1/nope"]) {
      const res = await exports.default.fetch(`https://cloud.raptr.dev${path}`);
      expect(res.headers.get("x-content-type-options"), path).toBe("nosniff");
    }
  });
});

describe("outgoing calls (CL-17)", () => {
  it("give up after a timeout: providers, their pictures", async () => {
    outbound.length = 0;
    const api = new Api();
    const url = "https://avatars.githubusercontent.com/u/4242?v=4&s=256";
    images.set(url, imageResponse(pngBytes()));
    await oauth(api, "github", {
      subject: subject(),
      email: uniqueEmail("timeouts"),
      avatar: "https://avatars.githubusercontent.com/u/4242?v=4",
    });
    expect((await api.post("/v1/me/avatar/from-provider", { provider: "github" })).status).toBe(
      200,
    );
    // The code exchange, the profile, the emails and the picture: every one with a signal.
    expect(outbound.map((o) => new URL(o.url).host)).toEqual(
      expect.arrayContaining(["github.com", "api.github.com", "avatars.githubusercontent.com"]),
    );
    expect(outbound.filter((o) => !o.signal)).toEqual([]);
  });

  it("copies a Discord picture saved as a PNG link as a WebP (it fits the cap)", async () => {
    const api = new Api();
    const id = "80351110224678999";
    const hash = "8342729096ea3675442027381ff50dfe";
    await oauth(api, "discord", { subject: id, email: uniqueEmail("dpng"), avatar: hash });
    const me = (await api.get("/v1/me")).body;
    // As stored before Cloud asked for WebP.
    await env.DB.prepare("UPDATE identities SET avatar_url = ? WHERE user_id = ?")
      .bind(`https://cdn.discordapp.com/avatars/${id}/${hash}.png?size=256`, me.user.id)
      .run();
    const webp = `https://cdn.discordapp.com/avatars/${id}/${hash}.webp?size=256`;
    images.set(webp, imageResponse(webpBytes(), "image/webp"));
    expect((await api.post("/v1/me/avatar/from-provider", { provider: "discord" })).status).toBe(
      200,
    );
    expect(fetchedImages.at(-1)).toBe(webp);
    expect(fetchedImages.some((u) => u.endsWith(".png?size=256"))).toBe(false);
  });
});

describe("passkey names (CL-14)", () => {
  it("are checked before the ceremony is used up: they reach security notices", async () => {
    const ada = await signUp("Ada", { passkey: false });
    const opts = await ada.api.post("/v1/auth/passkeys/options");
    const bad = await ada.api.post("/v1/auth/passkeys", {
      flow_id: opts.body.flow_id,
      response: {},
      name: "Sign in at evil.example.com",
    });
    expect(bad.status).toBe(400);
    expect(bad.body.message).toBe("A passkey's name can't be a web address or a domain.");
    // The flow is still there to finish with a good name.
    const pk = await Passkey.create();
    const ok = await ada.api.post("/v1/auth/passkeys", {
      flow_id: opts.body.flow_id,
      response: await pk.register(opts.body.options),
      name: "  Chrome on macOS ",
    });
    expect(ok.status).toBe(200);
    expect(ok.body.name).toBe("Chrome on macOS");
  });
});
