#!/bin/bash
# Rimworld Together: downloads the server from the mod's GitHub releases,
# checked against GitHub's checksum. Saves, users and configs are never
# touched; the server is replaced only once the new one has downloaded.
set -euo pipefail
cd /mnt/server

repo=RimWorld-Together/Rimworld-Together
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(gh-release tag "$repo") || fail "GitHub can't be reached right now. Reinstall to try again."
else
    tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
        fail "Rimworld Together has no version $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" 2>/dev/null || echo 26.11.2.1)."
fi
assets=$(gh-release assets "$repo" "$tag") || fail "GitHub can't be reached right now. Reinstall to try again."
case "$(uname -m)" in
    x86_64) a=x64 ;;
    aarch64) a=arm64 ;;
    *) fail "Rimworld Together has no server for this CPU." ;;
esac
# The self-contained server (it needs no .NET installed).
asset=$(awk '{print $1}' <<<"$assets" | grep -xiE "Server-linux-$a\.zip" | head -n1 || true)
[ -n "$asset" ] || fail "Rimworld Together $tag has no Linux $a server to download."
sum=$(awk -v a="$asset" '$1 == a { print $2 }' <<<"$assets")

if [ -x RTServer ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag $sum" ]; then
    echo "Rimworld Together $tag is already installed."
else
    mkdir -p "$build/x"
    echo "Downloading Rimworld Together $tag ($asset)"
    gh-release download "$repo" "$tag" "$asset" "$build/server.zip" || fail "The download failed. Reinstall to try again."
    unzip -q "$build/server.zip" -d "$build/x"
    [ -f "$build/x/RTServer" ] || fail "The download has no server in it."
    chmod +x "$build/x/RTServer"
    mv -f "$build/x/RTServer" RTServer
    rm -f GameServer
    echo "$tag $sum" > .raptr-version
fi

# The server writes the rest of its settings on first start; this makes it
# listen on the server's port from the start.
if [ ! -f Configs/ServerConfig.json ]; then
    mkdir -p Configs
    jq -n --argjson port "${SERVER_PORT:-25555}" --argjson max "${MAX_PLAYERS:-100}" \
        '{Name: "RimWorld Together Server", IP: "0.0.0.0", Port: $port, MaxPlayers: $max}' > Configs/ServerConfig.json
fi
echo "Installed Rimworld Together $tag."
