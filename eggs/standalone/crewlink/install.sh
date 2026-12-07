#!/bin/bash
# CrewLink. Clones the voice relay server for CrewLink or BetterCrewLink
# from GitHub (or updates it), installs its packages and builds it. Files
# the repository doesn't track (certificates, config/peerConfig.yml) are
# never touched.
set -euo pipefail
export npm_config_update_notifier=false
cd /mnt/server
fail() { echo "$1"; exit 1; }
case "${SERVER_SOFTWARE:-bettercrewlink}" in
bettercrewlink) repo=https://github.com/OhMyGuus/BetterCrewlink-server.git name=BetterCrewLink ;;
crewlink) repo=https://github.com/ottomated/crewlink-server.git name=CrewLink ;;
*) fail "Server must be bettercrewlink or crewlink." ;;
esac
git() { command git -c safe.directory=/mnt/server -c advice.detachedHead=false "$@"; }
ref="${BRANCH:-HEAD}"

if [ -d .git ]; then
    echo "Updating the $name server"
    git remote set-url origin "$repo"
    git fetch -q --depth 1 origin "$ref" || fail "GitHub has no branch $ref for the $name server, or can't be reached right now."
    git reset -q --hard FETCH_HEAD
elif [ -n "$(ls -A)" ]; then
    fail "The folder already has files and isn't a Git repository, so nothing was cloned. Empty it, then reinstall."
else
    echo "Downloading the $name server"
    git init -q .
    git remote add origin "$repo"
    git fetch -q --depth 1 origin "$ref" || fail "GitHub has no branch $ref for the $name server, or can't be reached right now."
    git reset -q --hard FETCH_HEAD
fi

echo "Installing packages and building"
rm -rf dist node_modules
npm install --no-fund --no-audit --loglevel=error
npx --no-install tsc
[ -f dist/index.js ] || fail "The build made no dist/index.js."
echo "Installed the $name server ($(git rev-parse --short HEAD))."
