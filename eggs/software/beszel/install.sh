#!/bin/bash
# Beszel: downloads the Beszel hub from its GitHub releases, checked
# against GitHub's SHA-256. The data folder (beszel_data: users, systems,
# history) is never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Beszel has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag henrygd/beszel "$want") || fail "Set Version to latest, or to a release such as 0.21.2, then reinstall."

if [ -x beszel ] && [ "$(cat .beszel-version 2>/dev/null)" = "$tag" ]; then
    echo "Beszel $tag is already installed."
else
    echo "Downloading Beszel $tag"
    gh-release download henrygd/beszel "$tag" "beszel_linux_${arch}.tar.gz" "$work/beszel.tar.gz"
    tar -xzf "$work/beszel.tar.gz" -C "$work" beszel
    install -m 0755 "$work/beszel" beszel.new
    mv -f beszel.new beszel
    echo "$tag" > .beszel-version
fi
mkdir -p beszel_data
echo "Installed Beszel $tag."
