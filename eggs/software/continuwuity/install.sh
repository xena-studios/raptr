#!/bin/bash
# Continuwuity: downloads Continuwuity's static Linux build from its
# releases on forgejo.ellis.link, checked against the size the release
# lists (it publishes no checksums). The database and continuwuity.toml
# are never touched, and the binary is replaced only once it's complete.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
ua="raptr-installer (+https://raptr.dev)"
api=https://forgejo.ellis.link/api/v1/repos/continuwuation/continuwuity

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Continuwuity has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
if [ "$version" = latest ]; then
    release=$(curl -fsS --retry 3 -A "$ua" "$api/releases/latest") ||
        fail "forgejo.ellis.link can't be reached right now. Reinstall to try again."
else
    version="v${version#v}"
    code=$(curl -sS --retry 3 -A "$ua" -o /tmp/release.json -w '%{http_code}' "$api/releases/tags/$version") ||
        fail "forgejo.ellis.link can't be reached right now. Reinstall to try again."
    [ "$code" = 200 ] || fail "Continuwuity has no release $version. Set Version to latest, or to an existing release, then reinstall."
    release=$(cat /tmp/release.json)
fi
tag=$(jq -r .tag_name <<<"$release")
asset="conduwuit-linux-static-$arch"
read -r url size < <(jq -r --arg a "$asset" '.assets[] | select(.name == $a) | "\(.browser_download_url) \(.size)"' <<<"$release") ||
    fail "Continuwuity $tag has no build for this CPU ($arch)."

if [ -x continuwuity ] && [ "$(cat .continuwuity-version 2>/dev/null)" = "$tag" ]; then
    echo "Continuwuity $tag is already installed."
else
    echo "Downloading Continuwuity $tag"
    curl -fsSL --retry 3 -A "$ua" -o continuwuity.new "$url" || { rm -f continuwuity.new; fail "The download failed. Reinstall to try again."; }
    [ "$(stat -c %s continuwuity.new)" = "$size" ] || { rm -f continuwuity.new; fail "The download was incomplete. Reinstall to try again."; }
    chmod 0755 continuwuity.new
    mv -f continuwuity.new continuwuity
    echo "$tag" > .continuwuity-version
fi

mkdir -p database
if [ ! -f continuwuity.toml ]; then
    cat > continuwuity.toml <<'TOML'
# Continuwuity's settings: https://continuwuity.org/reference/config.html
# The server name, address, port, database folder, registration token and
# announcements are set by the server's settings, which win over this file.
# Restart the server after changing it.
[global]
# Accounts can be created only with a registration token: the one printed
# on the first start, the server's Registration token, or one made with
# "!admin token" in the admin room.
allow_registration = true
TOML
fi
echo "Installed Continuwuity $tag."
