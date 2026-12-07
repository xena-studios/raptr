#!/bin/bash
# Directus: writes the package.json for the chosen Directus version (from
# npm) and a first .env for SQLite, with its own secret. Directus itself is
# installed by npm when the server starts, for the Node.js version it runs.
# The database, uploads, extensions and .env are never touched once there.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

meta=$(curl -fsSL --retry 3 -H 'Accept: application/vnd.npm.install-v1+json' https://registry.npmjs.org/directus) ||
    fail "npm can't be reached right now. Reinstall to try again."
latest=$(jq -r '."dist-tags".latest' <<<"$meta")
version="${VERSION:-latest}"
version="${version#v}"
[ "$version" = latest ] && version="$latest"
jq -e --arg v "$version" '.versions[$v]' <<<"$meta" > /dev/null ||
    fail "Directus has no version $version. Set Version to latest, or to a release such as $latest, then reinstall."
major=${version%%.*}
[ "$major" -ge 11 ] || fail "This egg runs Directus 11 and newer. Set Version to latest, or to a release such as $latest, then reinstall."

# sqlite3 6 needs a newer C library than Raptr's Node.js images (Debian 12)
# have: 5.1.7 works with Directus the same way.
jq -n --arg v "$version" '{private: true, name: "directus-server", dependencies: {directus: $v, sqlite3: "5.1.7"}, overrides: {sqlite3: "5.1.7"}}' > package.json
rm -f package-lock.json

mkdir -p data uploads extensions
if [ ! -f .env ]; then
    secret=$(head -c 32 /dev/urandom | od -An -tx1 | tr -d ' \n')
    cat > .env <<ENV
# Directus's settings: https://directus.io/docs/configuration/general
# The port, the public URL and usage reports are set by the server's
# settings. Restart the server after changing this file.
DB_CLIENT="sqlite3"
DB_FILENAME="./data/database.db"
SECRET="$secret"
STORAGE_LOCATIONS="local"
STORAGE_LOCAL_ROOT="./uploads"
EXTENSIONS_PATH="./extensions"
WEBSOCKETS_ENABLED=true
ENV
fi
echo "Set up Directus $version. It is downloaded when the server starts."
