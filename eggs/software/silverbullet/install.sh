#!/bin/bash
# SilverBullet: downloads the server release for the chosen version from
# GitHub (checked against GitHub's checksum). The data folder (your spaces,
# accounts and settings) is never touched; only the program is replaced,
# once the new one has arrived. The admin account is made at the first
# start.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }
case "$(uname -m)" in
    x86_64) arch=x86_64 ;;
    aarch64) arch=aarch64 ;;
    *) fail "SilverBullet has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
tag=$(gh-release tag silverbulletmd/silverbullet "${want#v}") || fail "SilverBullet has no version $want. Set Version to latest, or to a release such as 2.12.1, then reinstall."
version="${tag#v}"

if [ -x silverbullet ] && ./silverbullet version 2>/dev/null | grep -q "^$version-"; then
    echo "SilverBullet $version is already installed."
else
    echo "Downloading SilverBullet $version"
    gh-release download silverbulletmd/silverbullet "$tag" "silverbullet-server-linux-$arch.zip" "$work/sb.zip" ||
        fail "SilverBullet $version has no server download for this CPU (versions before 2.0 had none)."
    unzip -q -o "$work/sb.zip" -d "$work/x"
    [ -f "$work/x/silverbullet" ] || fail "The download isn't SilverBullet. Reinstall to try again."
    chmod +x "$work/x/silverbullet"
    mv -f "$work/x/silverbullet" silverbullet
fi
mkdir -p data
echo "Installed SilverBullet $version."
