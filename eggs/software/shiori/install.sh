#!/bin/bash
# Shiori: downloads Shiori from its GitHub releases, checked against
# GitHub's SHA-256, and makes the key that signs logins. The bookmarks
# (the data folder) are never touched, and the binary is only replaced
# once the new one is complete.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=x86_64 ;;
    aarch64) arch=aarch64 ;;
    *) fail "Shiori has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag go-shiori/shiori "$version") || exit 1

if [ -x shiori ] && [ "$(cat .shiori-version 2>/dev/null)" = "$tag" ]; then
    echo "Shiori $tag is already installed."
else
    echo "Downloading Shiori $tag"
    gh-release download go-shiori/shiori "$tag" "shiori_Linux_${arch}_${tag#v}.tar.gz" "$work/shiori.tar.gz"
    tar -xzf "$work/shiori.tar.gz" -C "$work" shiori
    install -m 0755 "$work/shiori" shiori.new
    mv -f shiori.new shiori
    echo "$tag" > .shiori-version
fi

mkdir -p data
# The key that signs logins, made once: a new one would sign everyone out.
if [ ! -s data/.secret-key ]; then
    (umask 077; openssl rand -hex 32 > data/.secret-key)
fi
echo "Installed Shiori $tag."
