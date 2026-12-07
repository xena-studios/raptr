#!/bin/bash
# Forgejo: downloads the Forgejo binary from Codeberg and checks it against
# Forgejo's checksum. Repositories, the database and settings are never
# touched, and the binary is only replaced once the new one checks out.
set -euo pipefail
cd /mnt/server

get() { curl -fsSL --retry 3 "$@"; }
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Forgejo has no build for this CPU ($(uname -m))." ;;
esac

api=https://codeberg.org/api/v1/repos/forgejo/forgejo/releases
latest=$(get "$api/latest" | jq -r '.tag_name') || fail "Codeberg can't be reached right now. Reinstall to try again."
latest="${latest#v}"
version="${VERSION:-latest}"
version="${version#v}"
[ "$version" = latest ] && version="$latest"
url="https://codeberg.org/forgejo/forgejo/releases/download/v$version/forgejo-$version-linux-$arch"
sum=$(get "$url.sha256" 2>/dev/null | cut -d' ' -f1) ||
    fail "Forgejo has no version $version. Set Version to latest, or to a release such as $latest."

if [ -f forgejo ] && [ "$(sha256sum forgejo | cut -d' ' -f1)" = "$sum" ]; then
    echo "Forgejo $version is already installed."
else
    echo "Downloading Forgejo $version"
    get -o forgejo.xz.new "$url.xz"
    xz -dc forgejo.xz.new > forgejo.new
    rm -f forgejo.xz.new
    [ "$(sha256sum forgejo.new | cut -d' ' -f1)" = "$sum" ] || { rm -f forgejo.new; fail "The download didn't match Forgejo's checksum. Reinstall to try again."; }
    chmod +x forgejo.new
    mv -f forgejo.new forgejo
fi

mkdir -p custom/conf data
# Older eggs kept the settings in app.ini or custom/app.ini: move them to
# where Forgejo looks, so the server keeps its setup.
if [ ! -f custom/conf/app.ini ]; then
    for old in app.ini custom/app.ini; do
        if [ -f "$old" ] && grep -q INSTALL_LOCK "$old"; then
            mv "$old" custom/conf/app.ini
            echo "Moved the settings from $old to custom/conf/app.ini."
            break
        fi
    done
fi
# A first configuration: SQLite, logs on the console. The owner finishes
# the setup on the first visit (admin account, site name, address), which
# Forgejo then saves here. Ports are kept up to date at every start.
if [ ! -f custom/conf/app.ini ]; then
    root_url=""
    case "${SERVER_IP:-}" in
        ""|0.0.0.0|127.0.0.1) ;;
        *) root_url="ROOT_URL = http://${SERVER_IP}:${SERVER_PORT}/" ;;
    esac
    cat > custom/conf/app.ini <<INI
Forgejo_NAME = Forgejo
RUN_MODE = prod
WORK_PATH = /home/container

[server]
PROTOCOL = http
HTTP_ADDR = 0.0.0.0
HTTP_PORT = ${SERVER_PORT:-3000}
${root_url}
START_SSH_SERVER = true
BUILTIN_SSH_SERVER_USER = git
SSH_PORT = ${SSH_PORT:-2020}
SSH_LISTEN_PORT = ${SSH_PORT:-2020}
DISABLE_SSH = ${DISABLE_SSH:-true}
Forgejo_DATA_PATH = /home/container/data
LFS_START_SERVER = true

[database]
DB_TYPE = sqlite3
PATH = /home/container/data/forgejo.db

[repository]
ROOT = /home/container/data/repositories

[log]
MODE = console
LEVEL = info
ROOT_PATH = /home/container/log

[security]
INSTALL_LOCK = false
INI
    echo "Wrote a first configuration. Open the server's address to finish setting Forgejo up."
fi
echo "Installed Forgejo $version."
