-- More ways to sign in, and two-factor authentication: GitHub, Google and Discord
-- (identities), and an authenticator app (TOTP) with recovery codes. A passkey or TOTP on
-- an account makes every email-link or provider sign-in finish with one of them.

-- An account at GitHub, Google or Discord that signs in to a user: subject is the
-- provider's stable id for it (GitHub's numeric id, never the login). One per provider per
-- user. email is the provider's verified email, for display.
CREATE TABLE identities (
  provider TEXT NOT NULL,
  subject TEXT NOT NULL,
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  email TEXT,
  created_at INTEGER NOT NULL,
  last_used_at INTEGER,
  PRIMARY KEY (provider, subject)
);
CREATE UNIQUE INDEX identities_user ON identities(user_id, provider);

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
-- derived from LINK_SIGNING_KEY, over the user id and the code; each used
-- once. They go when the last second factor does.
CREATE TABLE recovery_codes (
  user_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  code_hash TEXT NOT NULL,
  used_at INTEGER,
  PRIMARY KEY (user_id, code_hash)
);
