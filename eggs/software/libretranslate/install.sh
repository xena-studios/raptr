#!/bin/bash
# LibreTranslate: checks the chosen version on PyPI and writes it to
# .raptr-libretranslate.txt; the server installs it (in .venv, for the Python
# version it runs) when it next starts, with the language models chosen.
# The API keys database and downloaded models are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

meta=$(curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" https://pypi.org/pypi/libretranslate/json) ||
    fail "PyPI can't be reached right now. Reinstall to try again."
latest=$(jq -r .info.version <<<"$meta")
want="${VERSION:-latest}"
[ "$want" = latest ] && want="$latest"
jq -e --arg v "$want" '.releases[$v] | length > 0 and all(.yanked | not)' <<<"$meta" >/dev/null ||
    fail "LibreTranslate has no version $want. Set Version to latest, or to a release such as $latest, then reinstall."

echo "libretranslate==$want" > .raptr-libretranslate.txt.new
mv -f .raptr-libretranslate.txt.new .raptr-libretranslate.txt
mkdir -p db
echo "Installed LibreTranslate $want; it's set up when the server starts."
