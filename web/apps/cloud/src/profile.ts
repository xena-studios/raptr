// Profiles: the display name (users.name) and the picture, which Cloud stores itself
// (user_avatars). A provider's picture is copied, never hotlinked: provider URLs can track
// people and break. Copying one fetches only from the providers' own image hosts, over
// HTTPS, with no redirects, a timeout and a size cap.

import { b64url, sha256 } from "@raptr/protocol/link";
import type { Env } from "./env.ts";
import { ApiError, now } from "./util.ts";

/** Display names: 1 to 60 characters once trimmed. Org names (orgs.ts) follow the same
 *  rules, up to 100. */
export const NAME_MAX = 60;

/**
 * Characters no name may hold: control characters; format characters (bidirectional
 * overrides and isolates, zero-width spaces, invisible operators), except the zero-width
 * joiner and the tag characters emoji sequences need; line and paragraph separators; and
 * the blank "letters" (Hangul fillers, the braille blank) that would make a name look empty.
 */
const BAD_NAME_CHARS =
  /[\p{Cc}\u2028\u2029\u3164\u2800\u115F\u1160\uFFA0]|(?![\u200D\u{E0020}-\u{E007F}])\p{Cf}/u;
const BAD_NAME_CHARS_ALL = new RegExp(BAD_NAME_CHARS, "gu");

/** Something a person can see: a letter, a digit or a symbol. */
const VISIBLE = /[\p{L}\p{N}\p{S}]/u;

/** A web address or a domain (`https://…`, `raptr-support.com`): names show up in emails
 *  and invites, and must not read as links. */
const LOOKS_LIKE_URL = /[a-z][a-z0-9+.-]*:\/\/|[\p{L}\p{N}-]\.[a-z]{2,63}(?![\p{L}\p{N}])/iu;

/** Why a name (already trimmed) isn't allowed, or null. `links`: it may read as a domain
 *  (a machine's hostname, `mc.example.net`), for names that never reach an email. */
function nameProblem(name: string, max: number, links = false): string | null {
  if (!name) return "can't be empty";
  if ([...name].length > max) return `can be at most ${max} characters`;
  if (BAD_NAME_CHARS.test(name)) return "can't contain control or invisible characters";
  if (!VISIBLE.test(name)) return "needs at least one letter, digit or symbol";
  if (!links && LOOKS_LIKE_URL.test(name)) return "can't be a web address or a domain";
  return null;
}

/** A name from a request (a display name, or with `what` and `max` an org's, a passkey's,
 *  a token's…), or 400 `bad_request` saying what's wrong with it. */
export function checkName(
  input: unknown,
  what = "Your name",
  max = NAME_MAX,
  opts: { links?: boolean } = {},
): string {
  if (typeof input !== "string") throw new ApiError(400, "bad_request", '"name" must be a string.');
  const name = input.normalize("NFC").trim();
  const problem = nameProblem(name, max, opts.links);
  if (problem) throw new ApiError(400, "bad_request", `${what} ${problem}.`);
  return name;
}

/** Whether a name (as stored) is fit for an email: no web addresses or domains. */
export const nameFitsEmail = (name: string): boolean => nameProblem(name, 200) === null;

/** A name sent by software rather than typed (a machine's hostname, a desktop's "Raptr on
 *  …"): cleaned of control and invisible characters and cut to `max`, or `fallback` when
 *  nothing visible is left. Never refused, so pairing and signing in can't fail on it. */
export function fitName(
  input: string | null | undefined,
  fallback: string,
  max: number,
  opts: { links?: boolean } = {},
): string {
  if (!input) return fallback;
  const chars = [...input.normalize("NFC").replace(BAD_NAME_CHARS_ALL, "").trim()];
  const name = chars.slice(0, max).join("").trim();
  return nameProblem(name, max, opts.links) ? fallback : name;
}

