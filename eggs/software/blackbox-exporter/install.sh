#!/bin/bash
# Blackbox exporter: downloads the release for the chosen version from
# GitHub (checked against GitHub's checksum) and writes a first
# blackbox.yml from the release's own. blackbox.yml is never touched; only
# the program is replaced, once the new one has arrived.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }
case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "The Blackbox exporter has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag prometheus/blackbox_exporter "$tag") || fail "The Blackbox exporter has no version $want. Set Version to latest, or to a release such as 0.29.1, then reinstall."
version="${tag#v}"

if [ -x blackbox_exporter ] && ./blackbox_exporter --version 2>&1 | grep -q "version $version "; then
    echo "Blackbox exporter $version is already installed."
else
    echo "Downloading Blackbox exporter $version"
    gh-release download prometheus/blackbox_exporter "$tag" "blackbox_exporter-$version.linux-$arch.tar.gz" "$work/bb.tar.gz"
    tar -xzf "$work/bb.tar.gz" -C "$work" --strip-components=1
    [ -x "$work/blackbox_exporter" ] || fail "The download isn't the Blackbox exporter. Reinstall to try again."
    [ -f blackbox.yml ] || cp "$work/blackbox.yml" blackbox.yml
    mv -f "$work/blackbox_exporter" blackbox_exporter
fi
echo "Installed Blackbox exporter $version."
