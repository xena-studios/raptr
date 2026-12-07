#!/bin/bash
# OpenRCT2. Downloads the chosen OpenRCT2 release's Linux build from its
# GitHub releases (checked against GitHub's checksum), and Debian's libzip,
# which it needs (checked against Debian's). Your parks, saves and settings
# in ServerData/ are never touched; the game is replaced only once the new
# download has arrived whole.
set -euo pipefail
cd /mnt/server
repo=OpenRCT2/OpenRCT2
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

[ "$(uname -m)" = x86_64 ] || fail "OpenRCT2 publishes Linux builds for x86-64 only."
tag=$(gh-release tag "$repo" "${VERSION:-latest}" 2>/dev/null) ||
    fail "OpenRCT2 has no release ${VERSION:-latest}. Set Version to latest, or to a release such as v0.5.7."
# The build for Debian 13, which the server's image runs.
asset="OpenRCT2-$tag-Linux-trixie-x86_64.tar.gz"
grep -q "^$asset " <<<"$(gh-release assets "$repo" "$tag")" ||
    fail "OpenRCT2 $tag has no build for this server's system (Debian 13). Choose a newer version."

if [ -x OpenRCT2/openrct2-cli ] && [ -f OpenRCT2/libzip.so.5 ] && [ "$(cat OpenRCT2/.raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "OpenRCT2 $tag is already installed."
else
    rm -rf "$build" && mkdir -p "$build/x" "$build/zip"
    echo "Downloading OpenRCT2 $tag"
    gh-release download "$repo" "$tag" "$asset" "$build/o.tar.gz" || fail "The download failed. Reinstall to try again."
    tar -xzf "$build/o.tar.gz" -C "$build/x"
    [ -x "$build/x/OpenRCT2/openrct2-cli" ] || fail "OpenRCT2 $tag's download has no server in it. Choose another version."
    rm -f "$build/x/OpenRCT2/openrct2"   # the game client

    # libzip, from Debian 13 like the rest of the image.
    pkg=$(curl -fsSL --retry 3 https://deb.debian.org/debian/dists/trixie/main/binary-amd64/Packages.xz | xz -d |
        awk -v RS= '/(^|\n)Package: libzip5\n/') || fail "Debian's package list can't be reached right now. Reinstall to try again."
    file=$(sed -n 's/^Filename: //p' <<<"$pkg") sum=$(sed -n 's/^SHA256: //p' <<<"$pkg")
    [ -n "$file" ] && [ -n "$sum" ] || fail "Debian's package list has no libzip. Reinstall to try again later."
    curl -fsSL --retry 3 -o "$build/libzip.deb" "https://deb.debian.org/debian/$file" || fail "The download of libzip failed. Reinstall to try again."
    [ "$(sha256sum "$build/libzip.deb" | cut -d' ' -f1)" = "$sum" ] || fail "libzip didn't match Debian's checksum. Reinstall to try again."
    dpkg-deb -x "$build/libzip.deb" "$build/zip"
    cp -a "$build/zip/usr/lib/x86_64-linux-gnu/"libzip.so.5* "$build/x/OpenRCT2/"

    echo "$tag" > "$build/x/OpenRCT2/.raptr-version"
    rm -rf OpenRCT2 && mv "$build/x/OpenRCT2" OpenRCT2
fi

# A park to start with: OpenRCT2 can't make one without the original game.
mkdir -p ServerData/save
if [ ! -f ServerData/save/save.park ]; then
    echo "Downloading a starting park"
    curl -fsSL --retry 3 -o ServerData/save/save.park.part https://raw.githubusercontent.com/pterodactyl/game-eggs/main/openrct2/save.park ||
        fail "The starting park's download failed. Reinstall to try again."
    mv ServerData/save/save.park.part ServerData/save/save.park
fi
echo "Installed OpenRCT2 $tag."
