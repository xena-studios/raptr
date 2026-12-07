#!/bin/bash
# KSP Dark Multiplayer. Downloads the DMP server release from d-mp.org.
# The universe (Universe/), settings and ban lists (Config/) and plugins are
# never touched; the server's files are only replaced once the download is
# complete.
set -euo pipefail
cd /mnt/server

want="${VERSION:-latest}"
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT
rm -rf "$build"
mkdir -p "$build"

page=$(curl -fsSL --retry 3 https://d-mp.org/downloads) || fail "d-mp.org can't be reached right now. Reinstall to try again."
# The releases, newest first, as d-mp.org lists them.
versions=$(grep -oE '/builds/release/v[0-9][0-9.]*/DMPServer\.zip' <<<"$page" | sed 's#/builds/release/v##; s#/DMPServer\.zip##' | awk '!seen[$0]++')
if [ "$want" = latest ]; then
    version=$(head -n 1 <<<"$versions")
    [ -n "$version" ] || fail "d-mp.org lists no server release right now. Reinstall to try again later."
else
    version="${want#v}"
    grep -qxF "$version" <<<"$versions" || fail "Dark Multiplayer has no release $want. Set Version to latest, or to a release such as $(head -n 1 <<<"$versions")."
fi

if [ -f DMPServer.exe ] && [ "$(cat .raptr-dmp 2>/dev/null)" = "$version" ]; then
    echo "Dark Multiplayer $version is already installed."
else
    echo "Downloading Dark Multiplayer $version"
    curl -fsSL --retry 3 -o "$build/DMPServer.zip" "https://d-mp.org/builds/release/v$version/DMPServer.zip" || fail "The download failed. Reinstall to try again."
    unzip -q "$build/DMPServer.zip" -d "$build/x"
    src=$(dirname "$(find "$build/x" -name DMPServer.exe | head -n 1)")
    [ -f "$src/DMPServer.exe" ] || fail "The download didn't contain the server. Reinstall to try again."
    cp -a "$src/." /mnt/server/
    echo "$version" > .raptr-dmp
fi

# The server fills in the rest of its settings on first start.
if [ ! -f Config/Settings.txt ]; then
    mkdir -p Config
    printf 'port=6702\nserverName=A Dark Multiplayer server\n' > Config/Settings.txt
fi
echo "Installed Dark Multiplayer $version."
