#!/bin/bash
# Soft Serve: downloads Soft Serve from its GitHub releases, checked
# against GitHub's SHA-256. Repositories, the database, keys and settings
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
    aarch64) arch=arm64 ;;
    *) fail "Soft Serve has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag charmbracelet/soft-serve "$version") || exit 1

if [ -x soft ] && [ "$(cat .soft-serve-version 2>/dev/null)" = "$tag" ]; then
    echo "Soft Serve $tag is already installed."
else
    echo "Downloading Soft Serve $tag"
    file="soft-serve_${tag#v}_Linux_${arch}.tar.gz"
    gh-release download charmbracelet/soft-serve "$tag" "$file" "$work/soft.tar.gz"
    tar -xzf "$work/soft.tar.gz" -C "$work"
    bin=$(find "$work" -type f -name soft | head -n 1)
    [ -n "$bin" ] || fail "Soft Serve's download didn't have the soft program. Reinstall to try again."
    install -m 0755 "$bin" soft.new
    mv -f soft.new soft
    echo "$tag" > .soft-serve-version
fi
mkdir -p data
echo "Installed Soft Serve $tag."
