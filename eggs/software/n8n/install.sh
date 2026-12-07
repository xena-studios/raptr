#!/bin/bash
# n8n: picks n8n's version from npm and writes the package.json for it.
# Its packages are installed when the server starts, for the Node.js
# version it runs (and only again when the version or the Node.js version
# changes). Workflows, credentials and settings (.n8n/) are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
pkg=n8n
reg=https://registry.npmjs.org/n8n

want="${VERSION:-latest}"
want="${want#v}"
meta=$(curl -fsSL --retry 3 -H 'Accept: application/vnd.npm.install-v1+json' "$reg") ||
    fail "The npm registry can't be reached right now. Reinstall to try again."
if [ "$want" = latest ]; then
    version=$(jq -r '."dist-tags".latest' <<<"$meta")
else
    version=$(jq -r --arg v "$want" 'if .versions[$v] then $v else empty end' <<<"$meta")
    [ -n "$version" ] || fail "n8n has no version $want. Set Version to latest, or to a release such as $(jq -r '."dist-tags".latest' <<<"$meta"), then reinstall."
fi

cat > package.json.new <<JSON
{
  "name": "n8n-server",
  "private": true,
  "description": "n8n, installed by the server's egg. Change Version and reinstall to update.",
  "dependencies": {
    "$pkg": "$version"
  }
}
JSON
mv -f package.json.new package.json
mkdir -p .n8n
echo "Installed n8n $version (its packages are installed when the server starts)."
