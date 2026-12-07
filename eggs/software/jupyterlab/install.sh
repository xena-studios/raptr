#!/bin/bash
# JupyterLab: checks the chosen version on PyPI and writes it to
# .raptr-jupyterlab.txt; the server installs it (in .venv, for the Python
# version it runs) when it next starts. Notebooks and settings are never
# touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

meta=$(curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" https://pypi.org/pypi/jupyterlab/json) ||
    fail "PyPI can't be reached right now. Reinstall to try again."
latest=$(jq -r .info.version <<<"$meta")
want="${VERSION:-latest}"
[ "$want" = latest ] && want="$latest"
jq -e --arg v "$want" '.releases[$v] | length > 0 and all(.yanked | not)' <<<"$meta" >/dev/null ||
    fail "JupyterLab has no version $want. Set Version to latest, or to a release such as $latest, then reinstall."

echo "jupyterlab==$want" > .raptr-jupyterlab.txt.new
mv -f .raptr-jupyterlab.txt.new .raptr-jupyterlab.txt
mkdir -p notebooks
echo "Installed JupyterLab $want; it's set up when the server starts."
