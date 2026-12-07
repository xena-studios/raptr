#!/bin/bash
# Wiki.js: downloads the release for the chosen version from GitHub
# (checked against GitHub's checksum) into wiki/, replaced only once the new
# one is complete. Its dependencies are installed when the server starts.
# The wiki itself lives in its PostgreSQL database; data/ (caches, uploads
# waiting to be stored) and config.yml are never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
rm -rf .raptr-new
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
want="${want#v}"
tag=$(gh-release tag requarks/wiki "$want") || fail "Wiki.js has no version $want. Set Version to latest, or to a release such as 3.4.0, then reinstall."
version="${tag#v}"
case "$version" in
    3.*) ;;
    *) fail "This egg runs Wiki.js 3 and later (Wiki.js $version needs a different setup). Set Version to latest, or to a release such as 3.4.0." ;;
esac

if [ -f wiki/backend/package.json ] && [ "$(jq -r .version wiki/backend/package.json)" = "$version" ]; then
    echo "Wiki.js $version is already installed."
else
    echo "Downloading Wiki.js $version"
    gh-release download requarks/wiki "$tag" wiki-js.tar.gz "$work/wiki.tar.gz"
    mkdir .raptr-new
    tar -xzf "$work/wiki.tar.gz" -C .raptr-new
    [ -f .raptr-new/backend/index.ts ] && [ -f .raptr-new/backend/package-lock.json ] || { rm -rf .raptr-new; fail "Wiki.js's release didn't have the app where it should. Report this to Raptr."; }
    rm -rf wiki
    mv .raptr-new wiki
fi
mkdir -p data

# A first config.yml: the database from the egg's variables (read when
# Wiki.js starts), data in data/. Your own settings can go here too.
if [ ! -f config.yml ]; then
    cat > config.yml <<'YAML'
# Wiki.js settings: https://docs.requarks.io
# $(NAME) is read from the server's variable of that name at every start.
port: $(SERVER_PORT)
bindIP: 0.0.0.0

db:
  host: $(DB_HOST)
  port: $(DB_PORT)
  user: $(DB_USER)
  pass: $(DB_PASS)
  db: $(DB_NAME)
  schema: wiki
  ssl: $(DB_SSL)
  sslOptions:
    auto: true

# true: no update checks or locale downloads (Raptr sets it from Update check).
offline: $(WIKI_OFFLINE)

logLevel: info
logFormat: default
dataPath: /home/container/data
YAML
    echo "Wrote a first config.yml (database from the egg's variables)."
fi
echo "Installed Wiki.js $version."
