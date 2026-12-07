#!/bin/bash
# Modmail: downloads the chosen release's source from GitHub. .env,
# installed plugins and everything else of the owner's are kept; its
# Python dependencies are installed when the server starts, for the Python
# it runs on. Its settings and threads live in the owner's MongoDB.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag modmail-dev/Modmail "$tag") || fail "There's no Modmail release $want. Set Version to latest, or to a release such as 4.2.1, then reinstall."
version="${tag#v}"

if [ -f bot.py ] && [ "$(cat .raptr-modmail 2>/dev/null)" = "$tag" ]; then
    echo "Modmail $version is already installed."
else
    echo "Downloading Modmail $version"
    curl -fsSL -o "$work/modmail.tar.gz" "https://github.com/modmail-dev/Modmail/archive/refs/tags/$tag.tar.gz" || fail "Modmail $version couldn't be downloaded. Reinstall to try again."
    mkdir "$work/new"
    tar -xzf "$work/modmail.tar.gz" -C "$work/new" --strip-components=1
    [ -f "$work/new/bot.py" ] && [ -f "$work/new/requirements.txt" ] || fail "The Modmail $version download isn't a Modmail release."
    rm -rf "$work/new/.github" "$work/new/Dockerfile" "$work/new/docker-compose.yml" "$work/new/.dockerignore" "$work/new/app.json" "$work/new/Procfile"
    # The program: files from the last release that this one dropped go,
    # the rest are replaced. Plugins the owner installed stay; the plugin
    # registry comes from the release.
    if [ -f .raptr-files ]; then
        while IFS= read -r e; do
            if [ -n "$e" ] && [ "$e" != plugins ] && [ ! -e "$work/new/$e" ]; then rm -rf -- "./$e"; fi
        done < .raptr-files
    fi
    find "$work/new" -mindepth 1 -maxdepth 1 ! -name plugins -printf '%f\n' > "$work/files"
    while IFS= read -r e; do
        rm -rf -- "./$e"
        mv "$work/new/$e" "./$e"
    done < "$work/files"
    echo plugins >> "$work/files"
    mkdir -p plugins
    cp -Rn "$work/new/plugins/." plugins/
    cp -f "$work/new/plugins/registry.json" plugins/
    mv -f "$work/files" .raptr-files
    echo "$tag" > .raptr-modmail
fi
echo "Installed Modmail $version."
