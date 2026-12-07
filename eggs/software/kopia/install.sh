#!/bin/bash
# Kopia: downloads Kopia from its GitHub releases, checked against GitHub's
# SHA-256. The repository (your backups), its settings and the server's
# certificate are never touched, and the binary is only replaced once the
# new one is complete.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=x64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Kopia has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag kopia/kopia "$version") || exit 1

if [ -x kopia ] && [ "$(cat .kopia-version 2>/dev/null)" = "$tag" ]; then
    echo "Kopia $tag is already installed."
else
    echo "Downloading Kopia $tag"
    gh-release download kopia/kopia "$tag" "kopia-${tag#v}-linux-$arch.tar.gz" "$work/kopia.tar.gz"
    tar -xzf "$work/kopia.tar.gz" -C "$work"
    bin=$(find "$work" -type f -name kopia | head -n 1)
    [ -n "$bin" ] || fail "Kopia's download didn't have the kopia program. Reinstall to try again."
    install -m 0755 "$bin" kopia.new
    mv -f kopia.new kopia
    echo "$tag" > .kopia-version
fi
mkdir -p repository config tls
# The server's TLS certificate, made once and kept: clients trust it by its
# fingerprint, which the server prints at every start.
if [ ! -f tls/server.key ] || [ ! -f tls/server.crt ]; then
    openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 3650 \
        -subj "/CN=kopia" -keyout tls/server.key -out tls/server.crt 2>/dev/null
    chmod 600 tls/server.key
    echo "Made the server's TLS certificate."
fi
echo "Installed Kopia $tag."
