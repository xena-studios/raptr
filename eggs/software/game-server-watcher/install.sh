#!/bin/bash
# Game Server Watcher: clones it from its Git repository, or pulls the
# newest code into an existing copy. It has no releases, so this is always
# its latest code. It's built when the server starts. The data folder (the
# watched servers and the bots' messages) is kept.
set -euo pipefail
cd /mnt/server
repo=https://github.com/a-sync/game-server-watcher

git config --global --add safe.directory /mnt/server
[ -d .git ] || git init -q
git fetch -q --depth 1 "$repo" HEAD
# Only the app's own files are replaced; data/ holds nothing it tracks.
git -c advice.detachedHead=false checkout -q -f FETCH_HEAD
mkdir -p data
echo "Installed Game Server Watcher at commit $(git rev-parse --short HEAD). It is built the first time it starts."
