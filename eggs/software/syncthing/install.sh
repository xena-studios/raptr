#!/bin/bash
# Syncthing: downloads what Run chooses, Syncthing itself (from its GitHub
# releases, checked against GitHub's SHA-256) or its relay or discovery
# server (from Syncthing's apt repository, checked against its index). The
# configuration, keys, database and synced folders are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Syncthing has no build for this CPU ($(uname -m))." ;;
esac
version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
mode="${MODE:-syncthing}"

case "$mode" in
syncthing)
    bin=syncthing what=Syncthing
    tag=$(gh-release tag syncthing/syncthing "$version") ||
        fail "Set Version to latest, or to a release such as 2.1.7, then reinstall."
    if [ -x syncthing ] && [ "$(cat .syncthing-version 2>/dev/null)" = "$tag" ]; then
        echo "Syncthing $tag is already installed."
    else
        echo "Downloading Syncthing $tag."
        gh-release download syncthing/syncthing "$tag" "syncthing-linux-$arch-$tag.tar.gz" "$work/st.tar.gz"
        tar -xzf "$work/st.tar.gz" -C "$work" --strip-components=1 "syncthing-linux-$arch-$tag/syncthing"
        install -m 0755 "$work/syncthing" syncthing.new
        mv -f syncthing.new syncthing
        echo "$tag" > .syncthing-version
    fi
    ;;
relay | discovery)
    if [ "$mode" = relay ]; then pkg=syncthing-relaysrv bin=strelaysrv; else pkg=syncthing-discosrv bin=stdiscosrv; fi
    what="the Syncthing $mode server"
    # The apt repository lists the newest releases with their checksums.
    index=$(curl -fsSL --retry 3 "https://apt.syncthing.net/dists/syncthing/stable-v2/binary-$arch/Packages") ||
        fail "Syncthing's apt repository can't be reached right now. Reinstall to try again."
    entries=$(awk -v p="$pkg" '/^Package:/ { ok = ($2 == p) } ok && /^Version:/ { v = $2 } ok && /^Filename:/ { f = $2 } ok && /^SHA256:/ { print v, f, $2 }' <<<"$index" | sort -V)
    [ -n "$entries" ] || fail "Syncthing's apt repository has no $pkg for this CPU."
    if [ "$version" = latest ]; then
        read -r ver file sum < <(tail -n 1 <<<"$entries")
    else
        read -r ver file sum < <(awk -v v="${version#v}" '$1 == v' <<<"$entries") ||
            fail "The $mode server is only published for Syncthing's newest releases ($(awk '{print $1}' <<<"$entries" | paste -sd, - | sed 's/,/, /g')). Set Version to latest or one of those, then reinstall."
    fi
    tag="v$ver"
    if [ -x "$bin" ] && [ "$(cat ".$bin-version" 2>/dev/null)" = "$tag" ]; then
        echo "The Syncthing $mode server $tag is already installed."
    else
        echo "Downloading the Syncthing $mode server $tag."
        curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" -o "$work/pkg.deb" "https://apt.syncthing.net/$file" ||
            fail "The download failed. Reinstall to try again."
        [ "$(sha256sum "$work/pkg.deb" | cut -d' ' -f1)" = "$sum" ] ||
            fail "The download didn't match its checksum. Reinstall to try again."
        dpkg-deb -x "$work/pkg.deb" "$work/pkg"
        install -m 0755 "$work/pkg/usr/bin/$bin" "$bin.new"
        mv -f "$bin.new" "$bin"
        echo "$tag" > ".$bin-version"
    fi
    ;;
*) fail "Run must be syncthing, relay or discovery." ;;
esac
echo "Installed $what $tag."
