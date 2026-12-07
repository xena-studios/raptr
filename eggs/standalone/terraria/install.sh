#!/bin/bash
# Terraria: downloads the chosen dedicated server from terraria.org. Worlds
# and serverconfig.txt are never touched.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
api=https://terraria.org/api
fail() { echo "$1"; exit 1; }
[ "$(uname -m)" = x86_64 ] || fail "Terraria's Linux server is only built for x86-64 (amd64) CPUs, and this node is $(uname -m)."

latest=$(curl -fsSL --retry 3 -A "$ua" "$api/get/dedicated-servers-names" | jq -r '.[0]' | grep -oE '[0-9]+') ||
    fail "terraria.org can't be reached right now. Reinstall to try again."
version="${TERRARIA_VERSION:-latest}"
if [ "$version" = latest ]; then
    num=$latest
else
    num=${version//./}  # 1.4.5.8 is file 1458
fi
code=$(curl -sS -o /dev/null -w '%{http_code}' --retry 3 -A "$ua" -r 0-0 "$api/download/pc-dedicated-server/terraria-server-$num.zip") ||
    fail "terraria.org can't be reached right now. Reinstall to try again."
case $code in 200|206) ;; *) fail "terraria.org has no server for Terraria $version. Set Version to latest, or to a version such as $(sed -E 's/(.)/\1./g; s/\.$//' <<<"$latest").";; esac
pretty=$(sed -E 's/(.)/\1./g; s/\.$//' <<<"$num")

if [ "$(cat .raptr-terraria 2>/dev/null)" = "$num" ] && [ -x TerrariaServer.bin.x86_64 ]; then
    echo "Terraria $pretty is already installed."
else
    build=/mnt/server/.raptr-build
    rm -rf "$build"; mkdir -p "$build"
    trap 'rm -rf "$build"' EXIT
    echo "Downloading Terraria $pretty"
    curl -fsSL --retry 3 -A "$ua" -o "$build/server.zip" "$api/download/pc-dedicated-server/terraria-server-$num.zip"
    unzip -tq "$build/server.zip" >/dev/null || fail "The download from terraria.org is damaged. Reinstall to try again."
    unzip -q "$build/server.zip" -d "$build/x"
    src=$(find "$build/x" -maxdepth 3 -type d -name Linux | head -n1)
    [ -n "$src" ] || fail "terraria.org's download has no Linux server in it."
    cp -a "$src/." .
    chmod +x TerrariaServer.bin.x86_64
    echo "$num" > .raptr-terraria
fi

mkdir -p saves/Worlds
if [ ! -f serverconfig.txt ]; then
    cat > serverconfig.txt <<'CFG'
worldpath=/home/container/saves/Worlds
worldname=world
world=/home/container/saves/Worlds/world.wld
autocreate=1
difficulty=0
port=7777
maxplayers=8
CFG
fi
echo "Installed Terraria $pretty."
