#!/bin/bash
# Actual Budget: picks the sync server's version from npm and writes the
# package.json for it. Its packages are installed when the server starts,
# for the Node.js version it runs (and only again when the version or the
# Node.js version changes). Budgets and settings (data/) are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
pkg=@actual-app/sync-server
reg=https://registry.npmjs.org/@actual-app%2Fsync-server

want="${VERSION:-latest}"
want="${want#v}"
meta=$(curl -fsSL --retry 3 -H 'Accept: application/vnd.npm.install-v1+json' "$reg") ||
    fail "The npm registry can't be reached right now. Reinstall to try again."
if [ "$want" = latest ]; then
    version=$(jq -r '."dist-tags".latest' <<<"$meta")
else
    version=$(jq -r --arg v "$want" 'if .versions[$v] then $v else empty end' <<<"$meta")
    [ -n "$version" ] || fail "Actual Budget has no version $want. Set Version to latest, or to a release such as $(jq -r '."dist-tags".latest' <<<"$meta"), then reinstall."
fi

cat > package.json.new <<JSON
{
  "name": "actual-budget",
  "private": true,
  "description": "Actual Budget's sync server, installed by the server's egg. Change Version and reinstall to update.",
  "dependencies": {
    "$pkg": "$version"
  }
}
JSON
mv -f package.json.new package.json
mkdir -p data
echo "Installed Actual Budget $version (its packages are installed when the server starts)."
