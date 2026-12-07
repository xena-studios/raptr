#!/bin/bash
# HedgeDoc: downloads the release for the chosen version from GitHub
# (checked against GitHub's checksum) into hedgedoc/, replaced only once the
# new one is complete. Its dependencies are installed when the server
# starts, for the Node.js version it runs. Notes and accounts (data/),
# uploads, config.json and the session secret are never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
rm -rf .raptr-new
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
want="${want#v}"
tag=$(gh-release tag hedgedoc/hedgedoc "$want") || fail "HedgeDoc has no version $want. Set Version to latest, or to a release such as 1.12.0, then reinstall."
version="$tag"

if [ -f hedgedoc/package.json ] && [ "$(jq -r .version hedgedoc/package.json)" = "$version" ]; then
    echo "HedgeDoc $version is already installed."
else
    echo "Downloading HedgeDoc $version"
    gh-release download hedgedoc/hedgedoc "$tag" "hedgedoc-$version.tar.gz" "$work/hedgedoc.tar.gz"
    mkdir .raptr-new
    tar -xzf "$work/hedgedoc.tar.gz" -C .raptr-new --strip-components=1
    [ -f .raptr-new/app.js ] && [ -d .raptr-new/public/build ] || { rm -rf .raptr-new; fail "HedgeDoc's release didn't have the app where it should. Report this to Raptr."; }
    rm -rf hedgedoc
    mv .raptr-new hedgedoc
fi
mkdir -p data uploads
# Your own settings go here (HedgeDoc's config.json format); the egg's
# variables take precedence.
[ -f config.json ] || echo '{"production": {}}' > config.json
# The secret that signs sign-in cookies: random, made once.
if [ ! -s .session-secret ]; then
    (umask 077; head -c 48 /dev/urandom | base64 | tr -d '\n' > .session-secret)
fi
echo "Installed HedgeDoc $version."
