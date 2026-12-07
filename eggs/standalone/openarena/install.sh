#!/bin/bash
# OpenArena. Takes the server from Debian's packages for the node's CPU:
# the ioquake3 engine, OpenArena's game code built for it, and the 0.8.8
# game data (apt checks every package against Debian's signed archive).
# Your settings (baseoa/server.cfg) and added maps and mods are never touched.
set -euo pipefail
cd /mnt/server

fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT
rm -rf "$build"
mkdir -p "$build"

pkgs=(ioquake3-server openarena-server openarena-data openarena-085-data openarena-088-data
    openarena-081-maps openarena-081-misc openarena-081-players openarena-081-players-mature openarena-081-textures)
apt-get update -qq >/dev/null 2>&1 || fail "Debian's package archive can't be reached right now. Reinstall to try again."
versions=$(apt-cache policy "${pkgs[@]}" | awk '/^[a-z0-9]/ { p = $1 } /Candidate:/ { printf "%s%s ", p, $2 }')
case "$versions" in *"(none)"*) fail "Debian's archive is missing an OpenArena package right now. Reinstall to try again later." ;; esac
version=$(apt-cache policy openarena-server | awk '/Candidate:/ { print $2 }')

if [ -x ioq3ded ] && [ "$(cat .raptr-openarena 2>/dev/null)" = "$(uname -m) $versions" ]; then
    echo "OpenArena $version is already installed."
else
    echo "Downloading OpenArena $version (about 420 MB)"
    (cd "$build" && apt-get download -qq "${pkgs[@]}") || fail "The download failed. Reinstall to try again."
    for deb in "$build"/*.deb; do dpkg-deb -x "$deb" "$build/x"; done
    x="$build/x"
    [ -x "$x/usr/lib/ioquake3/ioq3ded" ] || fail "The packages didn't contain the server. Reinstall to try again."
    mkdir -p baseoa missionpack
    # Debian links the data into the server's folder; here they're copied.
    cp -f "$x"/usr/share/games/openarena/baseoa/*.pk3 baseoa/
    cp -f "$x"/usr/share/games/openarena/missionpack/*.pk3 missionpack/
    cp -f "$x"/usr/lib/openarena-server/baseoa/qagame*.so baseoa/
    cp -f "$x"/usr/lib/openarena-server/missionpack/qagame*.so missionpack/
    cp -f "$x/usr/lib/ioquake3/ioq3ded" ioq3ded.new
    mv -f ioq3ded.new ioq3ded
    chmod +x ioq3ded
    echo "$(uname -m) $versions" > .raptr-openarena
fi

if [ ! -f baseoa/server.cfg ]; then
    cat > baseoa/server.cfg <<'CFG'
// Your OpenArena settings, run at every start. The server's name, port,
// players, passwords, game type and first map are set from the Startup page.
seta fraglimit 20
seta timelimit 15
seta capturelimit 8
seta g_allowVote 1
seta bot_minplayers 0
CFG
fi
echo "Installed OpenArena $version."
