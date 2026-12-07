#!/bin/bash
# OpenTTD: downloads the chosen OpenTTD release and the OpenGFX graphics from
# OpenTTD's own servers and checks both against their published SHA-256.
# Saves, openttd.cfg, secrets.cfg, AIs and NewGRFs are never touched.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
cdn=https://cdn.openttd.org
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }
[ "$(uname -m)" = x86_64 ] || fail "OpenTTD's Linux server is only built for x86-64 (amd64) CPUs, and this node is $(uname -m)."

# resolve <category> <version or latest/testing>: the version, and the file's sha256 from its manifest.
resolve() {
    local cat=$1 want=$2 name
    if [ "$want" = latest ] || [ "$want" = testing ]; then
        name=$([ "$want" = latest ] && echo stable || echo testing)
        want=$(get "$cdn/$cat-releases/latest.yaml" | awk -v n="$name" '$1 == "-" && $2 == "version:" { v = $3 } $1 == "name:" && $2 == n && !done { print v; done = 1 }') ||
            fail "OpenTTD's download server can't be reached right now. Reinstall to try again."
        [ -n "$want" ] || fail "OpenTTD has no $name release of $cat right now."
    fi
    echo "$want"
}
sha() { # sha <manifest url> <file>
    get "$1" | awk -v f="$2" '$2 == "id:" && $3 == f { found = 1; next } found && $1 == "sha256sum:" && !done { print $2; done = 1 } $1 == "-" { found = 0 }'
}
fetch() { # fetch <url> <sha256> <dest>
    curl -fsSL --retry 3 -A "$ua" -o "$3.part" "$1"
    [ "$(sha256sum "$3.part" | cut -d' ' -f1)" = "$2" ] || { rm -f "$3.part"; fail "The download of ${1##*/} didn't match its published checksum. Reinstall to try again."; }
    mv -f "$3.part" "$3"
}

version=$(resolve openttd "${OPENTTD_VERSION:-latest}")
file="openttd-$version-linux-generic-amd64.tar.xz"
sum=$(sha "$cdn/openttd-releases/$version/manifest.yaml" "$file" || true)
[ -n "$sum" ] || fail "OpenTTD has no version $version for Linux. Set Version to latest, testing, or a release such as $(resolve openttd latest)."
gfx=$(resolve opengfx "${OPENGFX_VERSION:-latest}")
gfile="opengfx-$gfx-all.zip"
gsum=$(sha "$cdn/opengfx-releases/$gfx/manifest.yaml" "$gfile" || true)
[ -n "$gsum" ] || fail "OpenGFX has no version $gfx. Set OpenGFX version to latest, or a release such as $(resolve opengfx latest)."

build=/mnt/server/.raptr-build
rm -rf "$build"; mkdir -p "$build"
trap 'rm -rf "$build"' EXIT

if [ "$(cat .raptr-openttd 2>/dev/null)" = "$sum" ] && [ -x openttd ]; then
    echo "OpenTTD $version is already installed."
else
    echo "Downloading OpenTTD $version"
    fetch "$cdn/openttd-releases/$version/$file" "$sum" "$build/openttd.tar.xz"
    mkdir "$build/x"
    tar -xJf "$build/openttd.tar.xz" -C "$build/x" --strip-components=1
    cp -a "$build/x/." .
    echo "$sum" > .raptr-openttd
fi

mkdir -p baseset
if [ "$(cat baseset/.raptr-opengfx 2>/dev/null)" = "$gsum" ]; then
    echo "OpenGFX $gfx is already installed."
else
    echo "Downloading OpenGFX $gfx"
    fetch "$cdn/opengfx-releases/$gfx/$gfile" "$gsum" "$build/opengfx.zip"
    rm -f baseset/opengfx-*.tar
    unzip -qo "$build/opengfx.zip" -d baseset
    echo "$gsum" > baseset/.raptr-opengfx
fi

if [ ! -f openttd.cfg ]; then
    # Saves the game when the server stops, so the next start continues it.
    printf '[gui]\nautosave_on_exit = true\n\n[network]\nserver_port = 3979\n' > openttd.cfg
fi
# The passwords, which OpenTTD keeps apart from openttd.cfg.
[ -f secrets.cfg ] || printf '[network]\n' > secrets.cfg
echo "Installed OpenTTD $version with OpenGFX $gfx."
