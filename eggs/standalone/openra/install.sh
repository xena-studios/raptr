#!/bin/bash
# OpenRA: downloads the chosen mod's AppImage (Red Alert, Tiberian Dawn or
# Dune 2000) from OpenRA's GitHub releases and unpacks it. Maps, replays
# and settings in .config/openra are never touched, and the game is
# replaced only once the new one has unpacked.
set -euo pipefail
cd /mnt/server

repo=OpenRA/OpenRA
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

[ "$(uname -m)" = x86_64 ] || fail "OpenRA's Linux server only runs on x86_64 (amd64) nodes."
case "${MOD:-ra}" in
    ra) name=Red-Alert ;;
    cnc) name=Tiberian-Dawn ;;
    d2k) name=Dune-2000 ;;
    *) fail "Mod must be ra (Red Alert), cnc (Tiberian Dawn) or d2k (Dune 2000)." ;;
esac

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(gh-release tag "$repo") || fail "GitHub can't be reached right now. Reinstall to try again."
else
    tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
        fail "OpenRA has no version $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" 2>/dev/null || echo release-20250330)."
fi
asset="OpenRA-$name-x86_64.AppImage"

if [ -x squashfs-root/AppRun ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag $MOD" ]; then
    echo "OpenRA $tag ($name) is already installed."
else
    mkdir -p "$build"
    echo "Downloading OpenRA $tag ($name)"
    gh-release download "$repo" "$tag" "$asset" "$build/openra.AppImage" || fail "OpenRA $tag has no $name download."
    chmod +x "$build/openra.AppImage"
    (cd "$build" && ./openra.AppImage --appimage-extract >/dev/null) || fail "The AppImage couldn't be unpacked."
    rm -rf squashfs-root
    mv "$build/squashfs-root" squashfs-root
    echo "$tag $MOD" > .raptr-version
fi
echo "Installed OpenRA $tag ($name)."
