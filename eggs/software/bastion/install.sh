#!/bin/bash
# Bastion: fetches a Bastion release from its Git repository. The bot is
# built when the server first starts. settings.yaml, .env and anything else
# that isn't part of Bastion's code are kept.
set -euo pipefail
cd /mnt/server
repo=https://github.com/TheBastionBot/Bastion

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag TheBastionBot/Bastion "$version") || exit 1

git config --global --add safe.directory /mnt/server
if [ "$(cat .bastion-version 2>/dev/null)" = "$tag" ] && [ -d .git ]; then
    echo "Bastion $tag is already here."
else
    echo "Fetching Bastion $tag."
    [ -d .git ] || git init -q
    git fetch -q --depth 1 "$repo" "refs/tags/$tag:refs/tags/$tag"
    # Only Bastion's own files are replaced; settings.yaml is not one of them.
    git -c advice.detachedHead=false checkout -q -f "$tag"
    grep -qx .bastion-version .git/info/exclude 2>/dev/null || echo .bastion-version >> .git/info/exclude
    echo "$tag" > .bastion-version
fi

if [ ! -f settings.yaml ]; then
    cp settings.example.yaml settings.yaml
    echo "Wrote settings.yaml: set the bot owners and presences there."
fi
echo "Installed Bastion $tag. It is built the first time it starts."
