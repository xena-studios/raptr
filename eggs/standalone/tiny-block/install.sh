#!/bin/bash
# Tiny Block: downloads the chosen release of the headless server from its
# GitHub releases and checks it against GitHub's SHA-256. Worlds (in
# .local/share/godot) are never touched.
set -euo pipefail
cd /mnt/server

repo=hardtab/tinyblock-server
asset=tinyblock-server-linux-x86_64.tar.gz
fail() { echo "$1"; exit 1; }
[ "$(uname -m)" = x86_64 ] || fail "Tiny Block's server is only built for x86-64 (amd64) CPUs, and this node is $(uname -m)."

want="${VERSION:-latest}"
tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
    fail "Tiny Block has no release $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" latest 2>/dev/null || echo v0.2.32)."
sum=$(gh-release assets "$repo" "$tag" | awk -v a="$asset" '$1 == a { print $2 }')
[ -n "$sum" ] || fail "Tiny Block's release $tag has no Linux server."

if [ "$(cat .raptr-tinyblock 2>/dev/null)" = "$tag $sum" ] && [ -x tinyblock-server.x86_64 ]; then
    echo "Tiny Block $tag is already installed."
    exit 0
fi
build=/mnt/server/.raptr-build
rm -rf "$build"; mkdir -p "$build/x"
trap 'rm -rf "$build"' EXIT
echo "Downloading Tiny Block $tag"
gh-release download "$repo" "$tag" "$asset" "$build/server.tar.gz" || fail "The download of Tiny Block failed. Reinstall to try again."
tar -xzf "$build/server.tar.gz" -C "$build/x" --strip-components=1
chmod +x "$build/x/tinyblock-server.x86_64"
cp -a "$build/x/." .
echo "$tag $sum" > .raptr-tinyblock
echo "Installed Tiny Block $tag."