/** A display name from a request: 1 to 60 characters, visible, not a web address. */
export const displayName = (input: unknown): string => checkName(input);

/** A name from somewhere we don't control (a provider profile, an email's local part):
 *  cleaned to fit, or null if what's left still isn't a name. */
export function cleanName(input: string | null | undefined): string | null {
  if (!input) return null;
  const chars = [...input.normalize("NFC").replace(BAD_NAME_CHARS_ALL, "").trim()];
  const name = chars.slice(0, NAME_MAX).join("").trim();
  return nameProblem(name, NAME_MAX) ? null : name;
}

/** The name a new account gets: the one given, else the email's local part (`ada.l` is
 *  "ada l", so it can't read as a domain), else "Raptr user". */
export function newAccountName(given: string | null | undefined, email: string): string {
  const local = (email.split("@")[0] ?? "").replace(/[._+]+/g, " ");
  return cleanName(given) ?? cleanName(local) ?? "Raptr user";
}

// --- Pictures --------------------------------------------------------------------------------

/** At most 32 KB: the app sends a 256×256 WebP of a few KB, and providers' pictures are
 *  asked for at 256 px. Pictures live in D1, so this keeps the database small. */
export const AVATAR_MAX = 32 * 1024;

/** The error for a picture over AVATAR_MAX. */
export const tooBig = () =>
  new ApiError(413, "payload_too_large", "That picture is too big (32 KB at most).");

export type ImageType = "image/webp" | "image/png" | "image/jpeg";
export const IMAGE_TYPES: readonly ImageType[] = ["image/webp", "image/png", "image/jpeg"];

/** The image type the bytes start with (WebP, PNG or JPEG), whatever anyone says it is. */
export function sniffImage(b: Uint8Array): ImageType | null {
  const at = (i: number, ...xs: number[]) => xs.every((x, j) => b[i + j] === x);
  if (b.length >= 8 && at(0, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a)) return "image/png";
  if (b.length >= 3 && at(0, 0xff, 0xd8, 0xff)) return "image/jpeg";
  // RIFF <size> WEBP
  if (b.length >= 12 && at(0, 0x52, 0x49, 0x46, 0x46) && at(8, 0x57, 0x45, 0x42, 0x50))
    return "image/webp";
  return null;
}

/** Pictures are at most 1024 pixels a side (the app sends 256). */
export const AVATAR_MAX_SIDE = 1024;

/** An image's width and height from its header (PNG IHDR, JPEG SOFn, WebP VP8, VP8L or
 *  VP8X), or null if they can't be read. */
export function imageSize(
  b: Uint8Array,
  type: ImageType,
): { width: number; height: number } | null {
  const u16be = (i: number) => ((b[i] ?? 0) << 8) | (b[i + 1] ?? 0);
  const u16le = (i: number) => (b[i] ?? 0) | ((b[i + 1] ?? 0) << 8);
  const u24le = (i: number) => u16le(i) | ((b[i + 2] ?? 0) << 16);
  const u32be = (i: number) => u16be(i) * 65536 + u16be(i + 2);
  const tag = (i: number) => String.fromCharCode(...b.subarray(i, i + 4));
  if (type === "image/png") {
    if (b.length < 24 || tag(12) !== "IHDR") return null;
    return { width: u32be(16), height: u32be(20) };
  }
  if (type === "image/jpeg") {
    // Walk the segments to the first start-of-frame (SOF0–SOF15 but DHT, JPG and DAC).
    let i = 2;
    while (i + 9 < b.length) {
      if (b[i] !== 0xff) return null;
      const marker = b[i + 1] as number;
      if (marker === 0xff) {
        i++;
        continue;
      }
      if (marker === 0xd8 || (marker >= 0xd0 && marker <= 0xd7) || marker === 0x01) {
        i += 2;
        continue;
      }
      if (marker === 0xd9 || marker === 0xda) return null;
      const length = u16be(i + 2);
      if (length < 2) return null;
      if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker))
        return { height: u16be(i + 5), width: u16be(i + 7) };
      i += 2 + length;
    }
    return null;
  }
  if (b.length < 30) return null;
  const chunk = tag(12);
  if (chunk === "VP8 ") {
    // A key frame: its start code, then 14-bit width and height.
    if (b[23] !== 0x9d || b[24] !== 0x01 || b[25] !== 0x2a) return null;
    return { width: u16le(26) & 0x3fff, height: u16le(28) & 0x3fff };
  }
  if (chunk === "VP8L") {
    if (b[20] !== 0x2f) return null;
    const bits = (b[21] ?? 0) | ((b[22] ?? 0) << 8) | ((b[23] ?? 0) << 16) | ((b[24] ?? 0) << 24);
    return { width: (bits & 0x3fff) + 1, height: ((bits >>> 14) & 0x3fff) + 1 };
  }
  if (chunk === "VP8X") return { width: u24le(24) + 1, height: u24le(27) + 1 };
  return null;
}

