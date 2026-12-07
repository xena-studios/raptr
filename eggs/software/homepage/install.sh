#!/bin/bash
# Homepage: downloads the source of the chosen Homepage release from GitHub
# into the source folder; the server builds it at its next start, for the
# Node.js version it runs (Homepage publishes no ready-made build). The
# config folder (your services, bookmarks, widgets) is never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
tag=$(gh-release tag gethomepage/homepage "$version") ||
    fail "Set Version to latest, or to a release such as 2.8.0, then reinstall."
major=${tag#v}; major=${major%%.*}
# Homepage has its own login from 2.0 on, which this egg turns on.
[ "$major" -ge 2 ] || fail "This egg runs Homepage 2.0 and newer. Set Version to latest, or to a release such as 2.8.0, then reinstall."

if [ -f source/package.json ] && [ "$(cat source/.raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "Homepage $tag is already downloaded."
else
    echo "Downloading Homepage $tag."
    curl -fsSL --retry 3 -o "$work/homepage.tar.gz" "https://github.com/gethomepage/homepage/archive/refs/tags/$tag.tar.gz" ||
        fail "The download failed. Reinstall to try again."
    mkdir "$work/source"
    tar -xzf "$work/homepage.tar.gz" -C "$work/source" --strip-components=1
    [ -f "$work/source/pnpm-lock.yaml" ] || fail "Homepage $tag has no pnpm-lock.yaml, so this egg can't build it. Set Version to latest, then reinstall."
    echo "$tag" > "$work/source/.raptr-version"
    rm -rf source
    mv "$work/source" source
fi

mkdir -p config
# The key Homepage signs its login cookies with.
[ -s .auth-secret ] || head -c 32 /dev/urandom | base64 > .auth-secret
echo "Installed Homepage $tag. It is built when the server starts."
