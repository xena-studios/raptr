#!/bin/bash
# Apprise API: downloads the chosen Apprise API release's source from GitHub
# into app/, and makes the server's own secret key once. Its Python packages
# are installed when the server starts, for the Python version it runs.
# The saved configurations (config/), attachments, plugins and the secret
# key are never touched; app/ is only replaced once the new one is unpacked.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag caronc/apprise-api "$want") || fail "Apprise API has no version ${VERSION:-latest}. Set Version to latest, or to a release such as 2.1.0, then reinstall."

if [ -f app/manage.py ] && [ "$(cat .apprise-version 2>/dev/null)" = "$tag" ]; then
    echo "Apprise API $tag is already installed."
else
    echo "Downloading Apprise API $tag"
    curl -fsSL --retry 3 -o "$work/src.tar.gz" "https://github.com/caronc/apprise-api/archive/refs/tags/$tag.tar.gz" ||
        fail "The download failed. Reinstall to try again."
    tar -xzf "$work/src.tar.gz" -C "$work" --strip-components=1
    [ -f "$work/apprise_api/manage.py" ] && [ -f "$work/requirements.txt" ] || fail "The download isn't Apprise API's source. Reinstall to try again."
    cp "$work/requirements.txt" "$work/apprise_api/requirements.txt"
    rm -rf app.old
    [ ! -d app ] || mv app app.old
    mv "$work/apprise_api" app
    rm -rf app.old
    echo "$tag" > .apprise-version
fi

# The release runs behind nginx, which serves its static files; here
# gunicorn serves them itself, through WhiteNoise.
cat > app/raptr_wsgi.py <<'PY'
# Written by Raptr's install: Apprise API with its static files served by
# WhiteNoise instead of nginx.
import os
from core.wsgi import application as app
from whitenoise import WhiteNoise

application = WhiteNoise(app, root=os.path.join(os.path.dirname(__file__), "static"), prefix="s/")
PY

mkdir -p config/store attach plugin
# Django's secret key (it also names saved configurations), made here once.
if [ ! -s .secret-key ]; then
    head -c 48 /dev/urandom | base64 | tr -d '\n' > .secret-key
    chmod 600 .secret-key
fi
echo "Installed Apprise API $tag (its Python packages are installed when the server starts)."
