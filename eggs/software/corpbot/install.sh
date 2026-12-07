#!/bin/bash
# CorpBot: clones CorpBot from its Git repository, or pulls the newest
# code into an existing copy. CorpBot has no releases, so this is always
# its latest code. settings_dict.json and the bot's saved settings are
# kept; its Python packages are installed when the server starts.
set -euo pipefail
cd /mnt/server
repo=https://github.com/corpnewt/CorpBot.py

git config --global --add safe.directory /mnt/server
[ -d .git ] || git init -q
git fetch -q --depth 1 "$repo" HEAD
# Only CorpBot's own files are replaced; settings and the venv aren't part of it.
git -c advice.detachedHead=false checkout -q -f FETCH_HEAD
commit=$(git rev-parse --short HEAD)

if [ ! -f settings_dict.json ]; then
    echo '{"token": "", "prefix": "$"}' | jq . > settings_dict.json
    echo "Wrote settings_dict.json."
fi
echo "Installed CorpBot at commit $commit. Its Python packages are installed when it first starts."
