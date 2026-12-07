#!/bin/bash
# SearXNG: downloads its source (the newest commit, or the one chosen) into
# searxng/, replacing only that folder. Its Python packages are installed when
# the server starts, into .venv. settings.yml is made once, with a random
# secret key, and never touched again.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
repo=https://github.com/searxng/searxng
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work/src"
trap 'rm -rf "$work"' EXIT

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    commit=$(git ls-remote "$repo" refs/heads/master | cut -f1) || fail "GitHub can't be reached right now. Reinstall to try again."
    [ -n "$commit" ] || fail "SearXNG's master branch wasn't found."
else
    commit="$want"
fi

if [ -f searxng/searx/webapp.py ] && [ "$(cat searxng/.raptr-commit 2>/dev/null)" = "$commit" ]; then
    echo "SearXNG ${commit:0:9} is already installed."
else
    echo "Downloading SearXNG ${commit:0:9}."
    cd "$work/src"
    git init -q
    git fetch -q --depth 1 "$repo" "$commit" 2>/dev/null || fail "SearXNG has no commit $commit. Set Version to latest, or to a full commit hash from $repo/commits/master."
    git checkout -q FETCH_HEAD
    # The version SearXNG shows, as its own release script freezes it.
    v=$(git show -s --date='format:%Y.%m.%d' --format='%cd+%h' | sed 's/\.0/./g')
    printf 'VERSION_STRING = "%s"\nVERSION_TAG = "%s"\nDOCKER_TAG = "%s"\nGIT_URL = "%s"\nGIT_BRANCH = "master"\n' "$v" "$v" "${v/+/-}" "$repo" > searx/version_frozen.py
    mkdir -p "$work/new"
    cp -a searx requirements.txt requirements-server.txt LICENSE "$work/new/"
    echo "$commit" > "$work/new/.raptr-commit"
    echo "$v" > "$work/new/.raptr-version"
    cd /mnt/server
    rm -rf searxng.old
    [ ! -e searxng ] || mv searxng searxng.old
    mv "$work/new" searxng
    rm -rf searxng.old
fi

if [ ! -f settings.yml ]; then
    key=$(head -c 32 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')
    cat > settings.yml <<EOF
# SearXNG's settings: https://docs.searxng.org/admin/settings/
# Only what differs from SearXNG's defaults goes here. The port, limiter,
# image proxy, public instance and address come from the server's Startup
# settings.
use_default_settings: true

general:
  instance_name: "SearXNG"

server:
  secret_key: "$key"

search:
  # Add json to let apps such as Open WebUI search through this instance.
  formats:
    - html
EOF
    echo "Made settings.yml with a new secret key."
fi
echo "Installed SearXNG $(cat searxng/.raptr-version). Its Python packages are installed when the server starts."
