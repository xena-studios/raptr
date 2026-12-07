#!/bin/bash
# SuperTuxKart. Downloads SuperTuxKart's official Linux release for the
# node's CPU from GitHub, checked against GitHub's checksum. The server's
# settings (the server config file) and add-ons are never touched.
set -euo pipefail
cd /mnt/server
repo=supertuxkart/stk-code
case "$(uname -m)" in
x86_64) arch=x86_64 ;;
aarch64) arch=arm64 ;;
*) echo "SuperTuxKart has no Linux build for $(uname -m)."; exit 1 ;;
esac

tag=$(gh-release tag "$repo" "${VERSION:-latest}") ||
    { echo "SuperTuxKart has no release ${VERSION}. Set Version to latest, or to a release such as 1.5."; exit 1; }
asset="SuperTuxKart-$tag-linux-$arch.tar.gz"
sum=$(gh-release assets "$repo" "$tag" | awk -v a="$asset" '$1 == a { print $2 }')
[ -n "$sum" ] || { echo "SuperTuxKart $tag has no Linux download for $arch."; exit 1; }

if [ "$(cat .raptr-stk 2>/dev/null)" = "$sum" ] && [ -x bin/supertuxkart ]; then
    echo "SuperTuxKart $tag is already installed."
    exit 0
fi

build=/mnt/server/.raptr-build
rm -rf "$build"
mkdir -p "$build"
trap 'rm -rf "$build"' EXIT
echo "Downloading SuperTuxKart $tag ($arch, about 700 MB)"
gh-release download "$repo" "$tag" "$asset" "$build/stk.tar.gz"
echo "Unpacking"
tar -xzf "$build/stk.tar.gz" -C "$build"
rm -f "$build/stk.tar.gz"
new="$build/SuperTuxKart-$tag-linux-$arch"
[ -x "$new/bin/supertuxkart" ] || { echo "The download has no bin/supertuxkart in it."; exit 1; }
# The game's own folders are replaced whole; everything else stays.
for d in bin lib data; do
    rm -rf "$d"
    mv "$new/$d" "$d"
done
cp -f "$new/run_game.sh" run_game.sh
chmod +x run_game.sh bin/supertuxkart
echo "$sum" > .raptr-stk
echo "Installed SuperTuxKart $tag."
