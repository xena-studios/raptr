-- Where a desktop sign-in was started from, shown before it's approved (/device): the
-- address and Cloudflare's rough location for it, so a code from someone else's
-- computer stands out.
ALTER TABLE device_codes ADD COLUMN ip TEXT;
ALTER TABLE device_codes ADD COLUMN location TEXT;
