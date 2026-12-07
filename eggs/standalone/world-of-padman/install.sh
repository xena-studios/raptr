#!/bin/bash
# World of PADMAN: downloads a release from GitHub (checked against
# GitHub's checksum when it has one) and keeps only what the server needs:
# the dedicated server and the game's data. Config files the game ships are
# added only when they aren't there yet, so your edits are kept.
set -euo pipefail
cd /mnt/server

repo=PadWorld-Entertainment/worldofpadman
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(gh-release tag "$repo") || fail "GitHub can't be reached right now. Reinstall to try again."
else
    case "$want" in v*) ;; *) want="v$want" ;; esac
    tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
        fail "World of PADMAN has no version $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" 2>/dev/null || echo v1.7.0)."
fi
assets=$(gh-release assets "$repo" "$tag") || fail "GitHub can't be reached right now. Reinstall to try again."
asset=$(awk '{print $1}' <<<"$assets" | grep -E 'unified\.zip$' | head -n1 || true)
[ -n "$asset" ] || fail "World of PADMAN $tag has no Linux download."

if [ -f wopded.x86_64 ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "World of PADMAN $tag is already installed."
else
    mkdir -p "$build/x"
    echo "Downloading World of PADMAN $tag (about 1.2 GB)"
    gh-release download "$repo" "$tag" "$asset" "$build/wop.zip" || fail "The download failed. Reinstall to try again."
    unzip -q "$build/wop.zip" 'wopded.x86_64' 'wop/*' -x 'wop/*.dylib' 'wop/*.dll' -d "$build/x"
    rm -f "$build/wop.zip"
    [ -f "$build/x/wopded.x86_64" ] || fail "World of PADMAN $tag has no Linux server in its download."
    # Config files are the server's own once they're there.
    for f in "$build"/x/wop/*.cfg; do
        if [ -e "wop/$(basename "$f")" ]; then rm -f "$f"; fi
    done
    # Files the last version had and this one doesn't (its game data) are
    # removed; nothing else is.
    (cd "$build/x" && find . -type f ! -name '*.cfg' | sort) > "$build/files"
    if [ -f .raptr-files ]; then
        comm -23 <(sort .raptr-files) "$build/files" | while read -r f; do rm -f -- "$f"; done
    fi
    mkdir -p wop
    cp -a "$build/x/." .
    mv -f "$build/files" .raptr-files
    chmod +x wopded.x86_64
    echo "$tag" > .raptr-version
fi
echo "Installed World of PADMAN $tag."
