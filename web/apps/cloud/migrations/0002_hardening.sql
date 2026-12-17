-- Hardening after the 0.1 audit. Additive only: rows already live keep working.

-- Who made each API token (a user id). When they leave the org, drop below admin or delete
-- their account, the tokens they made are revoked. Null for tokens made before this
-- column: those count as their service account's creator's (service_accounts.created_by).
ALTER TABLE api_tokens ADD COLUMN created_by TEXT;
CREATE INDEX api_tokens_created_by ON api_tokens(created_by);
CREATE INDEX service_accounts_created_by ON service_accounts(created_by);

-- What the hourly cleanup deletes by.
CREATE INDEX sessions_expires ON sessions(expires_at);
CREATE INDEX challenges_expires ON challenges(expires_at);
CREATE INDEX invites_expires ON invites(expires_at);
CREATE INDEX device_codes_expires ON device_codes(expires_at);
CREATE INDEX pair_codes_expires ON pair_codes(expires_at);
CREATE INDEX rate_limits_window ON rate_limits("window");

-- Profile pictures are now at most 32 KB (the app sends a 256 px WebP of a few KB). Larger
-- ones stored before stay until they're replaced.
