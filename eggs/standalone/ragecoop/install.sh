#!/bin/bash
# RageCOOP: downloads the chosen release of the RageCOOP server from its
# GitHub releases. Settings.xml, resources and logs are never touched.
set -euo pipefail
cd /mnt/server

repo=RAGECOOP/RAGECOOP-V
asset=RageCoop.Server-linux-x64.zip
fail() { echo "$1"; exit 1; }
[ "$(uname -m)" = x86_64 ] || fail "RageCOOP's Linux server is only built for x86-64 (amd64) CPUs, and this node is $(uname -m)."

want="${VERSION:-latest}"
tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
    fail "RageCOOP has no release $want. Set Version to latest, or to a release such as 1.5.4.7."
line=$(gh-release assets "$repo" "$tag" | awk -v a="$asset" '$1 == a') || true
[ -n "$line" ] || fail "RageCOOP's release $tag has no Linux server."

if [ "$(cat .raptr-ragecoop 2>/dev/null)" = "$tag" ] && [ -x RageCoop.Server ]; then
    echo "RageCOOP $tag is already installed."
    exit 0
fi
build=/mnt/server/.raptr-build
rm -rf "$build"; mkdir -p "$build/x"
trap 'rm -rf "$build"' EXIT
echo "Downloading RageCOOP $tag"
# GitHub shows no checksum for these older files; gh-release checks one when it does.
gh-release download "$repo" "$tag" "$asset" "$build/server.zip" || fail "The download of RageCOOP failed. Reinstall to try again."
unzip -tq "$build/server.zip" >/dev/null || fail "The download of RageCOOP is damaged. Reinstall to try again."
unzip -q "$build/server.zip" -d "$build/x"
[ -f "$build/x/RageCoop.Server" ] || fail "RageCOOP's download has no server in it."
chmod +x "$build/x/RageCoop.Server"
cp -a "$build/x/." .
echo "$tag" > .raptr-ragecoop
echo "Installed RageCOOP $tag."
