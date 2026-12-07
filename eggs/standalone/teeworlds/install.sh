#!/bin/bash
# Teeworlds. Downloads the chosen Teeworlds release for Linux from its
# GitHub releases and installs its server. autoexec.cfg (your settings) and
# your own maps in maps/ are never touched; the game's data is replaced
# only once the new download has arrived whole.
set -euo pipefail
cd /mnt/server
repo=teeworlds/teeworlds
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

tag=$(gh-release tag "$repo" "${VERSION:-latest}" 2>/dev/null) ||
    fail "Teeworlds has no release ${VERSION:-latest}. Set Version to latest, or to a release such as 0.7.5."
asset="teeworlds-$tag-linux_x86_64.tar.gz"

if [ -x teeworlds_srv ] && [ -d data ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "Teeworlds $tag is already installed."
else
    grep -q "^$asset " <<<"$(gh-release assets "$repo" "$tag")" || fail "Teeworlds $tag has no Linux download. Choose another version."
    rm -rf "$build" && mkdir -p "$build"
    echo "Downloading Teeworlds $tag"
    gh-release download "$repo" "$tag" "$asset" "$build/tw.tar.gz" || fail "The download failed. Reinstall to try again."
    tar -xzf "$build/tw.tar.gz" -C "$build" || fail "The download was damaged. Reinstall to try again."
    new="$build/teeworlds-$tag-linux_x86_64"
    [ -x "$new/teeworlds_srv" ] || fail "Teeworlds $tag's download has no server in it. Choose another version."
    rm -rf data && mv "$new/data" data
    mv -f "$new/teeworlds_srv" teeworlds_srv
    cp -f "$new/license.txt" license.txt 2>/dev/null || true
    rm -f teeworlds
    echo "$tag" > .raptr-version
fi

# Read the server folder first, so maps/ and autoexec.cfg here win over the
# game's own data.
printf 'add_path $CURRENTDIR\nadd_path $DATADIR\n' > storage.cfg
mkdir -p maps
if [ ! -f autoexec.cfg ]; then
    cat > autoexec.cfg <<'CFG'
# Teeworlds server settings. The lines for the name, port, passwords,
# players, map and game type are set from the server's variables at start.
sv_name "A Teeworlds server"
sv_motd ""
sv_port 8303
sv_register 1
sv_max_clients 12
password ""
sv_rcon_password ""
sv_map "dm1"
sv_gametype "dm"
CFG
fi
echo "Installed Teeworlds $tag."
