#!/bin/bash
# Cloudflare Tunnel: downloads cloudflared from its GitHub releases,
# checked against GitHub's SHA-256. The tunnel itself is set up in
# Cloudflare's dashboard; its token is a server setting.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "cloudflared has no build for this CPU ($(uname -m))." ;;
esac

tag=$(gh-release tag cloudflare/cloudflared "${VERSION:-latest}") || fail "Set Version to latest, or to a release such as 2026.11.0, then reinstall."

if [ -x cloudflared ] && [ "$(cat .cloudflared-version 2>/dev/null)" = "$tag" ]; then
    echo "cloudflared $tag is already installed."
else
    echo "Downloading cloudflared $tag"
    gh-release download cloudflare/cloudflared "$tag" "cloudflared-linux-$arch" cloudflared.new
    chmod 0755 cloudflared.new
    mv -f cloudflared.new cloudflared
    echo "$tag" > .cloudflared-version
fi
echo "Installed cloudflared $tag."
