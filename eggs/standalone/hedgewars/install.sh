#!/bin/bash
# Hedgewars. Installs Hedgewars' lobby server (hedgewars-server) from Debian
# 13's hedgewars package (Hedgewars publishes only its source), checked
# against Debian's signed package list, for this node's CPU. Only the
# server is kept, not the game.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
rm -rf "$build" && mkdir -p "$build/root"
trap 'rm -rf "$build"' EXIT

# Debian 13's packages, checked against Debian's signed package list.
debian_index() { # <cpu>: Debian's list of packages for that CPU (amd64, arm64)
    local f="main/binary-$1/Packages.xz" sum
    curl -fsSL --retry 3 -o "$build/InRelease" https://deb.debian.org/debian/dists/trixie/InRelease ||
        fail "Debian's archive can't be reached right now. Reinstall to try again."
    gpgv --keyring /usr/share/keyrings/debian-archive-keyring.gpg --output "$build/Release" "$build/InRelease" 2>/dev/null ||
        fail "Debian's package list isn't signed by Debian. Reinstall to try again."
    sum=$(awk -v f="$f" 'length($1) == 64 && $3 == f { print $1 }' "$build/Release")
    curl -fsSL --retry 3 -o "$build/Packages.xz" "https://deb.debian.org/debian/dists/trixie/$f" ||
        fail "Debian's archive can't be reached right now. Reinstall to try again."
    [ -n "$sum" ] && [ "$(sha256sum "$build/Packages.xz" | cut -d' ' -f1)" = "$sum" ] ||
        fail "Debian's package list didn't match its checksum. Reinstall to try again."
    xz -d "$build/Packages.xz"
}
debian_version() { # <package>: its version in the list
    awk -v p="$1" '/^Package: / { n = $2 } n == p && /^Version: / { print $2; exit }' "$build/Packages"
}
debian_unpack() { # <package>...: downloads each, checks it, and unpacks it into $build/root
    local p file sum
    for p in "$@"; do
        read -r file sum < <(awk -v p="$p" '/^Package: / { n = $2 } n == p && /^Filename: / { f = $2 } n == p && /^SHA256: / { s = $2 }
            /^$/ { if (n == p && f != "") { print f, s; exit } n = "" }' "$build/Packages") || true
        [ -n "${file:-}" ] || fail "Debian has no package $p for this CPU."
        curl -fsSL --retry 3 -o "$build/$p.deb" "https://deb.debian.org/debian/$file" ||
            fail "The download of $p from Debian failed. Reinstall to try again."
        [ "$(sha256sum "$build/$p.deb" | cut -d' ' -f1)" = "$sum" ] || fail "$p from Debian didn't match its checksum. Reinstall to try again."
        dpkg-deb -x "$build/$p.deb" "$build/root"
    done
}

cpu=$(dpkg --print-architecture)
debian_index "$cpu"
version="$(debian_version hedgewars) $(debian_version libnuma1)"
v=${version%%-*}
if [ -x hedgewars-server ] && [ "$(cat .raptr-version 2>/dev/null)" = "$version" ]; then
    echo "The Hedgewars $v server is already installed."
else
    echo "Downloading Hedgewars $v from Debian"
    debian_unpack hedgewars libnuma1
    r="$build/root"
    mkdir -p lib
    cp -a "$r"/usr/lib/*-linux-gnu/libnuma.so.1* lib/
    mv -f "$r/usr/lib/hedgewars/bin/hedgewars-server" hedgewars-server
    echo "$version" > .raptr-version
fi
echo "Installed the Hedgewars $v server."