/** Checks a picture: an allowed type by its magic bytes, at most 32 KB, and at most
 *  1024×1024 by its header (a small file can't claim a huge canvas). */
export function checkImage(bytes: Uint8Array): ImageType {
  if (bytes.length === 0) throw new ApiError(400, "bad_image", "That picture is empty.");
  if (bytes.length > AVATAR_MAX) throw tooBig();
  const type = sniffImage(bytes);
  if (!type) throw new ApiError(400, "bad_image", "A picture must be a WebP, PNG or JPEG image.");
  const size = imageSize(bytes, type);
  if (!size || size.width < 1 || size.height < 1)
    throw new ApiError(400, "bad_image", "That picture's size can't be read.");
  if (size.width > AVATAR_MAX_SIDE || size.height > AVATAR_MAX_SIDE)
    throw new ApiError(
      400,
      "bad_image",
      `A picture can be at most ${AVATAR_MAX_SIDE}×${AVATAR_MAX_SIDE} pixels.`,
    );
  return type;
}

/** A picture's URL: absolute (the desktop app shows it too), versioned by its hash. */
export function avatarUrl(
  env: Env,
  userId: string,
  hash: string | null | undefined,
): string | null {
  if (!hash) return null;
  return `${env.CLOUD_URL.replace(/\/+$/, "")}/v1/avatars/${encodeURIComponent(userId)}?v=${hash}`;
}

/** The edge's copy of pictures: kept 5 minutes (browsers keep theirs for good, by the
 *  versioned URL), and dropped here when the picture changes or goes. */
export const AVATAR_EDGE_TTL = 300;

function edgeCache(): Cache | null {
  return (globalThis as unknown as { caches?: { default?: Cache } }).caches?.default ?? null;
}

/** Drops the edge's copy of a user's current picture (best effort: this data centre's). */
export async function forgetAvatar(env: Env, userId: string): Promise<void> {
  const row = await env.DB.prepare("SELECT hash FROM user_avatars WHERE user_id = ?")
    .bind(userId)
    .first<{ hash: string }>();
  const key = avatarUrl(env, userId, row?.hash);
  if (key)
    await edgeCache()
      ?.delete(key)
      .catch(() => false);
}

/** A cached picture for this URL, if the edge has one. */
export async function cachedAvatar(key: string): Promise<Response | null> {
  return (
    (await edgeCache()
      ?.match(key)
      .catch(() => undefined)) ?? null
  );
}

/** Keeps a picture at the edge for a few minutes. */
export async function cacheAvatar(key: string, bytes: ArrayBuffer, type: string): Promise<void> {
  await edgeCache()
    ?.put(
      key,
      new Response(bytes, {
        headers: { "Content-Type": type, "Cache-Control": `public, max-age=${AVATAR_EDGE_TTL}` },
      }),
    )
    .catch(() => {});
}

