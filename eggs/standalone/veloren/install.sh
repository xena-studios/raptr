#!/bin/bash
# Veloren: downloads the server from Veloren's download server, for the
# chosen channel and this node's CPU. Worlds, settings, the admin list and
# the database in userdata are never touched.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
dl=https://download.veloren.net
fail() { echo "$1"; exit 1; }
case $(uname -m) in
x86_64) arch=x86_64 ;;
aarch64) arch=aarch64 ;;
*) fail "Veloren's server isn't built for $(uname -m) CPUs." ;;
esac
channel="${VERSION:-weekly}"
channels=$(curl -fsSL --retry 3 -A "$ua" "$dl/channels/linux/$arch") || fail "Veloren's download server can't be reached right now. Reinstall to try again."
jq -e --arg c "$channel" 'index($c) != null' <<<"$channels" >/dev/null ||
    fail "Veloren has no $channel channel. Set Version to one of: $(jq -r 'join(", ")' <<<"$channels")."
rev=$(curl -fsSL --retry 3 -A "$ua" "$dl/version/linux/$arch/$channel") || fail "Veloren's download server can't be reached right now. Reinstall to try again."

# The settings the server's Startup page owns, for the first start; Veloren
# fills in the rest. Later the egg's config edits keep them in step.
cfg=userdata/server/server_config/settings.ron
if [ ! -f "$cfg" ]; then
    mkdir -p "${cfg%/*}"
    cat > "$cfg" <<CFG
(
    gameserver_protocols: [
        Tcp(
            address: "0.0.0.0:${SERVER_PORT:-14004}",
        ),
    ],
    max_players: 100,
    server_name: "Veloren Server",
)
CFG
fi

if [ "$(cat .raptr-veloren 2>/dev/null)" = "$channel $rev" ] && [ -x veloren-server-cli ]; then
    echo "Veloren $channel (${rev:0:10}) is already installed."
    exit 0
fi

build=/mnt/server/.raptr-build
rm -rf "$build"; mkdir -p "$build"
trap 'rm -rf "$build"' EXIT
echo "Downloading Veloren $channel (${rev:0:10}), about 450 MB"
curl -fsSL --retry 3 -A "$ua" -o "$build/veloren.zip" "$dl/latest/linux/$arch/$channel"
unzip -tq "$build/veloren.zip" >/dev/null || fail "The download from Veloren is damaged. Reinstall to try again."
# The server and the game's assets; the client in the same download isn't needed.
unzip -q "$build/veloren.zip" veloren-server-cli 'assets/*' -d "$build/x"
chmod +x "$build/x/veloren-server-cli"
rm -rf assets.old
[ ! -d assets ] || mv assets assets.old
mv "$build/x/assets" assets
mv -f "$build/x/veloren-server-cli" veloren-server-cli
rm -rf assets.old
echo "$channel $rev" > .raptr-veloren
echo "Installed Veloren $channel (${rev:0:10})."
