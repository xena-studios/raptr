#!/bin/bash
# The Lounge: picks the version from npm's registry and writes it to
# app/package.json; the server installs it (and its dependencies, for the
# Node.js version it runs) when it next starts. Users, settings and logs
# (data/) are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
pkg=thelounge

meta=$(curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" -H "Accept: application/vnd.npm.install-v1+json" "https://registry.npmjs.org/$pkg") ||
    fail "npm's registry can't be reached right now. Reinstall to try again."
latest=$(jq -r '."dist-tags".latest' <<<"$meta")
want="${VERSION:-latest}"
want="${want#v}"
[ "$want" = latest ] && want="$latest"
jq -e --arg v "$want" '.versions[$v]' <<<"$meta" >/dev/null ||
    fail "The Lounge has no version $want. Set Version to latest, or to a release such as $latest, then reinstall."

mkdir -p app data
if [ -f app/package.json ] && [ "$(jq -r ".dependencies.$pkg" app/package.json)" = "$want" ]; then
    echo "The Lounge $want is already chosen."
else
    jq -n --arg v "$want" '{name: "raptr-thelounge", private: true, dependencies: {thelounge: $v}}' > app/package.json.new
    mv -f app/package.json.new app/package.json
fi
echo "Installed The Lounge $want; it's set up when the server starts."