/** Stores a checked picture for a user (replacing theirs); its URL. */
export async function saveAvatar(
  env: Env,
  userId: string,
  bytes: Uint8Array<ArrayBuffer>,
  type: ImageType,
): Promise<string> {
  await forgetAvatar(env, userId);
  const hash = b64url(await sha256(bytes)).slice(0, 16);
  await env.DB.prepare(
    `INSERT INTO user_avatars (user_id, content_type, bytes, hash, updated_at) VALUES (?, ?, ?, ?, ?)
     ON CONFLICT (user_id) DO UPDATE SET content_type = excluded.content_type,
       bytes = excluded.bytes, hash = excluded.hash, updated_at = excluded.updated_at`,
  )
    .bind(userId, type, bytes, hash, now())
    .run();
  return avatarUrl(env, userId, hash) as string;
}

// --- Provider pictures -------------------------------------------------------------------------

/** The only hosts a provider picture is copied from. */
export const AVATAR_HOSTS = [
  "avatars.githubusercontent.com",
  "lh3.googleusercontent.com",
  "cdn.discordapp.com",
] as const;

/** A provider picture URL as given, if it's HTTPS on an allowed host (no port, no
 *  credentials), else null. */
export function providerAvatarUrl(input: unknown): string | null {
  if (typeof input !== "string" || input.length > 1000) return null;
  let url: URL;
  try {
    url = new URL(input);
  } catch {
    return null;
  }
  if (url.protocol !== "https:" || url.port || url.username || url.password) return null;
  if (!(AVATAR_HOSTS as readonly string[]).includes(url.hostname)) return null;
  url.hash = "";
  return url.toString();
}

/** Copying a provider picture gives up after this long. */
const FETCH_TIMEOUT = 5000;

const fetchFailed = () =>
  new ApiError(
    502,
    "avatar_fetch_failed",
    "We couldn't get that picture from the provider. Try again, or upload one.",
  );

/**
 * Downloads a provider picture: an allowlisted HTTPS URL, no redirects, an image
 * content type, at most 32 KB (read in a stream, never more), then the magic-byte check.
 */
export async function fetchProviderAvatar(
  input: string,
): Promise<{ bytes: Uint8Array<ArrayBuffer>; type: ImageType }> {
  let url = providerAvatarUrl(input);
  if (!url) throw fetchFailed();
  // Discord pictures saved before they were asked for as WebP: a PNG is often too big.
  const u = new URL(url);
  if (u.hostname === "cdn.discordapp.com" && u.pathname.endsWith(".png")) {
    u.pathname = `${u.pathname.slice(0, -4)}.webp`;
    url = u.toString();
  }
  let res: Response;
  try {
    res = await fetch(url, {
      redirect: "manual",
      headers: { Accept: "image/webp,image/png,image/jpeg", "User-Agent": "raptr-cloud" },
      signal: AbortSignal.timeout(FETCH_TIMEOUT),
    });
  } catch {
    throw fetchFailed();
  }
  const type = (res.headers.get("content-type") ?? "").split(";")[0]?.trim().toLowerCase();
  const declared = Number(res.headers.get("content-length") ?? "0");
  if (res.status !== 200 || !type?.startsWith("image/") || declared > AVATAR_MAX || !res.body) {
    await res.body?.cancel();
    throw fetchFailed();
  }
  const chunks: Uint8Array[] = [];
  let size = 0;
  const reader = res.body.getReader();
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      size += value.byteLength;
      if (size > AVATAR_MAX) {
        await reader.cancel();
        throw fetchFailed();
      }
      chunks.push(value);
    }
  } catch (e) {
    if (e instanceof ApiError) throw e;
    throw fetchFailed();
  }
  const bytes = new Uint8Array(size);
  let at = 0;
  for (const c of chunks) {
    bytes.set(c, at);
    at += c.byteLength;
  }
  try {
    return { bytes, type: checkImage(bytes) };
  } catch {
    throw fetchFailed();
  }
}
