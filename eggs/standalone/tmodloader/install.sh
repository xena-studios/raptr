#!/bin/bash
# tModLoader. Downloads the release from tModLoader's GitHub releases and
# checks it against GitHub's SHA-256. Worlds (saves/), mods (mods/) and
# serverconfig.txt are never touched; the game's files are only replaced
# once the new release has downloaded and checked out.
set -euo pipefail
cd /mnt/server

repo=tModLoader/tModLoader
want="${VERSION:-latest}"
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT
rm -rf "$build"
mkdir -p "$build"

if [ "$want" = latest ]; then
    tag=$(gh-release tag "$repo" latest) || fail "GitHub can't be reached right now. Reinstall to try again."
else
    tag="v${want#v}"
    case "$tag" in v0.*) fail "tModLoader $tag is for the old Terraria 1.3 and isn't supported. Set Version to latest, or to a 2022 or newer release such as v2026.09.3.1." ;; esac
    gh-release tag "$repo" "$tag" >/dev/null 2>&1 || fail "tModLoader has no release $tag. Set Version to latest, or to a release such as v2026.09.3.1."
fi
sum=$(gh-release assets "$repo" "$tag" | awk '$1 == "tModLoader.zip" { print $2 }') || fail "GitHub can't be reached right now. Reinstall to try again."
[ -n "$sum" ] || fail "tModLoader $tag has no tModLoader.zip to install."

if [ -f tModLoader.dll ] && [ "$(cat .raptr-tmodloader 2>/dev/null)" = "$tag $sum" ]; then
    echo "tModLoader $tag is already installed."
else
    echo "Downloading tModLoader $tag"
    gh-release download "$repo" "$tag" tModLoader.zip "$build/tModLoader.zip" || fail "The download failed. Reinstall to try again."
    mkdir "$build/x"
    # Not its example serverconfig.txt, which would replace yours.
    unzip -q "$build/tModLoader.zip" -d "$build/x" -x serverconfig.txt
    [ -f "$build/x/tModLoader.dll" ] || fail "The download didn't contain tModLoader. Reinstall to try again."
    # Libraries a release dropped would still load, so they're replaced whole.
    rm -rf Libraries
    cp -a "$build/x/." /mnt/server/
    echo "$tag $sum" > .raptr-tmodloader
fi
mkdir -p saves/Worlds mods
[ -f serverconfig.txt ] || printf '# tModLoader settings: https://terraria.wiki.gg/wiki/Server#Server_config_file\ndifficulty=0\n' > serverconfig.txt
# The .NET version it needs, which the startup command checks.
jq -r '.runtimeOptions.framework.version' tModLoader.runtimeconfig.json | cut -d. -f1 > .raptr-dotnet
echo "Installed tModLoader $tag. It needs .NET $(cat .raptr-dotnet)."
