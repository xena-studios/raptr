#!/bin/bash
# piqueserver: checks the chosen version on PyPI. piqueserver itself is
# installed when the server starts, into its own Python environment
# (.venv), for the Python version it runs. Your settings, maps and scripts
# in config/ are never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    url=https://pypi.org/pypi/piqueserver/json
else
    url="https://pypi.org/pypi/piqueserver/$want/json"
fi
code=$(curl -sSL -o "$work/pq.json" -w '%{http_code}' "$url") || fail "PyPI can't be reached right now. Reinstall to try again."
[ "$code" = 404 ] && fail "piqueserver has no version $want. Set Version to latest, or to a release such as 1.4.2."
[ "$code" = 200 ] || fail "PyPI can't be reached right now (HTTP $code). Reinstall to try again."
version=$(jq -r .info.version "$work/pq.json")
echo "$version" > .piqueserver-version
echo "Installed piqueserver $version. It's set up when the server starts."
