#!/bin/bash
# PairDrop: downloads the release's source from GitHub (PairDrop runs
# from its source; its few packages are installed at the first start).
# rtc_config.json, your STUN/TURN settings, is never touched, and the app
# is only replaced once the new one is complete.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag schlagmichdoch/PairDrop "$version") || exit 1

if [ -f app/server/index.js ] && [ "$(cat .pairdrop-version 2>/dev/null)" = "$tag" ]; then
    echo "PairDrop $tag is already installed."
else
    echo "Downloading PairDrop $tag"
    # A release's source has no published checksum; Git checks the tag's
    # objects as it clones.
    git -c advice.detachedHead=false clone -q --depth 1 --branch "$tag" https://github.com/schlagmichdoch/PairDrop.git "$work/app" ||
        fail "PairDrop's source couldn't be downloaded. Reinstall to try again."
    rm -rf "$work/app/.git"
    [ -f "$work/app/server/index.js" ] || fail "PairDrop's source didn't have the server in it. Reinstall to try again."
    rm -rf app.old
    [ ! -d app ] || mv app app.old
    mv "$work/app" app
    rm -rf app.old
    echo "$tag" > .pairdrop-version
fi
echo "Installed PairDrop $tag."
