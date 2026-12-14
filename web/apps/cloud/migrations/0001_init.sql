-- Raptr Cloud, first schema. Times are unix seconds. Ids are opaque strings.
-- Live per-machine state lives in each machine's Durable Object, not here.

-- An account is its email: required, verified (by a link, or a provider that verified it),
-- one per account, stored lowercased.
CREATE TABLE users (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  email TEXT NOT NULL UNIQUE,
  created_at INTEGER NOT NULL
);

-- Every account has a personal org (an org of one); teams grow org_members in step 3.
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

-- Unlinked machines keep a tombstone (unlinked_at) so a returning engine can be told, after
-- it proves its key, to forget its link.
CREATE TABLE machines (
  id TEXT PRIMARY KEY,
  org_id TEXT NOT NULL REFERENCES orgs(id),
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

-- The desktop sign-in (OAuth 2.0 device authorization, RFC 8628). id is the SHA-256 of
-- the device_code.
CREATE TABLE device_codes (
  id TEXT PRIMARY KEY,
  user_code TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  public_key TEXT,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL,
  last_polled_at INTEGER,
  approved_by TEXT,
  denied INTEGER NOT NULL DEFAULT 0
);

-- Pending WebAuthn ceremonies: the challenge, and for sign-up the account to create.
CREATE TABLE challenges (
  id TEXT PRIMARY KEY,
  challenge TEXT NOT NULL,
  purpose TEXT NOT NULL,
  user_id TEXT,
  data TEXT,
  expires_at INTEGER NOT NULL
);

-- Fixed-window counters for rate limits: key is "<bucket>:<ip>", window its start time.
CREATE TABLE rate_limits (
  key TEXT NOT NULL,
  window INTEGER NOT NULL,
  count INTEGER NOT NULL,
  PRIMARY KEY (key, window)
);

-- Minimal for now: sign-ins, pairings, revocations. Step 3 grows it into the audit log.
CREATE TABLE audit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  at INTEGER NOT NULL,
  org_id TEXT,
  user_id TEXT,
  device_id TEXT,
  action TEXT NOT NULL,
  target TEXT,
  ip TEXT
);
CREATE INDEX audit_user ON audit(user_id, at);
