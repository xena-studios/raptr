#!/bin/bash
# Minecraft: Endstone. Checks the chosen Endstone version on PyPI. Endstone
# is installed when the server starts, into its own Python environment
# (.venv) for the Python the server runs, and it downloads the Bedrock
# server it supports from Mojang, checked against its checksum. Worlds,
# plugins and settings are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

# Endstone and Mojang's server are built for x86-64 only.
[ "$(uname -m)" = x86_64 ] || fail "Endstone only runs on x86-64 servers, and this one is $(uname -m)."

ua="raptr-eggs/1.0 (+https://raptr.dev)"
want="${ENDSTONE_VERSION:-latest}"
if [ "$want" = latest ]; then
    url=https://pypi.org/pypi/endstone/json
else
    url="https://pypi.org/pypi/endstone/$want/json"
fi
code=$(curl -sSL --retry 3 -A "$ua" -o /tmp/endstone.json -w '%{http_code}' "$url") || fail "PyPI can't be reached right now. Reinstall to try again."
[ "$code" = 404 ] && fail "Endstone has no version $want. Set Version to latest, or to a release such as 0.11.15."
[ "$code" = 200 ] || fail "PyPI can't be reached right now (HTTP $code). Reinstall to try again."
version=$(jq -r .info.version /tmp/endstone.json)
jq -e 'any(.urls[]; .filename | test("manylinux.*x86_64\\.whl$"))' /tmp/endstone.json >/dev/null ||
    fail "Endstone $version has no Linux build. Choose another version."
echo "$version" > .endstone-version
mkdir -p plugins
echo "Installed Endstone $version. It's set up, with the Bedrock server it supports, when the server first starts."
