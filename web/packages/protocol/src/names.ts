// Display and organisation names, as Raptr Cloud takes them: 1 to 60 characters (100 for
// an organisation) once trimmed, something visible, no control or invisible characters,
// and nothing that reads as a web address or a domain (names show up in emails and
// invites). Cloud has the last word; this lets the app say so before asking.

const BAD_CHARS =
  /[\p{Cc}\u2028\u2029\u3164\u2800\u115F\u1160\uFFA0]|(?![\u200D\u{E0020}-\u{E007F}])\p{Cf}/u;
const VISIBLE = /[\p{L}\p{N}\p{S}]/u;
const LOOKS_LIKE_URL = /[a-z][a-z0-9+.-]*:\/\/|[\p{L}\p{N}-]\.[a-z]{2,63}(?![\p{L}\p{N}])/iu;

/** What's wrong with a name, in words ("Your name can't be empty."), or null. `links`: it
 *  may read as a domain (a machine's name can be its hostname, `mc.example.net`). */
export function nameProblem(
  input: string,
  what = "Your name",
  max = 60,
  opts: { links?: boolean } = {},
): string | null {
  const name = input.normalize("NFC").trim();
  if (!name) return `${what} can't be empty.`;
  if ([...name].length > max) return `${what} can be at most ${max} characters.`;
  if (BAD_CHARS.test(name)) return `${what} can't contain control or invisible characters.`;
  if (!VISIBLE.test(name)) return `${what} needs at least one letter, digit or symbol.`;
  if (!opts.links && LOOKS_LIKE_URL.test(name))
    return `${what} can't be a web address or a domain.`;
  return null;
}
