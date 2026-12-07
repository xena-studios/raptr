#!/bin/bash
# Strapi: clones your project's Git repository, if one is set, or checks
# the Strapi version a new project is made with on the first start. Files
# already in the server's folder (your project, its database and uploads)
# are never deleted or overwritten.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

if [ -n "${GIT_ADDRESS:-}" ]; then
    url="${GIT_ADDRESS}"
    case "$url" in *.git) ;; *) url="$url.git" ;; esac
    if [ -n "${GIT_USERNAME:-}" ] && [ -n "${GIT_TOKEN:-}" ]; then
        url="https://${GIT_USERNAME}:${GIT_TOKEN}@${url#https://}"
    fi
    if [ -d .git ]; then
        echo "The repository is already here: pulling the latest changes."
        git pull --ff-only
    elif [ -f package.json ]; then
        echo "The folder already has a project that isn't a Git repository, so nothing was cloned."
    else
        git clone --depth 1 ${GIT_BRANCH:+--branch "$GIT_BRANCH"} "$url" .raptr-clone
        (shopt -s dotglob; mv .raptr-clone/* .)
        rmdir .raptr-clone
    fi
    echo "Installed. Strapi's packages are installed and its admin panel built on the first start."
    exit 0
fi

if [ -f package.json ]; then
    echo "The project is already here. Strapi's packages and admin panel are updated at start when they change."
    exit 0
fi
version="${STRAPI_VERSION:-latest}"
code=$(curl -sS --retry 3 -A "raptr-installer (+https://raptr.dev)" -o /dev/null -w '%{http_code}' "https://registry.npmjs.org/create-strapi/$version") ||
    fail "npm's registry can't be reached right now. Reinstall to try again."
[ "$code" = 200 ] || fail "Strapi has no version $version. Set Version to latest, or to a release such as 5.62.0, then reinstall."
echo "Installed. A new Strapi $version project is made on the first start."
