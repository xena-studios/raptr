#!/bin/bash
# Healthchecks: downloads the chosen Healthchecks release's source from
# GitHub into app/, and makes the server's own secret key once. Its Python
# packages are installed when the server starts, for the Python version it
# runs. The database (data/) and the secret key are never touched; app/ is
# only replaced once the new one is unpacked.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag healthchecks/healthchecks "$want") || fail "Set Version to latest, or to a release such as 5.0.3, then reinstall."

if [ -f app/manage.py ] && [ "$(cat .healthchecks-version 2>/dev/null)" = "$tag" ]; then
    echo "Healthchecks $tag is already installed."
else
    echo "Downloading Healthchecks $tag"
    curl -fsSL --retry 3 -o "$work/hc.tar.gz" "https://github.com/healthchecks/healthchecks/archive/refs/tags/$tag.tar.gz" ||
        fail "The download failed. Reinstall to try again."
    mkdir "$work/new"
    tar -xzf "$work/hc.tar.gz" -C "$work/new" --strip-components=1
    [ -f "$work/new/manage.py" ] && [ -f "$work/new/requirements.txt" ] || fail "The download isn't Healthchecks' source. Reinstall to try again."
    rm -rf "$work/new/.github" "$work/new/docker" "$work/new/stuff" "$work/new/hc/local_settings.py"
    rm -rf app.old
    [ ! -d app ] || mv app app.old
    mv "$work/new" app
    rm -rf app.old
    echo "$tag" > .healthchecks-version
fi

mkdir -p data
# Django's secret key (it signs sessions and links), made here once.
if [ ! -s .secret-key ]; then
    head -c 48 /dev/urandom | base64 | tr -d '\n' > .secret-key
    chmod 600 .secret-key
fi
echo "Installed Healthchecks $tag (its Python packages are installed when the server starts)."
