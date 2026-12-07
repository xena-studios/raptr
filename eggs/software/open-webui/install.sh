#!/bin/bash
# Open WebUI: checks the chosen version on PyPI. Open WebUI itself is
# installed when the server starts, into its own Python environment (.venv),
# for the Python version it runs. Your data (data/: the database, uploads and
# settings) is never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
want="${VERSION:-latest}"
want="${want#v}"
if [ "$want" = latest ]; then
    url=https://pypi.org/pypi/open-webui/json
else
    url="https://pypi.org/pypi/open-webui/$want/json"
fi
out=$(mktemp)
trap 'rm -f "$out"' EXIT
code=$(curl -sSL -A "raptr-installer (+https://raptr.dev)" -o "$out" -w '%{http_code}' "$url") || fail "PyPI can't be reached right now. Reinstall to try again."
[ "$code" = 404 ] && fail "Open WebUI has no version $want. Set Version to latest, or to a release such as 0.13.3."
[ "$code" = 200 ] || fail "PyPI can't be reached right now (HTTP $code). Reinstall to try again."
version=$(jq -r .info.version "$out")
echo "$version" > .open-webui-version
mkdir -p data
echo "Installed Open WebUI $version. It's set up when the server starts."
