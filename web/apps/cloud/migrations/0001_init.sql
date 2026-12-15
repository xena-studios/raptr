-- Raptr Cloud's schema for 0.1. Times are unix seconds; ids are opaque strings (a short
-- prefix and 24 base32 characters). Live per-machine state lives in each machine's Durable
-- Object, not here. Roles live in org_members.role: owner, admin, operator, viewer or guest
-- (decision 0011; docs/link-protocol.md, "Teams").

-- Accounts ----------------------------------------------------------------------------------

-- An account is its email: required, verified (by a link, or a provider that verified it),
-- one per account, stored lowercased. name is the display name (1 to 60 characters).
CREATE TABLE users (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  email TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL
);

-- Profile pictures, stored here (never hotlinked from a provider): a WebP, PNG or JPEG of at
-- most 200 KB, checked by its magic bytes. hash (of the bytes) versions its URL,
-- /v1/avatars/<user_id>?v=<hash>, so it can be cached for good.
CREATE TABLE user_avatars (
  user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  content_type TEXT NOT NULL,
  bytes BLOB NOT NULL,
  hash TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);

-- An account at GitHub, Google or Discord that signs in to a user: subject is the
-- provider's stable id for it (GitHub's numeric id, never the login). One per provider per
-- user. email is the provider's verified email, for display; avatar_url its picture as of
-- the last sign-in (an allowlisted host only), to offer "use my GitHub picture".
CREATE TABLE identities (
  provider TEXT NOT NULL,
  subject TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  email TEXT,
  avatar_url TEXT,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  PRIMARY KEY (provider, subject)
);
CREATE UNIQUE INDEX identities_user ON identities(user_id, provider);

-- WebAuthn credentials: sign in on their own, or a second step after an email link or a
-- provider. id is the credential id (base64url).
CREATE TABLE passkeys (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  public_key TEXT NOT NULL,
  counter INTEGER NOT NULL DEFAULT 0,
  transports TEXT,
  device_type TEXT,
  backed_up INTEGER NOT NULL DEFAULT 0,
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER
);
CREATE INDEX passkeys_user ON passkeys(user_id);

