#!/bin/bash
# Red-DiscordBot: checks the chosen version on PyPI. Red itself is installed
# when the server starts, into its own Python environment (.venv), for the
# Python version it runs. Your bot's data and settings are never touched.
set -euo pipefail
cd /mnt/server
# Downloads unpack in a folder in the server's (the install's /tmp is
# small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }
want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    url=https://pypi.org/pypi/Red-DiscordBot/json
else
    url="https://pypi.org/pypi/Red-DiscordBot/$want/json"
fi
code=$(curl -sSL -o $work/red.json -w '%{http_code}' "$url") || fail "PyPI can't be reached right now. Reinstall to try again."
[ "$code" = 404 ] && fail "Red-DiscordBot has no version $want. Set Version to latest, or to a release such as 3.5.24."
[ "$code" = 200 ] || fail "PyPI can't be reached right now (HTTP $code). Reinstall to try again."
version=$(jq -r .info.version $work/red.json)
echo "$version" > .red-version
mkdir -p data
echo "Installed Red-DiscordBot $version. It's set up when the server starts."
