#!/bin/bash
# Makes the minisign key pair that signs Raptr's update manifest (latest.json).
# Run it once, on a computer you trust; it writes nothing into the repository.
#
#   scripts/update-key.sh
#
# Then:
#   1. Add the secret key it prints as the repository secret RAPTR_UPDATE_KEY
#      (Settings → Secrets and variables → Actions). release.yml signs with it.
#   2. Paste the public key it prints into PUBLIC_KEY in
#      crates/raptr-core/src/integrations/updates/manifest.rs and commit that.
#   3. Keep the key files somewhere safe and offline, then delete the temporary folder.
#
# Releases built before step 2 ships can't be updated in place: the app links to the
# download page instead. Losing the secret key means shipping a new public key the same
# way (people on old versions update by hand once).
#
# Needs minisign: `brew install minisign`, `apt install minisign`, or
# https://jedisct1.github.io/minisign/.
set -euo pipefail

if ! command -v minisign >/dev/null; then
    echo "minisign isn't installed (brew install minisign / apt install minisign)" >&2
    exit 1
fi

dir="$(mktemp -d)"
chmod 700 "$dir"
# -W: no password, so CI can sign without a prompt. The secret is the password-free
# key file; guard it like a password.
minisign -G -W -p "$dir/raptr-update.pub" -s "$dir/raptr-update.key" >/dev/null

echo "== Secret key: add ALL of this as the GitHub secret RAPTR_UPDATE_KEY =="
cat "$dir/raptr-update.key"
echo
echo "== Public key: paste this line into PUBLIC_KEY in"
echo "   crates/raptr-core/src/integrations/updates/manifest.rs =="
sed -n 2p "$dir/raptr-update.pub"
echo
echo "The key files are in $dir. Keep a safe offline copy, then delete that folder."
