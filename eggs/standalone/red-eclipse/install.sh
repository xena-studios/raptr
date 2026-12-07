#!/bin/bash
# Red Eclipse. Downloads a release from GitHub and keeps only what the
# server needs (the server, its config/ scripts and the maps), about 10 MB of
# the 950 MB release. home/ (servinit.cfg, your settings, bans) is never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

want=${VERSION:-latest}
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag redeclipse/base "$want") ||
    fail "Red Eclipse ${VERSION} doesn't exist. Check Version and reinstall."
version=${tag#v}

if [ -x bin/amd64/redeclipse_server_linux ] && [ "$(cat .raptr-version 2>/dev/null)" = "$version" ]; then
    echo "Red Eclipse $version is already installed."
else
    rm -rf "$build" && mkdir -p "$build"
    echo "Downloading Red Eclipse $version (about 950 MB, of which the server keeps 10 MB)"
    gh-release download redeclipse/base "$tag" "redeclipse_${version}_nix.tar.bz2" "$build/re.tar.bz2" ||
        fail "The download from GitHub failed. Reinstall to try again."
    tar -xjf "$build/re.tar.bz2" -C "$build" --wildcards \
        '*/bin/amd64/redeclipse_server_linux' '*/bin/amd64/libsteam_api.so' '*/config/*' '*/data/maps/*' '*/doc/examples/servinit.cfg' ||
        fail "Red Eclipse's download has no Linux server in it."
    rel=$(find "$build" -mindepth 1 -maxdepth 1 -type d -name 'redeclipse*' | sed -n 1p)
    mkdir -p bin data
    rm -rf bin/amd64 config data/maps
    mv "$rel/bin/amd64" bin/amd64
    mv "$rel/config" config
    mv "$rel/data/maps" data/maps
    chmod +x bin/amd64/redeclipse_server_linux
    mkdir -p home
    [ -f home/servinit.cfg ] || mv "$rel/doc/examples/servinit.cfg" home/servinit.cfg
    echo "$version" > .raptr-version
fi
# The settings the server's variables set, as lines Raptr rewrites at each
# start (the example servinit.cfg has them commented out).
mkdir -p home
touch home/servinit.cfg
for k in sv_serverdesc sv_serverclients serverpass adminpass; do
    grep -q "^$k " home/servinit.cfg || echo "$k \"\"" >> home/servinit.cfg
done
echo "Installed Red Eclipse $version."
