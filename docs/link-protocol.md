# Raptr Link protocol

The wire contract between Raptr Cloud (`web/apps/cloud`), engines (`raptr-core`'s Link
client) and clients (`@raptr/protocol`'s `websocket` transport, the app, the desktop). It is
steps 2 (remote machines) and 3 (teams) of
[decision 0011](decisions/0011-beta-and-remote-machines.md), building on
[0002](decisions/0002-link-and-tunnel.md) and [0005](decisions/0005-organisations.md).

The Cloud service is the reference implementation. When this document and the code
disagree, that's a bug in one of them; fix both together. Shared test vectors live in
[`web/apps/cloud/test/vectors/e2e.json`](../web/apps/cloud/test/vectors/e2e.json) (see
[Test vectors](#test-vectors)).

Raptr Cloud is optional: the app and the engine work fully without it.

## Conventions

- **Binary values** are base64url **without padding** (RFC 4648 §5). Decoders must refuse
  padding, `+`, `/` and non-canonical trailing bits.
- **Text** is UTF-8. **JSON** everywhere, one object per HTTP body or WebSocket message.
- **Times** are integer unix seconds (`ts`, `iat`, `exp`, `created_at`, `last_seen`, …).
- **Ids** are opaque strings. Today they look like `usr_…`, `org_…`, `dev_…`, `mch_…`,
  `inv_…` (invites), `sva_…` (service accounts) and `apt_…` (API tokens): a prefix and 24
  lowercase base32 characters. Nobody should parse them. A passkey's
  id is its WebAuthn credential id.
- **Codes** people type (pairing and desktop sign-in) are 8 characters from
  `ABCDEFGHJKMNPQRSTUVWXYZ23456789` (no 0/O, 1/I/L), shown as `ABCD-EFGH`. Input is
  case-insensitive, and spaces and dashes are ignored.
- The Cloud base URL defaults to `https://cloud.raptr.dev`; the app has a setting for it, and
  self-hosters run their own. Below, paths are relative to it.

## Keys and identities

| Key | Type | Held by | Published / pinned |
|---|---|---|---|
| Cloud signing key | Ed25519 | the Worker secret `LINK_SIGNING_KEY` (private JWK or PKCS#8) | `GET /v1/keys`; returned at pairing and **pinned by the engine** in `link.toml` |
| Machine key | Ed25519 | the engine, `<data>/link.toml` (0600) | registered at `POST /v1/pair/start`; listed as `public_key` in `GET /v1/machines` |
| Device key | P-256 ECDH | each client device (web: non-extractable in IndexedDB; desktop: a 0600 file; an API token: its third part) | registered at sign-in, `POST /v1/devices/:id/key`, or made with the API token; carried in every link token (`dk`) |

Public keys on the wire: Ed25519 as the raw 32 bytes; P-256 as the 65-byte uncompressed
SEC1 point (`0x04 || x || y`). Key ids (`kid`) are RFC 7638 JWK thumbprints (SHA-256,
base64url).

An account is a user with an **email** (required, verified, one account per address) and a
**personal org** (role `owner`). Passkeys and an authenticator app are optional second
factors.
Machines belong to orgs (`org_id`). A personal user never needs more; to work with others
they invite people into their personal org, or create more orgs ([Teams](#teams)).

## HTTP API

All under `/v1`. Rules for every endpoint:

- **CSRF:** every `POST`, `PUT`, `PATCH` and `DELETE` must carry `X-Raptr: 1`, from every
  client (browser, desktop, engine, scripts). Without it: `403 csrf`.
- **Auth,** where needed, is one of
  - the browser session cookie `__Host-raptr_session` (HttpOnly, Secure, SameSite=Lax, Path=/, no Domain,
    30 days), set by sign-up and sign-in,
  - `Authorization: Bearer rdt_…`, a desktop device token, or
  - `Authorization: Bearer rat_…`, an [API token](#service-accounts-and-api-tokens), which
    only the four endpoints marked "token" below accept (`403 forbidden` elsewhere).
  A request with none (or a revoked or expired one) gets `401 unauthorized`.
- **One origin.** The web app is served by the same Worker, from the same origin
  (`https://cloud.raptr.dev`): static assets, with `/v1/*` and `/health` always reaching
  the API. So the browser's calls are same-origin, and its session cookie first-party.
- **CORS** allows only the other app origins `APP_ORIGIN` lists (comma-separated; in
  production it's just `https://cloud.raptr.dev`, so nothing), such as the Vite dev
  server, with credentials, for `GET POST PUT PATCH DELETE` and the headers
  `Content-Type`, `Authorization`, `X-Raptr`. The desktop app never needs it: Rust makes
  its Cloud calls.
- **Bodies** are JSON objects of at most 64 KiB (`413 payload_too_large`); an empty body
  counts as `{}`. (`PUT /me/avatar` alone takes raw image bytes.)
- **Responses** carry `Cache-Control: no-store` (except `GET /v1/keys`, cacheable for
  5 minutes, and pictures, cached for good).
- **Errors** are `{"error": "<code>", "message": "<friendly English>"}` with the status
  below. Clients branch on `error`, and may show `message`.

### Error codes

| Status | `error` | Meaning |
|---|---|---|
| 400 | `bad_request` | A field is missing, the wrong type or too long |
| 400 | `webauthn_failed` | The passkey response didn't verify, or the ceremony expired (5 min) or was already used |
| 400 | `invalid_token` | An emailed link that is wrong, expired (15 min), already used, or (`email/confirm`) for another account |
| 400 | `email_mismatch` | `DELETE /me`: the typed email isn't the account's |
| 400 | `bad_image` | A picture that isn't a WebP, PNG or JPEG by its magic bytes, is empty, or isn't the type its `Content-Type` says |
| 400 | `wrong_code` | An authenticator or recovery code that isn't right, or was used already |
| 400 | `mfa_expired` | A second-step flow that expired (5 min), was used, or had 5 wrong tries |
| 400 | `authorization_pending` | Polling: nobody has approved yet (RFC 8628) |
| 400 | `slow_down` | Polling faster than `interval`; wait longer between polls (RFC 8628) |
| 400 | `expired_token` | Polling: the code expired, was already used, or never existed (RFC 8628) |
| 400 | `access_denied` | Polling: the user declined the sign-in (RFC 8628) |
| 401 | `unauthorized` | Not signed in, revoked, or a bad or used ticket |
| 401 | `bad_signature` | An engine signature didn't verify, or its `ts` is more than 5 minutes off |
| 403 | `csrf` | `X-Raptr: 1` missing |
| 403 | `second_factor_required` | A change that needs a fresh check (a passkey, an authenticator code or a recovery code) sent without one |
| 403 | `forbidden` | Signed in, but not allowed (another device's key, a role that can't do it, an API token outside its endpoints, a token that would grant nothing, a cookie from a foreign Origin on the WebSocket) |
| 404 | `not_found` | No such endpoint, or nothing the caller can see by that id (another org's machine, an org you're not in) |
| 404 | `invalid_code` | A pairing or sign-in code that is wrong, expired or already used |
| 404 | `invalid_invite` | An invite that is wrong, used, revoked or expired |
| 404 | `no_avatar` | `POST /me/avatar/from-provider`: that provider account has no picture |
| 404 | `not_enabled` | A provider this Cloud isn't set up for (no client id and secret) |
| 409 | `conflict` | That passkey is already registered |
| 409 | `email_in_use` | `email/confirm`: that address is another account's |
| 409 | `totp_enabled` | Setting up the authenticator app while it's on |
| 409 | `totp_unreadable` | The authenticator's sealed secret can't be opened (the signing key changed): use a passkey or recovery code, then set it up again |
| 409 | `two_factor_off` | New recovery codes for an account without a second factor |
| 409 | `last_owner` | The change would leave the org without an owner |
| 409 | `already_member` | Accepting an invite to an org you're already in |
| 409 | `org_not_empty` | Deleting an org that still has machines |
| 409 | `sole_owner` | `DELETE /me` while the account is the only owner of an org with other members |
| 409 | `device_key_missing` | The device has no E2E key yet, so no link token can be minted |
| 413 | `payload_too_large` | Body over 64 KiB, or a picture over 32 KB |
| 415 | `unsupported_media_type` | `PUT /me/avatar` without `Content-Type: image/webp`, `image/png` or `image/jpeg` |
| 426 | `upgrade_required` | A WebSocket endpoint called without `Upgrade: websocket` |
| 429 | `rate_limited` | Too many tries; see `Retry-After` (seconds) |
| 500 | `internal` | Our fault |
| 502 | `avatar_fetch_failed` | Copying a provider's picture failed (not an allowed host, a redirect, not an image, over 32 KB, or over 5 seconds) |
| 503 | `email_not_configured` | Email sign-in on a Cloud with no sender (`RESEND_API_KEY`, `EMAIL_FROM`) |
| 503 | `email_unavailable` | The sender can't send right now (Cloud's daily email budget, Resend's quota or rate limit, or any other failure); the app suggests trying again soon or another sign-in method |

### Rate limits

Fixed windows counted in D1, per client address (`CF-Connecting-IP`; IPv6 by its /64),
some per network too (IPv4 /24, IPv6 /48: one customer of a host usually holds a whole
/48), and for signed-in calls per account. A row goes in the hourly cleanup once its
window has ended, so an address-keyed row (an hour's window at most) is kept under two
hours; rows keyed by an account, an org or a hashed email address, with day-long windows,
at most about 25 hours.

| Bucket | Endpoints | Limit |
|---|---|---|
| auth | `auth/login/*`, `auth/oauth/*`, `auth/email/verify`, `auth/mfa/*` | 30 per 10 min per address |
| email-start | `auth/email/start` (per address); `auth/email/change` (per account) | 10 per hour |
| email-start-net | `auth/email/start` | 30 per hour per network (/48, /24) |
| email-global | every email Cloud sends | `EMAIL_DAILY_LIMIT` a day in all (90 by default, below Resend's 100); sign-in links, email changes and invites stop at four fifths of it, the last fifth is for security notices. Past it: `503 email_unavailable`, logged as `email budget exhausted` |
| email-target | `auth/email/start`, `auth/email/change` | 5 per hour per email address (counted by its hash), wherever asked from |
| invite-email | `POST /orgs/:id/invites` with `email` | 20 per hour per account; 5 per day for an account under a day old (invite-email-new) |
| invite-email-ip | `POST /orgs/:id/invites` with `email` | 20 per hour per address |
| invite-email-org | `POST /orgs/:id/invites` with `email` | 50 per day per org |
| invite-target | `POST /orgs/:id/invites` with `email` | 3 per day per recipient (by its hash; apart from email-target, so invites can't use up someone's sign-in links) |
| profile | `PATCH /me`, `PUT /me/avatar`, `POST /me/avatar/from-provider` | 30 per hour per account |
| mfa-user | `auth/mfa/verify`, `auth/totp/enable`, and every fresh check (`code` or `passkey` in a body) | 10 per 10 min per account |
| pair-start | `pair/start` | 10 per hour per address |
| pair-claim | `pair/claim` (every attempt, right or wrong) | 10 per 10 min per address |
| pair-claim-user | `pair/claim` | 20 per 10 min per account |
| pair-claim-failed-user | wrong or expired codes on `pair/claim` | 10 per 10 min per account |
| pair-claim-failed-net | wrong or expired codes on `pair/claim` | 30 per 10 min per network (/48, /24) |
| pair-claim-failed | wrong or expired codes on `pair/claim`, from everyone | 20,000 per 10 min in all, a breaker far above what one account or network can reach; past it, every claim gets 429 |
| pair-poll | `pair/poll`, `pair/confirm` | 600 per 10 min per address (plus `slow_down`) |
| device-code | `device/code` | 10 per hour per address |
| device-approve | `device/lookup`, `device/approve` | 20 per 10 min per address |
| device-approve-user | `device/lookup`, `device/approve` | 20 per 10 min per account |
| device-token | `device/token` | 600 per 10 min per address (plus `slow_down`) |

### Accounts and sign-in

**An account is its email.** Every account has exactly one email, verified, unique and
stored lowercased. Accounts are made by an emailed link, or by GitHub, Google or Discord
when the provider gives a verified email; a passkey can't make an account. **Two-factor
authentication** is on when the account has a passkey or an authenticator app (TOTP):
every email-link or provider sign-in then finishes with one of them, or a recovery code.
A passkey also signs in on its own (no email, no second step: with user verification it's
two factors already).

Email is how Cloud works, so it needs a sender (Resend, [Deploying](#deploying)). In
tests and local development (`EMAIL_DEV_LOG=1`, or a loopback `CLOUD_URL` without a
sender) emails are written to the log as `[raptr email] {"to","subject","text","type"}`
instead. In production without a sender, email sign-in answers
`503 email_not_configured`. GitHub, Google and Discord are each on only when set up.

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `GET /auth/methods` | – | | `{ passkey: true, github, google, discord, email }` (booleans) |
| `GET /me` | yes | | `{ user: { id, name, email, created_at, avatar_url }, org: { id, name, role }, device_id, passkeys: [{ id, name, created_at, last_used_at }], identities: [{ provider, email, avatar_url, created_at, last_used_at }], totp, two_factor, recovery_codes_left }` |
| `POST /auth/logout` | yes | `{}` | `{ ok: true }`; ends the session **and revokes the calling device** |

Every browser sign-in, whatever the method, is a **device** (kind `web`), made with the
browser's E2E key if `device.public_key` is given. A browser that kept its `device_id`
from an earlier sign-in sends it (top level, next to `device`) and keeps that device (and
its key), as long as it belongs to the same user and isn't revoked. Sign-ins are audited
as `signed_up` / `signed_in` with the method (`email`, `github`, `google`, `discord`,
`passkey`) as the detail.

**Email links.** Links carry their token in the fragment, so it stays out of logs and
Referer headers: `<origin>/signin/email#token=…` to sign in, `#confirm=…` to confirm a new
address. Tokens are 32 random bytes; Cloud keeps their SHA-256 for 15 minutes, single use.
**Opening a link never uses it:** mail security scanners open links, and some run scripts.
The page asks `link` what the token is for and shows "Sign in as <email>" (or the new
address to confirm) with a button; only the button posts the token to `verify` or `confirm`.

Emails are transactional: plain text and HTML, from `EMAIL_FROM` with replies to
`EMAIL_REPLY_TO`, no unsubscribe link and no tracking (Resend's open and click tracking
stay off, so links are never rewritten). One layout (`src/email.ts`), in the site's and
app's look: a preheader; the "RAPTR | CLOUD" lockup as a 2x PNG (SVG doesn't show in
Gmail or Outlook); a heading; one button with the link spelled out under it and when it
expires; a "didn't ask for this" line; and a footer (why this address got it, "Raptr
Cloud is run by Xena Studios", support@raptr.dev, raptr.dev and the privacy policy, then
the XENA mark and the copyright, as on every Xena site). Tables and inline styles, at
most 600px wide, Daylight inline (so it reads right where a client drops the `<style>`
block) and the Console where a client says it's dark (`prefers-color-scheme`, or
Outlook.com's `data-ogsc`); where a client forces its own dark mode without saying so
(the Gmail apps, Outlook on Windows), it recolours the text and the Daylight lockup's
hairline halo keeps it readable. All it loads is the same for everyone, from
`https://raptr.dev/email/` (web/apps/site/public/email, drawn by the site's `pnpm og`:
the lockup in each theme, the XENA mark, and Hanken Grotesk and JetBrains Mono for
clients with web fonts), so the site deploys before (or with) a change to them; emails
already sent keep pointing there, so those paths stay put. `web/apps/cloud/test/emails/` has every one rendered, and
`pnpm -C web/apps/cloud emails:preview` writes them in more states to
`web/apps/cloud/emails-preview/`. Each carries a Resend tag `type`
(`sign_in`, `email_change`, `email_changed_notice`, `security_notice`, `invite`,
`account_deleted`) and an `Idempotency-Key` made from a hash of its challenge (a security
notice: of a fresh id; an invite: its id; the goodbye: the user id), so a retried request
can't send the same email twice. Resend gets `to` as a one-address
array. A
Resend failure (a 429 for `daily_quota_exceeded`, `monthly_quota_exceeded` or the rate
limit, or anything else) answers `503 email_unavailable` and is logged with Resend's
error name and the email's type, never the address; `start` still answers the same
whether or not an account has that email.

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/email/start` | – | `{ email, name?, origin?, device_id?, device? }` | `{ ok: true }` always, whether or not an account has that email |
| `POST /auth/email/link` | – | `{ token }` | `{ kind: "sign_in" \| "email_change", email, new_account, name? }` without using the token; `400 invalid_token` |
| `POST /auth/email/verify` | – | `{ token, name?, device_id?, device? }` | `{ user_id, device_id }` and the cookie, or `{ mfa }`; `400 invalid_token` |
| `POST /auth/email/change` | yes | `{ email, origin?, code? \| passkey? }` | `{ ok: true }`; emails a confirm link to the new address. With 2FA on, a fresh check first |
| `POST /auth/email/confirm` | yes, the same user | `{ token }` | `{ email }`: the email changes now, and the old address is told; `400 invalid_token`, `409 email_in_use` |

An email is a plain ASCII `local@domain` (no display names like `"x" <a@b.c>`, quotes,
`<>`, commas, spaces, control or non-ASCII characters; at most 64 characters before the
`@` and 254 in all), lowercased only after that check; anything else is
`400 bad_request`. The per-address limit counts `a+tag@x.y` as `a@x.y`; the email goes
to the address as given. `verify` takes its own `device` fields (or a plain
"Web browser" with no key), never those sent with `start`.

`verify` signs in to the account with that email, or makes one. `link` says which
(`new_account`, told only to whoever holds the link), with the name the account would get
(`name`), so the page can ask for a display name first; `verify`'s `name` (checked like
[`PATCH /me`](#profile), before the link is used up; ignored for an account that exists)
wins over `start`'s, then the part before `@`. If an account took the address between `start` and `verify`, it signs in to
that one. `origin` is where links and redirects go back to: one of `APP_ORIGIN`, default
the first.

**GitHub, Google and Discord** (OAuth 2.0 authorization code with PKCE S256). The
redirect URI is `${CLOUD_URL}/v1/auth/oauth/<provider>/callback`; scopes are GitHub
`read:user user:email`, Google `openid email profile`, Discord `identify email`.

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/oauth/:provider/start` | – (`link`: yes) | `{ intent: "login" \| "link", origin?, device_id?, device?: { name?, public_key? }, code? \| passkey? }` | `{ url }`, and the `__Host-raptr_oauth` cookie; the app goes to `url`. `link` with 2FA on: a fresh check first |
| `GET /auth/oauth/:provider/callback` | – | `?code&state` (from the provider) | `302` to `<origin>/signin?…` (below) |
| `DELETE /auth/identities/:provider` | yes | `{ code? \| passkey? }` | `{ ok: true }` or `404 not_found` (the email is always a way in, so any can go); with 2FA on, a fresh check first |

- `start` saves the state (hashed) in `challenges` for 10 minutes with the provider, the
  PKCE verifier, the intent, the signed-in user (`link`), the device fields, the `origin`
  and the hash of a random **binding nonce**, which goes in the cookie
  `__Host-raptr_oauth` (HttpOnly, Secure, SameSite=Lax, Path=/, 10 minutes).
- The callback takes the state once and needs it unexpired, for the same provider, and
  the cookie's nonce to match, so a sign-in someone else started can't finish in your
  browser (login CSRF). It clears the cookie, trades the code (with the verifier) and
  reads the profile server-side: GitHub `/user` and `/user/emails` (subject: the numeric
  `id`, never the login; email: the primary verified one), Google's `userinfo` (`sub`;
  email only if `email_verified`), Discord `/users/@me` (`id`; email only if `verified`).
- A known identity signs in to its user. An unknown one needs a **verified email** from
  the provider (else `email_unverified`): if an account has that email, it signs in to
  it, and the identity is connected only once the sign-in is complete (after the second
  step, if 2FA is on; `already_linked` up front if that account has another at the
  provider);
  otherwise a new account is made with that email, named from the profile (cleaned to a
  [display name](#profile)), and with a copy of the provider's picture, best effort. `link` (from Settings) connects the identity to the signed-in user, with
  any email or none (`identity_in_use` if it's someone else's, `already_linked` if they
  have another at that provider). Each identity keeps its provider's email for display.
- Outcomes, as `302` to the app's `/signin`: `?done=1` (signed in: device and cookie
  set), `?mfa=<flow_id>` (the second step), `?linked=<provider>` (`link`), or
  `?error=<code>`: `expired` (no such state, used, over 10 minutes, or a sign-up race),
  `wrong_browser` (another provider's state, or the cookie missing or different),
  `cancelled` (the provider sent `error=`), `provider_failed` (the exchange or profile
  failed), `email_unverified`, `identity_in_use`, `already_linked`, `rate_limited`. The
  provider's own text never reaches the app.
- Every sign-in records the provider's picture URL on the identity (`avatar_url`, at
  256 pixels: GitHub's `avatar_url`, Google's `picture`, Discord's avatar hash on
  `cdn.discordapp.com`), only if it's HTTPS on one of the allowed hosts, else null.

**Passkeys** (WebAuthn). Ceremonies take two calls: the first returns
`{ flow_id, options }` (WebAuthn JSON for `@simplewebauthn/browser`), the second sends
back `flow_id` and the browser's `response`. A `flow_id` is single use and lasts
5 minutes. The relying party id is `RP_ID` (`raptr.dev`); the allowed origins are
`APP_ORIGIN`. Passkeys are discoverable; attestation is `none`; user verification is
required (and the response must carry the UV flag).

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/login/options` | – | `{}` | `{ flow_id, options }` |
| `POST /auth/login/verify` | – | `{ flow_id, response, device_id?, device? }` | `{ user_id, device_id }` and the cookie |
| `POST /auth/passkeys/options` | yes | `{ code? \| passkey? }` | `{ flow_id, options }` (existing passkeys excluded); with 2FA on, a fresh check first |
| `POST /auth/passkeys` | yes | `{ flow_id, response, name? }` | `{ id, name, recovery_codes }` (`recovery_codes` only with the first second factor, else null); `name` follows the name rules (up to 100 characters; it reaches the security notice), checked before the ceremony is used |
| `DELETE /auth/passkeys/:id` | yes | `{ code? \| passkey? }` (a fresh check) | `{ ok: true, two_factor }`. Deleted only while another factor stays; otherwise it's the last, 2FA goes off and the recovery codes with it, so removals racing each other can't skip that |
| `POST /auth/reauth/options` | yes | `{}` | `{ flow_id, options }`: an assertion over the account's own passkeys, for a fresh check |

**Authenticator app** (TOTP, RFC 6238: HMAC-SHA-1, 6 digits, 30 s, one step either side
accepted, a step at or before the last one accepted refused). The secret (20 random
bytes, base32 for the app) is stored AES-GCM sealed under a key derived by HKDF-SHA-256
from the 32-byte seed of `LINK_SIGNING_KEY` (whether it's written as PEM or JWK; info
`raptr totp v1`, the user id as associated data), so a copy
of D1 alone doesn't give it away; changing `LINK_SIGNING_KEY` voids every saved secret
(the app has to be set up again: `409 totp_unreadable` until then).

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/totp/setup` | yes | `{ code? \| passkey? }` (with 2FA on, a fresh check) | `{ secret, uri }` (`otpauth://totp/Raptr:<email>?secret=…&issuer=Raptr`); pending until enabled; `409 totp_enabled` |
| `POST /auth/totp/enable` | yes | `{ code }` | `{ recovery_codes }` (only with the first second factor, else null) |
| `DELETE /auth/totp` | yes | `{ code? \| passkey? }` (a fresh check) | `{ ok: true, two_factor }` |

**Recovery codes** are ten `xxxx-xxxx-xxxx` codes, each used once, stored as
HMAC-SHA-256 under a key derived by HKDF-SHA-256 from the signing key's seed (info
`raptr recovery v1`) over the user id and the code: the same code hashes differently per
account, and a copy of D1 alone can't be checked against guesses.
They're made, and shown once, when the first second factor is added; they go when the
last one does (which turns 2FA off).

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/recovery-codes` | yes | `{ code? \| passkey? }` (a fresh check) | `{ recovery_codes }`; the old ones stop working; `409 two_factor_off` |

**A fresh check** is `code` (an authenticator or recovery code) or
`passkey: { flow_id, response }` (an assertion over `auth/reauth/options`) in the body,
with a factor the account already has. With 2FA on, every change to the ways in takes
one: adding or removing a passkey, setting up or turning off the authenticator, new
recovery codes, connecting or disconnecting a provider, and changing the email. So a
stolen session can't swap in its own factors. (A setup left pending from before 2FA was on
is dropped when a passkey is added.) Without one: `403 second_factor_required`.

**Security notices.** Every added, removed or changed passkey, authenticator, set of
recovery codes or connected provider is emailed to the account (Resend tag
`type=security_notice`), best effort: the change stands either way. So is a sign-in
whose second step took a recovery code, with how many are left. What one sign-in does
(connecting a provider and using a recovery code) goes in one email.

**The second step** of an email-link or provider sign-in:

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `POST /auth/mfa/options` | – | `{ flow_id }` | `{ passkey, totp, recovery, options }`: what the account has, and WebAuthn options over its passkeys (or null) |
| `POST /auth/mfa/verify` | – | `{ flow_id, code? \| response?, device_id?, device? }` | `{ user_id, device_id }` and the cookie; `400 wrong_code`, `400 webauthn_failed`, `400 mfa_expired` |

A second-step flow lasts 5 minutes and allows 5 wrong tries (the fifth ends it), on top of
the per-account `mfa-user` limit. A desktop's sign-in (below) is approved from a browser
that's signed in already, so it has no second step of its own.

### Profile

`users.name` is the display name; the picture is stored by Cloud (`user_avatars`), never
hotlinked from a provider. `avatar_url` is absolute and versioned,
`${CLOUD_URL}/v1/avatars/<user_id>?v=<hash>`, or null: the app then shows initials on a
colour from the user id.

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `PATCH /me` | yes | `{ name }` | `{ user }` (as in `GET /me`); audited as `profile_renamed` |
| `PUT /me/avatar` | yes | the raw image, `Content-Type: image/webp`, `image/png` or `image/jpeg` | `{ avatar_url }` |
| `POST /me/avatar/from-provider` | yes | `{ provider }` | `{ avatar_url }`; `404 not_found` (not connected), `404 no_avatar`, `502 avatar_fetch_failed` |
| `DELETE /me/avatar` | yes | | `{ ok: true }` |
| `GET /avatars/:user_id` | – | | the image; `404 not_found` |
| `DELETE /me` | yes | `{ email, code? \| passkey? }` | `{ ok: true }`, and the cookie cleared |

- **Names** are trimmed (NFC) and 1 to 60 characters (`400 bad_request` otherwise), with
  no control characters, no format characters but the zero-width joiner and the tag
  characters emoji need (so no bidirectional overrides, isolates or zero-width spaces), no
  line separators and no blank "letters" (Hangul fillers, the braille blank). They need a
  visible letter, digit or symbol, and can't look like a web address or a domain
  (`scheme://…`, `word.tld`): names show up in emails and invites. Org names follow the
  same rules, up to 100 characters. A personal org still named after its person follows
  a rename. Names from providers and email addresses are cleaned to fit instead of refused
  (an address's dots become spaces), falling back to "Raptr user".
- **Uploads** are at most 32 KB (`413`), read as a stream and never past that; the type
  comes from the magic bytes (`89 50 4E 47 0D 0A 1A 0A`, `FF D8 FF`, `RIFF…WEBP`) and must
  match `Content-Type`, and the header's size (PNG IHDR, JPEG SOFn, WebP VP8, VP8L or
  VP8X) must be readable and at most 1024×1024 pixels (`400 bad_image`; other types
  `415`). The app resizes to a 256×256 WebP first (a few KB; a busy photo steps down in
  quality, then to 160 px, until it fits).
- **Copying a provider's picture** fetches the identity's stored `avatar_url` only if it's
  HTTPS on `avatars.githubusercontent.com`, `lh3.googleusercontent.com` or
  `cdn.discordapp.com` (no port, no credentials), with no redirects, a 5-second timeout,
  an `image/*` content type and at most 32 KB (read as a stream), then checks it like an
  upload (size in pixels included). Providers are asked for 256 px (Discord's as WebP). Nothing a client sends is fetched.
- **`GET /avatars/:user_id`** needs no auth: teammates see pictures, and they're
  low-sensitivity. It answers with the stored type, `X-Content-Type-Options: nosniff`,
  `Content-Security-Policy: default-src 'none'` and `Cross-Origin-Resource-Policy:
  cross-origin`. At the current `?v=<hash>` it's `Cache-Control: public,
  max-age=31536000, immutable`, and the edge keeps a copy for 5 minutes (dropped when the
  picture changes or goes); any other `v`, or none, gets the current picture with
  `no-cache`. With no picture: `404` with `no-store`.

**Deleting the account** (`DELETE /me`) takes the account's email, typed again, and with
2FA on a fresh check. It's refused with `409 sole_owner` while the account is the only
owner of an org that has other members (make someone else owner first). The same check
runs again inside the deletion's transaction, which fails as a whole (`409 sole_owner`,
nothing deleted) if another owner left or someone joined since. Then, in one step: the personal org, and every org the account is alone in, are deleted, their
machines unlinked (nameless tombstones, so a returning engine still hears it) and their
relays told; the account leaves every other org (its grants and the invites it made go,
and those orgs' logs get `member_left`); its pending desktop and pairing codes go; and the
user row goes, with its devices, sessions, passkeys, authenticator, recovery codes,
connected providers and picture. Its sessions close on every machine it could reach (each
relay call on its own: one failing is logged and doesn't stop the rest or the answer), the
address gets an `account_deleted` email, and the audit keeps `account_deleted` with the
user id only.

### Desktop sign-in (device authorization, RFC 8628)

1. The desktop calls `POST /device/code { name?, public_key? }` (its P-256 key) and gets
   `{ device_code, user_code: "ABCD-EFGH", verification_uri, verification_uri_complete,
   expires_in: 600, interval: 5 }`. `verification_uri` is `<app>/device`;
   `verification_uri_complete` adds `?code=ABCD-EFGH`. The desktop shows the code and opens
   the system browser.
2. The signed-in user types the code in the app (`/device`; a code in the link is never
   filled in, since a link someone sent could carry their own desktop's code) and sees
   what's asking: `POST /device/lookup { user_code }` (session) →
   `{ name, created_at, ip, location }`, where `ip` and `location` (Cloudflare's rough
   "City, CC") are where `device/code` was called from. Then
   `POST /device/approve { user_code, deny?, code? | passkey? }` (session) →
   `{ ok: true, name, approved }`, or `404 invalid_code`. `deny: true` declines. With 2FA
   on, approving takes a fresh check (`code`, or `passkey: { flow_id, response }`, as for
   other sensitive changes; else `403 second_factor_required`); declining never does. Both answer only a code that's still
   waiting: the update is conditional (`approved_by IS NULL AND denied = 0`), so a code is
   answered once.
3. The desktop polls `POST /device/token { device_code }` every `interval` seconds:
   `400 authorization_pending` while waiting, `400 slow_down` when polling faster than
   every 4 s (add 5 s to the interval), `400 access_denied` if declined, and
   `400 expired_token` after 10 minutes or once used. On approval:
   `{ token: "rdt_…", device_id, user_id }`, once, and the account gets a security notice
   ("A desktop app ("<name>") signed in"; the name left out if it reads as a link). The
   desktop's name is cleaned of control and invisible characters, never refused. Desktop
   tokens don't expire yet (expiry and rotation come later).

The token is long-lived, stored hashed (SHA-256) by Cloud and 0600 by the desktop, sent as
`Authorization: Bearer`, and ends when the device is revoked.

### Devices

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `GET /devices` | yes | | `[{ id, name, kind: "web" \| "desktop", key_id, created_at, last_used_at, current }]` (not revoked) |
| `DELETE /devices/:id` | yes | | `{ ok: true }`: revokes it (below) |
| `POST /devices/:id/key` | yes, **as that device** | `{ public_key }` | `{ key_id }`; registers or rotates the device's P-256 key |

**Revoking** a device (or signing out) deletes its browser sessions, voids its desktop
token, and tells every machine in the user's orgs: the relay closes the device's sessions
(close code 4003) and sends the engine `{"t":"revoke","device","at"}` (`at` is Cloud's
time; an engine that's offline hears it when it reconnects, see
[Engine socket](#engine-socket)). New link tokens can't be minted for it.

### Pairing

No ports are opened: the engine only dials out.

1. **Engine:** `POST /pair/start { machine_public_key, name, os, arch, version }` →
   `{ pair_id, code: "ABCD-EFGH", expires_in: 600, interval: 3,
   verification_uri_complete: "<app>/pair?code=ABCD-EFGH" }`. `name` ≤ 100 characters;
   `os`, `arch`, `version` ≤ 32. Show the code and the URL (and a QR of it).
2. **App:** `POST /pair/claim { code, name?, org_id? }` (session) → the new machine (same
   shape as `GET /machines`). It joins the user's personal org unless `org_id` names
   another org where the user is `owner` or `admin`.
3. **Engine** polls `POST /pair/poll { pair_id, ts, sig }` every `interval` seconds, where
   `sig = Ed25519(machine key, "raptr-pair-poll\n" + pair_id + "\n" + ts)` and `ts` is now
   (±5 minutes). Answers: `400 authorization_pending`, `400 slow_down` (polled within 2 s),
   `400 expired_token` (expired, used or unknown), `401 bad_signature`. Once claimed:
   `{ machine_id, org_id, cloud_public_key, cloud_url, account: { id, name, email } }`,
   the same on every poll until step 4. `account` is who claimed the code;
   `cloud_public_key` is the raw Ed25519 key (base64url) to pin.
4. **The machine's owner confirms.** Whoever types a code first would get full control,
   so nothing is linked until someone at the machine says the account is theirs: the
   engine's `link_status` says `confirm` with the `account`, `raptr link` asks "Link to
   <name>'s Raptr Cloud account? [y/N]", and the app shows the same question
   (`link_confirm { accept }`). The desktop's "Link this computer" claims the code itself
   and says yes without asking only when its own claim succeeded and the claimant is the
   account signed in on that computer. The engine then sends
   `POST /pair/confirm { pair_id, ts, accept, sig }`, where
   `sig = Ed25519(machine key, "raptr-pair-confirm\n" + pair_id + "\n" + ts + "\n" + ("accept" | "decline"))`
   → `{ ok: true, accepted }`. On accept the engine writes `link.toml` (with the account,
   so `link_status` keeps saying who it's linked to) and connects; on decline Cloud takes
   the machine out of the account. A claim nobody answers within 10 minutes of the claim
   is dropped the same way.

Codes are single use, last 10 minutes (and 10 more for the answer once claimed), and are
rate-limited.

### Machines

| Method and path | Auth | Request | Response |
|---|---|---|---|
| `GET /machines` | yes, token | | `[{ id, org_id, org_name, name, os, arch, version, public_key, online, last_seen, created_at, role }]` |
| `PATCH /machines/:id` | owner/admin | `{ name }` | the machine |
| `DELETE /machines/:id` | owner/admin | | `{ ok: true }`: unlinks it (below) |
| `POST /machines/:id/transfer` | owner of both orgs | `{ org }` | the machine, now in `org` ([Teams](#transfers)) |
| `POST /machines/:id/token` | yes, token | `{}` | `{ token, expires_at, expires_in: 600 }`; `409 device_key_missing`; `403 forbidden` when the caller's perms there are empty |
| `POST /machines/:id/ticket` | yes, token | `{}` | `{ ticket, expires_in: 60 }` |
| `GET /machines/:id/session` | cookie, Bearer (`rdt_` or `rat_`) or `?ticket=` | WebSocket | [Client socket](#client-socket) |
| `GET /machines/:id/engine` | inside the socket | WebSocket | [Engine socket](#engine-socket) |

`online` is true while the engine's socket is connected and authenticated; `last_seen` is
when it last connected or disconnected; `version` is updated from the engine's `auth`
frame. `public_key` is the machine's Ed25519 key, which clients use to check the engine's
E2E hello (and should pin per machine). `role` is the caller's role in the machine's org,
and `org_name` that org's name. The list holds every linked machine of the caller's orgs,
except that a `guest` sees only machines they hold a grant on (any other machine of the
org is `404 not_found` to them, as if it weren't there); an API token sees its own org's.
A machine's name follows the name rules but may be a hostname (`mc.example.net`); the
name an engine sends with `pair/start` is cleaned instead of refused.

A link token's `iat` is when the request came in, before the caller, their role and
grants were read, so a revocation that lands while it's being made (`at`, taken after the
change) always covers it.

**Unlinking** marks the machine unlinked (it disappears from lists; tokens can't be
minted), sends a connected engine `{"t":"unlink"}` and closes everything with 4004. An
engine that was offline hears the same the next time it connects and authenticates. On
`unlink` the engine deletes `link.toml`. The other way round, an engine that unlinks
itself sends `{"t":"unlink"}` on its socket first, with the same effect; one that isn't
connected just deletes `link.toml`, and the machine stays listed (offline) until someone
removes it in the app.

### Keys and health

- `GET /v1/keys` → `{ issuer, keys: [{ kty: "OKP", crv: "Ed25519", x, kid, alg: "EdDSA", use: "sig" }] }`.
- `GET /health` and `GET /v1/health` → `{ ok: true, service: "raptr-cloud" }`.

## Teams

Step 3: orgs with members, roles, per-server grants, invites, service accounts and the audit
log ([0005](decisions/0005-organisations.md)). Cloud decides who may do what in Cloud and
puts the result in the link token's `perms`; the engine enforces it and needs no knowledge
of orgs.

### Roles and permissions

The fine permissions are 0005's: `status`, `console.read`, `console.send`, `power`, `kill`,
`files.read`, `files.write`, `backups`, `backups.restore`, `addons`, `settings`, `delete`.
The engine also has `admin` (app-level things: settings, eggs, databases, adding servers),
which only owners and admins hold; a grant can never give it.

A role applies to every machine of its org:

| Role | Machine perms in the token | `protected` | In Cloud |
|---|---|---|---|
| `owner` | `["*"]`: everything, `admin` included | true | everything; only owners delete the org, transfer machines, and make, demote or remove owners |
| `admin` | `["*"]` | true | everything else: rename the org, members (not owners), invites, grants, service accounts, the audit log |
| `operator` | `status console.read console.send power files.read files.write addons backups` | false | nothing to manage |
| `viewer` | `status console.read` | false | nothing to manage |
| `guest` | none: only what grants give (like a Pterodactyl subuser) | false | nothing to manage |

An org always has at least one owner (`409 last_owner`); the check and the change are one
statement, so two at once can't both win. A **personal org** can have members (sharing a
server with friends) but has just its own owner: nobody else can be made `owner` in it, it
can't be deleted, and its owner can't leave.

**Grants** are `(org, subject, machine, target, permissions)`, extras on top of the role.
The subject is a user or a service account; `target` is `machine` (every server on it),
`server:<id>` or `group:<name>` (a sidebar group, as the engine knows it).

**Who may:** any member reads `GET /orgs` and the member list, and may leave. Owners and
admins do the rest, except what's owner-only above. Anyone else gets `403 forbidden`, and
someone not in the org at all `404 not_found`.

### Orgs and members

All need a signed-in person (no API tokens).

| Method and path | Who | Request | Response |
|---|---|---|---|
| `GET /orgs` | yes | | `[{ id, name, personal, role, created_at, members, machines, invites }]`: counts; `invites` is pending invites, 0 for anyone but owners and admins; a guest's `machines` counts those they hold grants on |
| `POST /orgs` | yes | `{ name }` | that org (role `owner`) |
| `PATCH /orgs/:id` | owner/admin | `{ name }` | the org |
| `DELETE /orgs/:id` | owner | | `{ ok: true }`; not a personal org (`403`); `409 org_not_empty` while it has machines |
| `GET /orgs/:id/members` | member | | `[{ user_id, name, email, avatar_url, role, created_at, you }]`; `email` is `null` unless the caller is an owner or admin |
| `PATCH /orgs/:id/members/:user` | owner/admin | `{ role }` | the member |
| `DELETE /orgs/:id/members/:user` | owner/admin, or the member themselves | | `{ ok: true }` |

`name` is at most 100 characters. Removing a member (or leaving) also deletes their grants
in the org and the pending invites they made; demoting one below admin deletes their
invites, and demoting an owner to admin deletes their owner invites.
Removing a member and changing a role each [close their sessions](#revoking-a-user) on
every machine of the org.

### Invites

A link, `<app>/invite#token=<token>`, single use, valid 7 days, carrying a role and any
grants. The token rides in the fragment and in request bodies, never a path, so it stays
out of server logs and Referer headers. Links made before (`<app>/invite/<token>`) and the
`GET /invites/:token` and `POST /invites/:token/accept` routes still work.
Cloud keeps only the SHA-256 of `token`. With `email`, Cloud also emails the link there;
`emailed` says whether it went, and the invite stands either way. The `invite` email's
subject never holds a name ("You're invited to a team on Raptr Cloud"); the body quotes
the inviter's and org's names as set by the inviter. Emailed invites are capped (`429`,
the [rate limits](#rate-limits)).

| Method and path | Who | Request | Response |
|---|---|---|---|
| `GET /orgs/:id/invites` | owner/admin | | `[{ id, role, grants, created_by_name, created_by_avatar_url, created_at, expires_at }]` (pending) |
| `POST /orgs/:id/invites` | owner/admin | `{ role, grants?: [{ machine_id, target, permissions }], email? }` | `{ id, url, token, expires_at, emailed }`; with `email` on a Cloud without a sender, `503 email_not_configured` |
| `DELETE /orgs/:id/invites/:id` | owner/admin | | `{ ok: true }` |
| `POST /invites/lookup` | – | `{ token }` | `{ org: { id, name }, role, inviter: { name, avatar_url }, expires_at }`; rate-limited like `auth` |
| `POST /invites/accept` | a signed-in person | `{ token }` | `{ org: { id, name }, role }` |

Only owners invite owners. Each grant's machine must be a linked machine of the org
(`404` otherwise); at most 100 grants. Accepting deletes the invite in the same step that
claims it, so only one accept wins; the rest get `404 invalid_invite`, as do unknown,
revoked and expired invites. An invite is only as good as its maker: previewing or
accepting it also checks that whoever made it is still in the org as an owner (any
invite) or an admin (any but an owner invite), else `404 invalid_invite`. Someone already
in the org gets `409 already_member` and the
invite stays usable. Grants on machines that left the org since are skipped. The app's
`/invite` page takes the token out of the address (kept for the tab), shows the preview,
then signs in or up (by email) and accepts.

### Grants

| Method and path | Who | Request | Response |
|---|---|---|---|
| `GET /orgs/:id/grants` | owner/admin | | `[{ user_id, machine_id, target, permissions }]` |
| `PUT /orgs/:id/grants` | owner/admin | `{ user_id, machine_id, grants: [{ target, permissions }] }` | that subject's grants, on every machine |

`PUT` replaces the subject's grants on that machine (an empty list removes them).
`user_id` is a member or a service account of the org, `machine_id` a linked machine of it
(`404` otherwise); entries with the same target merge; `permissions` come from the 12 fine
names (`400` for anything else, `admin` and `*` included); at most 100 entries. Admins
can't change an owner's grants. A change [closes the subject's sessions](#revoking-a-user)
on that machine.

### Transfers

`POST /machines/:id/transfer { org }` moves a machine into another org. The caller must be
an owner of both (`403`; `404` for an org they aren't in). The machine's grants are
deleted (they named the old org's people), every member and service account of the old
org has their sessions on it [closed](#revoking-a-user), and both orgs' audit logs record
it. Its link tokens name the new org from then on; the engine doesn't compare `org` with
the one in `link.toml`.

### Service accounts and API tokens

A service account (CI, scripts, `raptr mcp --cloud`) belongs to an org and has a name, a
role (`admin`, `operator`, `viewer` or `guest`, never `owner`) and grants like a member.
Its API tokens work like devices.

| Method and path | Who | Request | Response |
|---|---|---|---|
| `GET /orgs/:id/service-accounts` | owner/admin | | `[{ id, name, role, created_by_name, created_at, tokens: [{ id, name, created_by, created_by_name, created_at, last_used_at, expires_at }] }]` |
| `POST /orgs/:id/service-accounts` | owner/admin | `{ name, role }` | the service account (`tokens: []`) |
| `DELETE /service-accounts/:id` | owner/admin | | `{ ok: true }`: deletes it, its grants and its tokens |
| `POST /service-accounts/:id/tokens` | owner/admin | `{ name?, expires_in_days?, public_key }` | `{ id, name, token: "rat_<id>.<secret>", created_by, created_by_name, created_at, expires_at }` |
| `DELETE /api-tokens/:id` | owner/admin | | `{ ok: true }`: revokes it |

`created_by_name` is the name of the person who created the service account, or token
(`null` if they deleted their account, or for a token made before Cloud kept its maker).
**A token is only as good as its maker:** when they leave the org, drop below admin there
or delete their account, the tokens they made are revoked (audited as
`api_token_revoked`, and every machine of the org is told); a token from before Cloud
kept its maker counts as its service account's maker's. Service account and token names
follow the name rules (up to 100 characters). `expires_in_days` is 1 to 3650; without it
the token expires in 90 days, and `null` makes one that never expires
(`expires_at: null`). A full API token is `rat_<id>.<secret>.<key>`, where `<id>`
is the token id (`apt_…`), `<secret>` 32 random bytes and `<key>` the 32-byte P-256
private scalar, both base64url. **The client makes the key pair**, not Cloud: it sends
only `public_key` (required; the raw 65-byte point, base64url, checked like a
[device key](#devices), else `400 bad_request`), and Cloud registers it as the token's
device key and keeps only that and the SHA-256 of `<secret>`. Cloud's response carries
`rat_<id>.<secret>`; the client appends `.<key>` and shows the full token once. The app
makes the key with WebCrypto (`newApiTokenKey()` in `@raptr/protocol/link`). No CLI
command creates tokens today.

Clients send `Authorization: Bearer rat_<id>.<secret>` (a third part is accepted and
ignored). An API token can only call `GET /machines` (its org's), `POST
/machines/:id/token`, `POST /machines/:id/ticket` and `GET /machines/:id/session`; anything
else is `403 forbidden`, and another org's machine `404`. Its link tokens carry `sub` = the
service account id, `dev` = the token id, `name` = the service account's name, `dn` = the
token's name, `role` = the service account's role, and `dk` = the token's key, so the
client does E2E with `<key>`. `last_used_at` is written at most every 5 minutes. Revoking
a token (or deleting its service account) uses the device path: the relay closes its
sessions and the engine gets `{"t":"revoke","device":"apt_…","at"}`.

### Revoking a user

When a member is removed, their role or grants change, or a machine is transferred, Cloud
tells each affected machine's relay at once: the relay closes every client socket of that
user (or service account) with **4014** and sends the engine `{"t":"revoke","user","at"}`
(`at` is Cloud's time, replayed to an engine that's offline; see
[Engine socket](#engine-socket)), so
the engine drops their sessions (`close` reason `access_changed`) and refuses their older
tokens (`refused` reason `access_changed`). Unlike 4003 and `revoked`, these don't stop a
client: it mints a fresh token and reconnects, so new perms apply right away, and a member
who was removed gets `404` (or `403` with no perms left) from `POST /machines/:id/token`
and stops there. A token minted in the same second as the revoke is refused once; the
client's next try (after its backoff) gets a newer one. Tokens live 10 minutes at most
anyway.

### Audit log

`GET /orgs/:id/audit?since=<unix>&format=json|csv&limit=` (owner/admin), newest first:

- `json`: `[{ id, at, action, user_id, user_name, user_avatar_url, device_id, device_name,
  machine_id, target, ip, detail }]`.
- `csv`: `text/csv` with those columns as a header row, CRLF line ends, RFC 4180 quoting,
  and a `'` before any field starting with `=`, `+`, `-`, `@`, a tab or CR (so a name can't
  become a spreadsheet formula).

`limit` defaults to 1000 (at most 10,000). `user_*` and `device_*` name a person and
device, or a service account and API token. `ip` is a prefix, IPv4 by its /24
(`198.51.100.0/24`) and IPv6 by its /64, never a whole address. `target` is what was acted
on (a member, invite, token, service account) and `detail` a short text (the old and new
role, the grants). Rows are kept 90 days.

Actions: `signed_up`, `signed_in`, `device_revoked`, `machine_paired`, `machine_confirmed`,
`machine_declined`, `machine_unlinked`, `machine_transferred`, `org_created`, `org_renamed`,
`org_deleted`, `invite_created`, `invite_revoked`, `invite_accepted`,
`member_role_changed`, `member_removed`, `member_left`, `grants_changed`,
`service_account_created`, `service_account_deleted`, `api_token_created`,
`api_token_revoked`, and `session_opened` (when a client socket is accepted). Account
events: `profile_renamed`, `avatar_changed`, `avatar_removed`, `account_deleted`. An org's log
shows the rows about that org; sign-ins and device revocations are account events, kept
but not shown in org logs (a member's sign-ins would otherwise reach the admins of every
org they're in).

## Link tokens

A compact JWS, signed with the Cloud key:

- Header exactly `{"alg":"EdDSA","typ":"raptr-link"}`.
- Claims:

| Claim | Type | Meaning |
|---|---|---|
| `iss` | string | the Cloud URL (the engine pins it with the key) |
| `aud` | string | the machine id |
| `sub` | string | the user id (or service account id) |
| `org` | string | the machine's org id |
| `dev` | string | the device id (or API token id) |
| `dk` | `{ kid, pub }` | the device's P-256 key: RFC 7638 thumbprint and the raw 65-byte point |
| `perms` | object or string[] | what the caller may do (below) |
| `iat`, `exp` | int | issued and expiry times; `exp - iat` ≤ 600 |
| `jti` | string | unique id |
| `name` | string | the user's display name (for the activity log) |
| `dn` | string | the device's name (for the activity log) |
| `role` | string, optional | the caller's role (`owner`, `admin`, `operator`, `viewer`, `guest`), for display only |

`perms` is an object:

```
{ "machine"?: [...],                  // machine-wide; "*" is every permission, admin included
  "servers"?: { "<server id>": [...] },
  "groups"?:  { "<group name>": [...] },
  "protected"?: bool }                // default false
```

Cloud computes it when it mints the token: the role's machine perms
([Roles](#roles-and-permissions)), then each grant adds its permissions to `machine`,
`servers[id]` or `groups[name]`. Empty parts are left out. Cloud never evaluates groups:
the engine knows which group each server is in. Owner and admin tokens are
`{"machine":["*"],"protected":true}`. A caller whose perms would be empty everywhere gets
no token (`403 forbidden`).

The array form is step 2's and stays accepted during 0.1 development: `["*"]` means
`{"machine":["*"],"protected":true}`, any other array those machine perms with
`protected` false. Unknown names are ignored by the engine.

**Verification,** in this order; the first failure is the result (names as in the vectors):

1. Three dot-separated base64url parts whose first two decode to JSON objects with no
   key given twice, no `crit` header, at most 8 KiB → else `malformed`.
2. `alg` is `EdDSA` → else `bad_alg`. (Never trust `alg` to pick a key or algorithm.)
3. `typ` is `raptr-link` → else `bad_typ`.
4. The Ed25519 signature over `header.payload` verifies with the **pinned** Cloud key → else
   `bad_signature`.
5. Every claim above is present with its type → else `bad_claims`. `perms` is a list of
   strings, or an object whose `machine` (if present) is a list of strings, `servers` and
   `groups` (if present) objects of lists of strings, and `protected` (if present) a
   boolean; `role`, if present, is a string.
6. `iss` equals the pinned Cloud URL → else `bad_iss`.
7. `aud` equals this machine's id → else `bad_aud`.
8. `iat < exp` and `exp - iat ≤ 600` → else `lifetime_too_long`.
9. `iat ≤ now + 60` → else `not_yet_valid`.
10. `now < exp + 60` → else `expired`.

The 60 s leeway covers clock differences between Cloud and the machine. The relay checks
signature, `aud`, `sub` and `dev` (against the socket's signed-in device) before
forwarding, but **the engine is the authority**: it verifies every token itself and maps
`perms` onto its permission checks. `local_only` methods are refused for Link callers. A
method needing permission P on server S passes when P is in `machine`, in `servers[S]`, or
in `groups[g]` for the group g that S is in; methods needing `admin` need it in `machine`
(`create_server` is one). On a protected server, `kill`, deleting, restoring backups and
changing the version or egg need `protected: true`, and power actions by a Link caller
need a `reason` param (until one is given the engine answers JSON-RPC error **-32005**,
"reason required"; missing rights are -32004). Methods without a server `id` (lists, the
catalog, `subscribe`) need P in any scope. Changing a server's `protected` setting or its
`group` needs `admin` in `machine` (group grants follow the group). `hello` returns the
caller's normalized perms as `caller: { kind, perms, role, name }` so clients can hide what
would be refused. Server lists and events show only servers the caller has `status` on. The
activity log credits "`<name>` (`<role>`) via Raptr Cloud (`<dn>`)".

**Tickets** (for the browser WebSocket URL) are the same JWS with `typ: "raptr-ticket"`,
claims `{ iss, aud: machine id, sub, dev, iat, exp, jti }`, valid 60 s and single use
(the machine's Durable Object remembers used `jti`s). Engines never accept them: their
`typ` differs.

## Engine socket

`wss://<cloud>/v1/machines/<machine_id>/engine`. The engine keeps one, reconnecting with
jittered exponential backoff from 1 s up to 60 s, and sends `{"t":"ping"}` every 30 s
(answered `{"t":"pong"}` by the relay without waking it).

Frames are JSON text, one per WebSocket message, each at most **1 MiB** (1,048,576 bytes,
the whole message). Unknown `t` values are ignored, so either side can add frames later.

1. On connect the relay sends `{"t":"nonce","nonce":"<32 random bytes>"}`.
2. Within 10 s the engine sends
   `{"t":"auth","machine_id","ts","sig","version"?}` where
   `sig = Ed25519(machine key, "raptr-engine-auth\n" + machine_id + "\n" + ts + "\n" + nonce)`,
   `ts` is now in unix seconds (±5 minutes) written in decimal, and `version` is the engine
   version (optional, ≤ 32 characters).
3. The relay answers `{"t":"ready"}`, or closes with 4001. If the machine was unlinked it
   sends `{"t":"unlink"}` and closes with 4004.

One engine per machine: a newly authenticated connection replaces the old one (marked
dead at once so nothing is routed to it, then closed with 4013), and the old connection's
client sessions are closed (4010). At most 8 connections may be waiting to authenticate,
3 from one address (IPv6 by /64): past either, the **oldest** waiting one is closed with
4008, never the newcomer, so sockets held without the key can't keep the real engine out
(it authenticates within moments). Waiting connections time out after 10 s, on unlinked
machines too.

**Relay → engine**

| Frame | Meaning |
|---|---|
| `{"t":"open","session","token"}` | A client session starts. Verify the token, then answer `opened` or `refused`. |
| `{"t":"data","session","body"}` | One message from the client (see [E2E](#end-to-end-encryption)). |
| `{"t":"close","session","reason"?}` | The client went away (`reason` may be `timeout`, `frame_too_large`, `gone`…). |
| `{"t":"revoke","device","at"}` | Close every session of that device (or API token) whose token was issued (`iat`) at or before `at`, and refuse its tokens with `iat <= at` from then on. |
| `{"t":"revoke","user","at"}` | The same for every token whose `sub` is that user (or service account). Sent when their membership, role or grants change ([Revoking a user](#revoking-a-user)). |
| `{"t":"unlink"}` | Delete `link.toml` and stop the Link client. |

`at` in a `revoke` is Cloud's time (unix seconds) when it revoked, so the engine compares
it with a token's `iat`, both from Cloud's clock, and its own clock doesn't matter. The
engine keeps each entry about 11 minutes by its own clock, only to prune them (a token
lives 10 minutes at most). A `revoke` without `at` (an older relay) counts as the
engine's now. The relay keeps every revocation it sends in its storage for 600 s and
replays the still-fresh ones right after `ready` when an engine connects, so an engine
that was offline (or restarted and forgot its list) still refuses those tokens. Replays
are harmless: applying one twice changes nothing.

**Engine → relay**

| Frame | Meaning |
|---|---|
| `{"t":"opened","session"}` | Accepted. |
| `{"t":"refused","session","reason"}` | Refused; `reason` ≤ 100 characters (`bad_token`, `expired`, `forbidden`, `e2e_required`, `revoked`, `too_many_sessions`, …). |
| `{"t":"data","session","body"}` | One message to the client. |
| `{"t":"close","session","reason"?}` | The engine ends the session (`idle`, `token_expired`, …). |
| `{"t":"unlink"}` | The machine unlinked itself (`raptr unlink`): Cloud marks it unlinked, as `DELETE /machines/:id` does, and closes everything with 4004. |

The engine's reasons today: `refused` with `bad_token`, `expired`, `revoked`,
`access_changed` (a token from before its user's `revoke`), `forbidden` (a token granting
no permission) or `too_many_sessions`; `close` with `idle`, `token_expired`, `bad_token` (a
failed renewal), `revoked`, `access_changed`, `e2e_required`, `bad_hello`
(a first message that isn't a hello), an E2E error (`malformed`, `bad_direction`,
`bad_counter`, `bad_tag`, `bad_key`), `too_busy` (more than 64 requests queued),
`too_slow` (its output couldn't leave for 30 s) or `gone`.

A frame for a session the relay doesn't have is answered with
`{"t":"close","session","reason":"gone"}`. A `close` for an unknown session is ignored by
both sides.

## Client socket

`wss://<cloud>/v1/machines/<machine_id>/session`, one socket per session. Authenticated by
one of:

- the session cookie, when the request's `Origin` is an allowed app origin (else
  `403 forbidden`, stopping cross-site WebSocket hijacking);
- `Authorization: Bearer rdt_…` (the desktop, from Rust);
- `?ticket=…` from `POST /machines/:id/ticket`, for browsers that can't send the cookie.
  Never put a long-lived token in a URL.

The caller must be a member (or, for an API token, a service account) of the machine's org
(`404` otherwise). Cloud records `session_opened` in the audit log. Then:

1. Within 30 s the client sends `{"t":"open","token":"<link token>"}`. The token's `sub`
   and `dev` must be the socket's user and device.
2. The relay forwards it; the engine has 30 s to answer. The client gets
   `{"t":"opened","session"}`, or `{"t":"refused","reason"}` followed by a close.
   The relay itself refuses with `bad_token`, `offline`, `too_many_sessions` or `timeout`.
3. Then `{"t":"data","body"}` both ways, and `{"t":"close"}` from the client to end it.
   Data sent before `opened` is a protocol error (4002).

`{"t":"ping"}` is answered `{"t":"pong"}`. At most **64 sessions** per machine, counted on
the relay; each WebSocket message is at most 1 MiB.

### Close codes

| Code | Meaning |
|---|---|
| 1000 | Normal close; the reason may be the engine's (`idle`, `token_expired`, …) |
| 4001 | Unauthorized: engine auth failed or timed out, or a bad link token |
| 4002 | Protocol error: a non-JSON frame, binary, or a frame out of order |
| 4003 | The device (or API token) was revoked |
| 4004 | The machine was unlinked |
| 4008 | Too many sessions (or too many unauthenticated engine connections) |
| 4009 | A frame over 1 MiB |
| 4010 | The engine is offline, disconnected or reconnected |
| 4011 | The engine refused the session |
| 4012 | Timed out waiting for `open` or `opened` |
| 4013 | Replaced by a newer engine connection |
| 4014 | The user's access changed (removed, new role or grants, machine transferred): reconnect with a fresh token |

### Limits and flow control

- Frames: 1 MiB per WebSocket message. With E2E a sealed JSON-RPC line grows by about a
  third (base64url) plus 28 bytes, so keep each plaintext message under **768 KiB** (the
  chunked file methods' chunks must fit).
- Sessions: 64 per machine.
- **Backpressure lives at the ends.** A Worker can't see a WebSocket's send buffer, so the
  relay forwards every frame at once and holds nothing. The engine keeps a bounded
  outgoing queue per session and, like `subscribe`, drops console lines and stats first
  when a session falls behind (state changes never), closing the session if even those
  can't fit. Clients read promptly.
- **Idle sessions:** the engine closes a session that has had no messages for 10 minutes
  and has no subscription (`{"t":"close","reason":"idle"}`); only it knows about
  subscriptions.

## End-to-end encryption

The relay forwards only sealed messages, so a logged or compromised relay can't read
consoles, files or commands. On by default; required unless the client explicitly can't.

### Handshake

The first data messages of a session, sent as plain JSON in `body`:

1. Client → engine: `{"e2e":1,"epk":"<client ephemeral P-256 public key>"}`.
2. The engine makes an ephemeral P-256 key and computes
   - `Z1 = ECDH(engine ephemeral, client ephemeral)`,
   - `Z2 = ECDH(engine ephemeral, device static)`, the device key being the token's
     `dk.pub`,
   each the 32-byte x-coordinate, and
   `key = HKDF-SHA256(IKM = Z1 || Z2, salt = UTF-8(session id), info = UTF-8("raptr-link-e2e-v1" + machine_id), L = 32)`.
3. Engine → client: `{"e2e":1,"epk":"<engine ephemeral>","sig":"<Ed25519>"}`, where `sig`
   is the machine key's signature over
   `"raptr-link-e2e-v1\n" + machine_id + "\n" + session + "\n" + client epk + "\n" + engine epk`.
4. The client checks `sig` against the machine's `public_key` (pinned per machine on first
   sight), computes `Z1 = ECDH(client ephemeral, engine ephemeral)` and
   `Z2 = ECDH(device static, engine ephemeral)`, and derives the same key.

Only the device whose key is in the token can compute `Z2`, so only it can finish the
handshake; and only the machine can sign the hello. Both ephemeral keys are fresh per
session (forward secrecy).

If the client sends `{"e2e":0}` instead, the engine refuses
(`{"t":"close","session","reason":"e2e_required"}`) unless the machine's setting "Allow
unencrypted Cloud sessions" is on **and** the Cloud it's linked to is on the same computer
(`localhost`, `127.0.0.1` or `::1`: debugging a self-hosted Cloud under `wrangler dev`).
Then it answers `{"e2e":0}` and the bodies that follow are plain JSON-RPC lines. Through
any other Cloud the setting does nothing: a plain session would give the relay readable,
replayable owner access.

### Messages

After the handshake every `body` is
`base64url(nonce (12 bytes) || AES-256-GCM ciphertext and 16-byte tag)`, with no
additional data. The nonce is a direction byte (`0x01` client → engine, `0x02` engine →
client), then an 11-byte big-endian counter (in practice three zero bytes and a u64). Each
direction counts from 0 and adds 1 per message. A receiver accepts **only** the next
counter it expects from the peer's direction, so replays and reordering fail; any failure
(`malformed`, `bad_direction`, `bad_counter`, `bad_tag`) closes the session.

The plaintext is one JSON-RPC line (the same messages as every other transport, with
LineTransport semantics) or a control message:

- Client → engine `{"t":"renew","token":"<new link token>"}`: sent before `exp` (say at
  80% of the lifetime). The token must name the same `sub`, `dev` and `aud`; the engine
  swaps in its claims and answers `{"t":"renewed","exp"}` (sealed, like every message).
  A renewal that fails closes the session (`bad_token`). When `exp` (+60 s) passes
  without a renewal, the engine closes the session with reason `token_expired`.

### What Cloud can and can't see

- **Can't:** consoles, files, commands, server lists or any other JSON-RPC content of an
  E2E session; it can't forge a machine's hello either, as that needs the machine key.
- **Can:** who connects to which machine and when, message sizes and timing, and account
  data (names, emails, passkey public keys, device names).
- **The trust you place in Cloud:** it signs the tokens. A compromised Cloud could mint a
  token for a device key of its own, and the engine would accept it, because the engine
  trusts the key it pinned at pairing. Encryption doesn't change that: it protects
  traffic from a relay that is logged or read, not from a Cloud that has turned hostile.
  Self-hosting moves that trust to you. (Clients pinning each machine's key does stop a
  hostile Cloud from impersonating a machine they've seen before.)

## Test vectors

`web/apps/cloud/test/vectors/e2e.json`, generated from the reference implementation by
`pnpm --filter @raptr/cloud vectors` and checked by the Cloud tests, so it can't drift:

- `e2e`: fixed machine, device and ephemeral keys; the hellos; `z1`, `z2`, the HKDF
  inputs and the derived `key`; `messages` (direction, counter, plaintext, sealed body),
  which a receiver must open in order; `rejects` (feed the real messages up to
  `expect_counter` first, then the body must fail with `error`: replays, reordering,
  tampering, the wrong direction, a key from another device, padded, standard-alphabet
  or non-canonical base64url); `hello_rejects` (engine hellos the client refuses: a
  broken signature, another machine's key); and `bad_keys` (compressed, off-curve,
  padded or short P-256 keys, refused as a client, engine or device key).
- `tokens`: the Cloud key (seed, public, `kid`, PKCS#8 PEM), another key, the valid
  claims, and `cases` of tokens with a `now` and the expected result
  (`{"ok":true}` or `{"ok":false,"error"}` with the names above), including a float or
  string `iat` (`bad_claims`), a claim given twice (duplicate JSON keys: `malformed`) and
  padded base64url (`malformed`), and perms of the wrong shape (`bad_claims`); and
  `object_perms`, a valid token with step 3's object `perms` and a `role`, with its
  `claims`.
- `engine_auth` and `pair_poll`: the signed messages and their signatures.

The Cloud tests use the same Cloud key seed (bytes 1..32), so a token minted by a local
test Worker verifies with `tokens.cloud_key.public`.

## Decisions

Where the plan left room, these are the choices, kept simple and standard:

- **Unpadded base64url everywhere**, raw public keys, decimal unix seconds in signed
  strings.
- **One signing key, no `kid` in token headers.** The engine pins a single key; rotating
  it means re-pairing, which is the point of pinning. `GET /v1/keys` is a JWK set so a
  later rotation scheme fits.
- **The client's proof is the static-key ECDH**, not a separate signature: `Z2` already
  binds the session to the token's device key, and a signature would need a second key
  type on the device. The engine, in turn, **signs its hello** with the machine key, so
  clients can check they reached the machine (the plan had no engine authentication).
- **One AES key, direction in the nonce**, nonces sent with each message (12 bytes) so
  mistakes are easy to debug, and strict in-order counters (WebSocket is ordered).
- **Tickets are signed, not stored:** a JWS with its own `typ`, made single use by the
  machine's Durable Object, so no extra table.
- **Every browser sign-in is a device;** signing out revokes it. So `dev` in a token is
  always meaningful, and revocation covers browsers and desktops alike.
- **`X-Raptr: 1` on every mutating request from every client**, rather than only for
  cookie-authenticated ones: one rule, nothing to get wrong.
- **RFC 8628 error names** for both polls (desktop sign-in and pairing).
- **Unlinked machines keep a tombstone** so an engine that was offline still learns, after
  proving its key, that it should forget its link.
- **Timeouts:** an engine has 10 s to authenticate; a client has 30 s to send `open`, and
  the engine 30 s to answer it.
- **Backpressure at the ends** (above), since the relay can't observe send buffers.
- **Plain SQL and small validators** in the Worker instead of Drizzle and Zod
  ([0007](decisions/0007-stack.md) named them): fewer dependencies, and the schema is
  small. One SQL migration file per change in `web/apps/cloud/migrations/`.
- **Rate limits** are fixed-window counters in D1, per IP; an hourly cron drops expired
  codes, challenges, sessions, invites and ended windows, and audit rows past 90 days.
  Each step runs on its own and a failure is logged as `cleanup failed (<step>)`.
- **Accounts are email-based:** an emailed link makes and signs in to an account (Resend's
  HTTP API behind one `sendEmail`; logged instead of sent in tests and local
  development). GitHub, Google and Discord are optional (OAuth with PKCE and a `__Host-`
  binding cookie against login CSRF) and need a verified email, which joins them to the
  account with that address. Passkeys and an authenticator app (TOTP written with
  WebCrypto, no new dependency) are second factors; a passkey also signs in on its own.
- **Teams:** a fifth role, `guest`, names "only what grants give". Cloud puts group grants
  in the token unevaluated, so it needs no copy of the engine's groups. Permission changes
  close the affected sessions through the relay instead of waiting for tokens to expire.
  Invites are deleted when taken (single use without a flag to forget). API tokens carry
  their own E2E key, so a script is a device like any other and the relay can't read its
  sessions either.

## Deploying

Nothing is deployed until the owner does this. One Worker, `raptr-cloud`, serves
`cloud.raptr.dev`: the web app (`web/apps/app`'s `build:web`, `dist-web/`, as static
assets with a single-page fallback) and the API (`/v1/*` and `/health` reach the Worker
first). One `wrangler deploy` from `web/apps/cloud` uploads both.

**Owner checklist**

1. A Cloudflare account with the `raptr.dev` zone on it.
2. A D1 database: `pnpm --filter @raptr/cloud exec wrangler d1 create raptr-cloud`; put the
   printed `database_id` in `web/apps/cloud/wrangler.jsonc` and commit it (raptr.dev's is
   there; the deploy refuses the all-zero placeholder). The deploy applies the migrations
   (`migrations/0001_v0_1.sql`, 0.1's whole schema), then checks the schema has 0.1's
   tables and columns before deploying. A database migrated before 0.1's schema was
   squashed fails there: wipe it and deploy again.
3. The signing key, made once and **backed up somewhere safe** (every linked machine pins
   it; losing or changing it means re-linking every machine):
   `pnpm --filter @raptr/cloud keygen | pnpm --filter @raptr/cloud exec wrangler secret put LINK_SIGNING_KEY`.
4. The domain, attached by hand in the dashboard after the first deploy (never in
   `wrangler.jsonc`: the deploy token has no DNS rights): `cloud.raptr.dev` on the Worker
   `raptr-cloud`.
5. The GitHub environment `production` (deployments from `main` only) for
   `.github/workflows/cloud.yml`: the secret `CLOUDFLARE_API_TOKEN`, the Cloudflare token
   `gh-raptr-deploy` (account: Workers Scripts Write, Account Settings Read, D1 Write;
   zone `raptr.dev`: Zone Read, Workers Routes Write), and the variable
   `CLOUDFLARE_ACCOUNT_ID`. With both set, every push to `main` that touches
   `web/apps/cloud`, `web/apps/app`, `web/packages` or the lockfile, once `web.yml`'s
   checks have passed for it, checks, tests, applies the D1 migrations, builds the web
   app and deploys the Worker with it; "Run workflow" does it by hand.
6. A budget: Workers, Durable Objects (billed per request and per connected machine; idle
   machines hibernate) and D1.
7. **Email** (required: accounts are email-based), through [Resend](https://resend.com):
   - **Domain:** `cloud.raptr.dev`, verified at Resend: its DKIM and SPF records, with the
     return path `send.cloud` (a subdomain, as Resend advises, keeps the root domain's
     reputation apart). **Open and click tracking are off** for it (click tracking would
     rewrite the sign-in links).
   - **DMARC** is inherited from `raptr.dev` (`p=reject`, strict alignment), which the
     DKIM signature and the return path on `cloud.raptr.dev` both pass.
   - **The key:** `worker-raptr-cloud-email`, sending access only and to this domain only,
     goes in with `wrangler secret put RESEND_API_KEY`. Until it's set the Worker runs as
     usual and email sign-in answers `503 email_not_configured`.
   - **Sender and replies:** `EMAIL_FROM` (`Raptr Cloud <notifications@cloud.raptr.dev>`)
     and `EMAIL_REPLY_TO` (`support@raptr.dev`, a monitored Workspace group: Resend counts
     no-reply addresses against trust and deliverability) are vars in `wrangler.jsonc`.
   - **Limits:** Resend's free plan sends 100 emails a day and 3,000 a month. Cloud keeps
     its own daily budget below that, `EMAIL_DAILY_LIMIT` in `wrangler.jsonc` (90; raise
     it with a paid plan), with a fifth held for security notices so they still go when
     sign-in links are spent. Past the budget Cloud answers `503 email_unavailable` and
     logs `email budget exhausted`; past Resend's quota, Resend answers 429 and Cloud logs
     `resend: 429 daily_quota_exceeded` and the like. Alert on both strings (Workers
     Observability → an alert on a log search).
   - **Abuse in front of the Worker (optional, recommended once it's busy):** Cloudflare
     can drop floods before they reach the Worker and D1. In the `raptr.dev` zone, a WAF
     rate-limiting rule on `cloud.raptr.dev/v1/auth/email/start` and `/v1/pair/claim`
     (say 20 requests a minute per IP, blocking for 10 minutes) costs nothing on the free
     plan. For sign-up spam, Turnstile on the email form is the next step: a widget on the
     sign-in page and a check of its token in `email/start` (not built yet). Neither
     changes the API.
   - **"The email never came":** check Resend's suppression list. An address that bounced
     or marked an email as spam is suppressed and gets nothing until it's removed there.

   Another sender fits behind `sendEmail` in `src/email.ts`.
8. Optional providers (each off until set):
   - **GitHub:** an OAuth app (Settings → Developer settings → OAuth Apps) with the
     callback URL `https://cloud.raptr.dev/v1/auth/oauth/github/callback`. Put its client id
     in `GITHUB_CLIENT_ID` (a var in `wrangler.jsonc`, or a secret) and
     `wrangler secret put GITHUB_CLIENT_SECRET`.
   - **Google:** an OAuth client of type "Web application" (Google Cloud console → APIs &
     Services → Credentials; consent screen with the `openid`, `email` and `profile`
     scopes) with the redirect URI `https://cloud.raptr.dev/v1/auth/oauth/google/callback`.
     `GOOGLE_CLIENT_ID`, and `wrangler secret put GOOGLE_CLIENT_SECRET`.
   - **Discord:** an application (Developer Portal → OAuth2) with the redirect
     `https://cloud.raptr.dev/v1/auth/oauth/discord/callback`. `DISCORD_CLIENT_ID`, and
     `wrangler secret put DISCORD_CLIENT_SECRET`.

   Self-hosters use their own `CLOUD_URL` in those callback URLs. 2FA needs nothing more:
   authenticator secrets are sealed with a key derived from `LINK_SIGNING_KEY`.

**Self-hosting:** the same steps on your own account and domain. Change `CLOUD_URL`,
`APP_ORIGIN` (the same origin), `RP_ID`, `EMAIL_FROM`, `EMAIL_REPLY_TO` and `database_id`
in `wrangler.jsonc`, and build the web app for your Cloud before deploying (its CSP and
API calls name that origin):
`VITE_RAPTR_CLOUD_URL=https://cloud.example.com pnpm --filter @raptr/app build:web`. Attach
your domain, then set the desktop app's Cloud URL setting to yours. Raptr Cloud is
AGPL-3.0.

**Locally:** copy `web/apps/cloud/.dev.vars.example` to `.dev.vars`, fill in a key, and run
`pnpm cloud`: it builds the web app for `http://localhost:8787`, then wrangler dev serves
the app and the API there, as in production, with a local D1
(`pnpm --filter @raptr/cloud exec wrangler d1 migrations apply DB --local` first). Sign-in
emails appear in its log (`[raptr email]`) rather than being sent. The Vite dev server
(`pnpm app`, `http://localhost:5173`) can use the same Cloud through CORS.
