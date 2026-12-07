#!/bin/bash
# SFTPGo: downloads SFTPGo from its GitHub releases, checked against
# GitHub's SHA-256. The users' files (data), the database, the host keys
# and sftpgo.json are never touched once there.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
# Downloads unpack in a folder in the server's (the install's /tmp is
# small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=x86_64 ;;
    aarch64) arch=arm64 ;;
    *) fail "SFTPGo has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
tag=$(gh-release tag drakkan/sftpgo "$version") ||
    fail "Set Version to latest, or to a release such as 2.7.6, then reinstall."

if [ -x sftpgo ] && [ -d templates ] && [ "$(cat .sftpgo-version 2>/dev/null)" = "$tag" ]; then
    echo "SFTPGo $tag is already installed."
else
    echo "Downloading SFTPGo $tag."
    gh-release download drakkan/sftpgo "$tag" "sftpgo_${tag}_linux_${arch}.tar.xz" "$work/sftpgo.tar.xz"
    mkdir "$work/new"
    tar -xJf "$work/sftpgo.tar.xz" -C "$work/new" sftpgo sftpgo.json templates static openapi
    # The web interface's files go with the binary: replace them together.
    for d in templates static openapi; do
        rm -rf "$d"
        mv "$work/new/$d" "$d"
    done
    install -m 0755 "$work/new/sftpgo" sftpgo.new
    mv -f sftpgo.new sftpgo
    [ -f sftpgo.json ] || mv "$work/new/sftpgo.json" sftpgo.json
    echo "$tag" > .sftpgo-version
fi
mkdir -p data
echo "Installed SFTPGo $tag."
