#!/bin/bash
# Headscale: downloads the release for the chosen version from GitHub
# (checked against GitHub's checksum) and writes a first config.yaml from
# that release's example. config.yaml, the policy and the data folder (the
# database and the server's keys) are never touched; only the program is
# replaced, once the new one has arrived.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }
case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Headscale has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag juanfont/headscale "$tag") || fail "Headscale has no version $want. Set Version to latest, or to a release such as 0.29.7, then reinstall."
version="${tag#v}"

if [ -x headscale ] && ./headscale version 2>/dev/null | grep -q "version v$version$"; then
    echo "Headscale $version is already installed."
else
    echo "Downloading Headscale $version"
    gh-release download juanfont/headscale "$tag" "headscale_${version}_linux_$arch" "$work/headscale" || fail "Headscale $version has no download for this CPU."
    chmod +x "$work/headscale"
    mv -f "$work/headscale" headscale
fi

mkdir -p data
# A first configuration from Headscale's own example for this version:
# files in data/, the port Raptr gives it, metrics and the API on the
# loopback only, and no update checks (the startup sets that and the
# public address from the server's settings).
if [ ! -f config.yaml ]; then
    curl -fsSL -o "$work/config.yaml" "https://raw.githubusercontent.com/juanfont/headscale/$tag/config-example.yaml" ||
        fail "Headscale's example configuration couldn't be downloaded. Reinstall to try again."
    sed -e 's|/var/lib/headscale/|/home/container/data/|g' \
        -e 's|/var/run/headscale/headscale.sock|/home/container/data/headscale.sock|' \
        -e 's|^listen_addr: .*|listen_addr: 0.0.0.0:8080|' \
        -e 's|^disable_check_updates: .*|disable_check_updates: true|' \
        "$work/config.yaml" > config.yaml.new
    grep -q '^listen_addr: 0.0.0.0:8080$' config.yaml.new && grep -q '^unix_socket: /home/container/data/headscale.sock' config.yaml.new &&
        ! grep -q /var/lib/headscale config.yaml.new ||
        fail "Headscale's example configuration has changed shape, so config.yaml couldn't be written. Report this to Raptr."
    mv config.yaml.new config.yaml
    echo "Wrote a first config.yaml."
fi
echo "Installed Headscale $version."
