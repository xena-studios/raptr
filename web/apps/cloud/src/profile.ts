// Profiles: the display name (users.name) and the picture, which Cloud stores itself
// (user_avatars). A provider's picture is copied, never hotlinked: provider URLs can track
// people and break. Copying one fetches only from the providers' own image hosts, over
// HTTPS, with no redirects, a timeout and a size cap.

import { b64url, sha256 } from "@raptr/protocol/link";
import type { Env } from "./env.ts";
import { ApiError, now } from "./util.ts";

/** Display names: 1 to 60 characters once trimmed. */
export const NAME_MAX = 60;

/** Control characters, bidirectional overrides and isolates (they can make a name read as
 *  someone else's), and line or paragraph separators. Zero-width joiners stay: emoji need
 *  them. */
const BAD_NAME_CHARS = /[\p{Cc}\u2028\u2029\u202A-\u202E\u2066-\u2069\uFEFF]/u;

/** A display name from a request, or 400 `bad_request` saying what's wrong with it. */
export function displayName(input: unknown): string {
  if (typeof input !== "string") throw new ApiError(400, "bad_request", '"name" must be a string.');
  const name = input.normalize("NFC").trim();
  if (!name) throw new ApiError(400, "bad_request", "Your name can't be empty.");
  if ([...name].length > NAME_MAX)
    throw new ApiError(400, "bad_request", `Your name can be at most ${NAME_MAX} characters.`);
  if (BAD_NAME_CHARS.test(name))
    throw new ApiError(400, "bad_request", "Your name can't contain control characters.");
  return name;
}

/** A name from somewhere we don't control (a provider profile, an email's local part):
 *  cleaned to fit, or null if nothing is left. */
export function cleanName(input: string | null | undefined): string | null {
  if (!input) return null;
  const chars = [...input.normalize("NFC").replace(new RegExp(BAD_NAME_CHARS, "gu"), "").trim()];
  const name = chars.slice(0, NAME_MAX).join("").trim();
  return name || null;
}

/** The name a new account gets: the one given, else the email's local part. */
export function newAccountName(given: string | null | undefined, email: string): string {
  return cleanName(given) ?? cleanName(email.split("@")[0]) ?? "Raptr user";
}

// --- Pictures --------------------------------------------------------------------------------

/** At most 200 KB. The app sends a 256×256 WebP, a few KB. */
export const AVATAR_MAX = 200 * 1024;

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

/** Checks a picture: an allowed type by its magic bytes, at most 200 KB. */
export function checkImage(bytes: Uint8Array): ImageType {
  if (bytes.length === 0) throw new ApiError(400, "bad_image", "That picture is empty.");
  if (bytes.length > AVATAR_MAX)
    throw new ApiError(413, "payload_too_large", "That picture is too big (200 KB at most).");
  const type = sniffImage(bytes);
  if (!type) throw new ApiError(400, "bad_image", "A picture must be a WebP, PNG or JPEG image.");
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

/** Stores a checked picture for a user (replacing theirs); its URL. */
export async function saveAvatar(
  env: Env,
  userId: string,
  bytes: Uint8Array<ArrayBuffer>,
  type: ImageType,
): Promise<string> {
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
 * content type, at most 200 KB (read in a stream, never more), then the magic-byte check.
 */
export async function fetchProviderAvatar(
  input: string,
): Promise<{ bytes: Uint8Array<ArrayBuffer>; type: ImageType }> {
  const url = providerAvatarUrl(input);
  if (!url) throw fetchFailed();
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
  const sniffed = sniffImage(bytes);
  if (!sniffed) throw fetchFailed();
  return { bytes, type: sniffed };
}