-- Authenticator-app 2FA. secret is AES-GCM sealed under a key derived from
-- LINK_SIGNING_KEY (base64url of iv || ciphertext); enabled_at is null while it's being
-- set up. last_step is the last 30-second step accepted, so a code works once.
CREATE TABLE totp (
  user_id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
  secret TEXT NOT NULL,
  enabled_at INTEGER,
  last_step INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

-- Recovery codes, made when the first second factor is added: HMAC-SHA-256 under a key
-- derived from LINK_SIGNING_KEY, over the user id and the code; each used once. They go
-- when the last second factor does.
CREATE TABLE recovery_codes (
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  code_hash TEXT NOT NULL,
  used_at INTEGER,
  PRIMARY KEY (user_id, code_hash)
);

-- A device is one browser or one desktop app. It holds the P-256 key E2E uses, and
-- (desktop) a long-lived token, stored as a SHA-256 hash.
CREATE TABLE devices (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  public_key TEXT,
  key_id TEXT,
  token_hash TEXT UNIQUE,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  revoked_at INTEGER
);
CREATE INDEX devices_user ON devices(user_id);

-- Browser sessions (the cookie). id is the SHA-256 of the cookie value.
CREATE TABLE sessions (
  id TEXT PRIMARY KEY,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX sessions_device ON sessions(device_id);

-- Orgs --------------------------------------------------------------------------------------

-- Every account has a personal org (an org of one); teams are orgs with more members.
CREATE TABLE orgs (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  personal INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);

CREATE TABLE org_members (
  org_id TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  role TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (org_id, user_id)
);
CREATE INDEX org_members_user ON org_members(user_id);

-- Invite links: single use, 7 days. token_hash is the SHA-256 of the link's token.
-- grants is a JSON array of { machine_id, target, permissions }. Taking an invite deletes it.
CREATE TABLE invites (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE,
  role TEXT NOT NULL,
  grants TEXT NOT NULL DEFAULT '[]',
  created_by TEXT,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX invites_org ON invites(org_id);

-- Service accounts (CI, scripts, AI tools): an org, a name and a role, plus grants.
CREATE TABLE service_accounts (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  role TEXT NOT NULL,
  created_by TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX service_accounts_org ON service_accounts(org_id);

-- API tokens (rat_<id>.<secret>.<key>): each works like a device. secret_hash is the
-- SHA-256 of <secret>; public_key and key_id are the P-256 device key whose private half
-- is <key>, which Cloud never keeps.
CREATE TABLE api_tokens (
  id TEXT PRIMARY KEY,
  service_account_id TEXT NOT NULL REFERENCES service_accounts(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  secret_hash TEXT NOT NULL,
  public_key TEXT NOT NULL,
  key_id TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER,
  last_used_at INTEGER,
  revoked_at INTEGER
);
CREATE INDEX api_tokens_account ON api_tokens(service_account_id);

-- Machines ----------------------------------------------------------------------------------

-- Unlinked machines keep a tombstone (unlinked_at) so a returning engine can be told, after
-- it proves its key, to forget its link. A tombstone outlives its org (org_id goes null
-- when the org is deleted, or its account).
CREATE TABLE machines (
  id TEXT PRIMARY KEY,
  org_id TEXT REFERENCES orgs(id) ON DELETE SET NULL,
  name TEXT NOT NULL,
  os TEXT NOT NULL,
  arch TEXT NOT NULL,
  version TEXT NOT NULL,
  public_key TEXT NOT NULL,
  created_by TEXT,
  created_at INTEGER NOT NULL,
  online INTEGER NOT NULL DEFAULT 0,
  last_seen INTEGER,
  unlinked_at INTEGER
);
CREATE INDEX machines_org ON machines(org_id);

-- Per-machine extras on top of a role, like Pterodactyl subusers. user_id is a user or a
-- service account (sva_…). target is "machine", "server:<id>" or "group:<name>"; Cloud
-- never evaluates groups, the engine does. permissions is a JSON array of 0005's names.
CREATE TABLE grants (
  org_id TEXT NOT NULL REFERENCES orgs(id) ON DELETE CASCADE,
  user_id TEXT NOT NULL,
  machine_id TEXT NOT NULL REFERENCES machines(id) ON DELETE CASCADE,
  target TEXT NOT NULL,
  permissions TEXT NOT NULL,
  PRIMARY KEY (org_id, user_id, machine_id, target)
);
CREATE INDEX grants_machine ON grants(machine_id);
CREATE INDEX grants_user ON grants(user_id);

CREATE TABLE pair_codes (
  pair_id TEXT PRIMARY KEY,
  code TEXT NOT NULL UNIQUE,
  machine_public_key TEXT NOT NULL,
  name TEXT NOT NULL,
  os TEXT NOT NULL,
  arch TEXT NOT NULL,
  version TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_polled_at INTEGER,
  machine_id TEXT,
  claimed_by TEXT
);

-- Short-lived flows -------------------------------------------------------------------------

-- The desktop sign-in (OAuth 2.0 device authorization, RFC 8628). id is the SHA-256 of
-- the device_code. ip and location (Cloudflare's rough guess) are where it was started
-- from, shown before it's approved (/device), so a code from someone else's computer
-- stands out.
CREATE TABLE device_codes (
  id TEXT PRIMARY KEY,
  user_code TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  public_key TEXT,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_polled_at INTEGER,
  approved_by TEXT,
  denied INTEGER NOT NULL DEFAULT 0,
  ip TEXT,
  location TEXT
);

-- Pending flows: WebAuthn ceremonies, OAuth states, email links and second steps.
CREATE TABLE challenges (
  id TEXT PRIMARY KEY,
  challenge TEXT NOT NULL,
  purpose TEXT NOT NULL,
  user_id TEXT,
  data TEXT,
  expires_at INTEGER NOT NULL
);

-- Fixed-window counters for rate limits: key is "<bucket>:<who>", window its start time.
CREATE TABLE rate_limits (
  key TEXT NOT NULL,
  window INTEGER NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY (key, window)
);

-- The audit log, kept 90 days. ip holds a prefix (IPv4 /24, IPv6 /64), never a full
-- address.
CREATE TABLE audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  org_id TEXT,
  user_id TEXT,
  device_id TEXT,
  machine_id TEXT,
  action TEXT NOT NULL,
  target TEXT,
  detail TEXT,
  ip TEXT
);
CREATE INDEX audit_user ON audit(user_id, at);
CREATE INDEX audit_org ON audit(org_id, at);
CREATE INDEX audit_at ON audit(at);
