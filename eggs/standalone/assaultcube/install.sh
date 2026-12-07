#!/bin/bash
# AssaultCube: downloads a release from GitHub and keeps what the server
# needs (the server, its config folder and the official maps). Config files
# are added only when they aren't there yet, so your edits are kept.
set -euo pipefail
cd /mnt/server

repo=assaultcube/AC
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(gh-release tag "$repo") || fail "GitHub can't be reached right now. Reinstall to try again."
else
    case "$want" in v*) ;; *) want="v$want" ;; esac
    tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
        fail "AssaultCube has no version $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" 2>/dev/null || echo v1.3.0.2)."
fi
asset=$(gh-release assets "$repo" "$tag" | awk '{print $1}' | grep -E '\.tar\.bz2$' | head -n1 || true)
[ -n "$asset" ] || fail "AssaultCube $tag has no Linux download."

if [ -x bin_unix/linux_64_server ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "AssaultCube $tag is already installed."
else
    mkdir -p "$build/x"
    echo "Downloading AssaultCube $tag"
    gh-release download "$repo" "$tag" "$asset" "$build/ac.tar.bz2" || fail "The download failed. Reinstall to try again."
    tar -xjf "$build/ac.tar.bz2" -C "$build/x" --wildcards './bin_unix/linux_64_server' './config/*' './packages/maps/*' ||
        fail "AssaultCube $tag has no Linux server in its download."
    rm -f "$build/ac.tar.bz2"
    # Config files are the server's own once they're there.
    (cd "$build/x" && find config -type f) | while read -r f; do
        if [ -e "$f" ]; then rm -f "$build/x/$f"; fi
    done
    cp -a "$build/x/." .
    chmod +x bin_unix/linux_64_server
    echo "$tag" > .raptr-version
fi

# The example command line file has a well-known server key; the key is
# the Server key variable instead.
if [ -f config/servercmdline.txt ]; then
    sed -i '/^-Y AAAAAAAAAAAAAAAA/d' config/servercmdline.txt
fi
mkdir -p demos logs
echo "Installed AssaultCube $tag."
