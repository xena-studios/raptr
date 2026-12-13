-- Teams (decision 0011, step 3): grants, invites, service accounts and API tokens, and the
-- audit log grown from step 2's minimal one. Roles live in org_members.role: owner, admin,
-- operator, viewer or guest (only what grants give).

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

-- The audit log: which machine, and a short detail. From now on ip holds a prefix (IPv4
-- /24, IPv6 /64), never a full address. Kept 90 days.
ALTER TABLE audit ADD COLUMN machine_id TEXT;
ALTER TABLE audit ADD COLUMN detail TEXT;
CREATE INDEX audit_org ON audit(org_id, at);
CREATE INDEX audit_at ON audit(at);
