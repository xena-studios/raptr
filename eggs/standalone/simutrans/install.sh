#!/bin/bash
# Simutrans. Its Linux release needs a desktop (SDL and a sound server), so
# this builds the headless server and its nettool admin tool from the
# release's source, with the game's data from the same source, then adds the
# pak64 graphics set from SourceForge, checked against its checksum. Your
# game (server<port>-network.sve), saves and other paksets are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
ua="raptr-installer (+https://raptr.dev)"
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT
rm -rf "$build" && mkdir -p "$build"

want=${VERSION:-latest}
if [ "$want" = latest ]; then
    # GitHub's latest release is the nightly build; the newest numbered
    # release is the newest folder on SourceForge (125-0-1 is 125.0.1).
    want=$(curl -fsSL --retry 3 -A "$ua" "https://sourceforge.net/projects/simutrans/rss?path=/simutrans" |
        grep -oE '<title><!\[CDATA\[/simutrans/[0-9]+(-[0-9]+)+/' | sed -n 1p | grep -oE '[0-9]+(-[0-9]+)+' | tr - .) || want=
    [ -n "$want" ] || fail "SourceForge can't be reached right now. Reinstall to try again."
fi
tag=$(gh-release tag simutrans/simutrans "$want") ||
    fail "Simutrans ${VERSION} doesn't exist. Check Version and reinstall."

if [ -x simutrans ] && [ -x nettool ] && [ "$(cat .raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "Simutrans $tag is already installed."
else
    echo "Downloading Simutrans $tag's source"
    mkdir -p "$build/src"
    curl -fsSL --retry 3 -A "$ua" "https://github.com/simutrans/simutrans/archive/refs/tags/$tag.tar.gz" |
        tar -xz -C "$build/src" --strip-components=1 || fail "The download from GitHub failed. Reinstall to try again."
    # The release's revision, which the server reports to players and the
    # server list (the source archive doesn't carry it).
    rev=$(curl -fsSL --retry 3 -A "$ua" "https://github.com/simutrans/simutrans/releases/tag/$tag" | grep -oE '\br[0-9]{4,6}\b' | sed -n 1p | tr -d r) || rev=
    echo "Installing the build tools"
    export DEBIAN_FRONTEND=noninteractive
    { apt-get update -q && apt-get install -y -q --no-install-recommends g++ cmake ninja-build pkg-config \
        zlib1g-dev libbz2-dev libpng-dev libzstd-dev libfreetype-dev; } >"$build/apt.log" 2>&1 ||
        { tail -n 5 "$build/apt.log"; fail "The build tools couldn't be installed. Reinstall to try again."; }
    echo "Building the Simutrans server (a few minutes)"
    mkdir -p "$build/b"
    (cd "$build/b" && cmake -G Ninja -D CMAKE_BUILD_TYPE=Release -D SIMUTRANS_BACKEND=none -D SIMUTRANS_USE_UPNP=OFF \
        -D SIMUTRANS_USE_FLUIDSYNTH_MIDI=OFF -D SIMUTRANS_USE_FONTCONFIG=OFF -D SIMUTRANS_USE_CCACHE=OFF \
        ${rev:+-D SIMUTRANS_USE_REVISION=$rev} "$build/src" &&
        cmake --build . --parallel "$(nproc)" --target simutrans nettool) >"$build/build.log" 2>&1 ||
        { tail -n 20 "$build/build.log"; fail "Simutrans didn't build. Reinstall to try again."; }
    [ -x "$build/b/simutrans/simutrans" ] && [ -x "$build/b/src/nettool/nettool" ] || fail "Simutrans' build made no server."
    # The game's own data (settings, translations, scripts, AI); config/ stays
    # as you changed it.
    d="$build/src/simutrans"
    for x in ai font music script text themes; do
        [ -d "$d/$x" ] || continue
        rm -rf "$x" && mv "$d/$x" "$x"
    done
    mkdir -p config
    (cd "$d/config" && find . -type f -print0) | while IFS= read -r -d '' f; do
        [ -e "config/$f" ] || { mkdir -p "config/$(dirname "$f")" && mv "$d/config/$f" "config/$f"; }
    done
    mv -f "$build/b/simutrans/simutrans" simutrans
    mv -f "$build/b/src/nettool/nettool" nettool
    echo "$tag" > .raptr-version
fi

# pak64, Simutrans' standard graphics set, from SourceForge.
rss=$(curl -fsSL --retry 3 -A "$ua" "https://sourceforge.net/projects/simutrans/rss?path=/pak64") ||
    fail "SourceForge can't be reached right now. Reinstall to try again."
item=$(tr -d '\r\n' <<<"$rss" | sed 's#</item>#&\n#g' | grep -E '<link>[^<]*/simupak64-[0-9-]+\.zip/download</link>' | sed -n 1p)
url=$(sed -nE 's#.*<link>([^<]*/simupak64-[0-9-]+\.zip/download)</link>.*#\1#p' <<<"$item")
md5=$(sed -nE 's#.*<media:hash algo="md5">([0-9a-f]{32})</media:hash>.*#\1#p' <<<"$item")
[ -n "$url" ] && [ -n "$md5" ] || fail "SourceForge's file list had no pak64. Reinstall to try again later."
pak=${url%/download}; pak=${pak##*/}
if [ -f pak/ground.Outside.pak ] && [ "$(cat .raptr-pak64 2>/dev/null)" = "$pak" ]; then
    echo "pak64 ($pak) is already installed."
else
    echo "Downloading pak64 ($pak)"
    curl -fsSL --retry 3 -A "$ua" -o "$build/pak.zip" "$url" || fail "The download from SourceForge failed. Reinstall to try again."
    [ "$(md5sum "$build/pak.zip" | cut -d' ' -f1)" = "$md5" ] || fail "The download didn't match SourceForge's checksum. Reinstall to try again."
    mkdir -p "$build/pak"
    unzip -q "$build/pak.zip" -d "$build/pak"
    p=$(find "$build/pak" -name ground.Outside.pak -printf '%h\n' | sed -n 1p)
    [ -n "$p" ] || fail "The pak64 download has no pakset in it."
    rm -rf pak && mv "$p" pak
    echo "$pak" > .raptr-pak64
fi
echo "Installed Simutrans $tag with pak64."
