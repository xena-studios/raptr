#!/bin/bash
# Meilisearch: downloads the meilisearch binary from its GitHub releases,
# checked against the release's SHA-256. The database (data.ms), dumps and
# config.toml are never touched.
set -euo pipefail
cd /mnt/server

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=aarch64 ;;
    *) echo "Meilisearch has no build for this CPU ($(uname -m))."; exit 1 ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag meilisearch/meilisearch "$version") || exit 1
asset="meilisearch-linux-${arch}"

if [ -x meilisearch ] && [ "$(cat .meilisearch-version 2>/dev/null)" = "$tag" ]; then
    echo "Meilisearch $tag is already installed."
else
    echo "Downloading Meilisearch $tag."
    gh-release download meilisearch/meilisearch "$tag" "$asset" meilisearch.new
    chmod 0755 meilisearch.new
    mv -f meilisearch.new meilisearch
    echo "$tag" > .meilisearch-version
fi
mkdir -p dumps snapshots
echo "Installed Meilisearch $tag."
