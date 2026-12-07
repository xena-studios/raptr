#!/bin/bash
# Synapse: checks the release exists and writes a first configuration
# (SQLite, sign-ups off, no usage stats). Synapse itself is installed from
# PyPI into the server's venv folder on the next start, by the server's
# Python. The database, media, signing key and homeserver.yaml are never
# touched once there.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag element-hq/synapse "$version") || exit 1
echo "${tag#v}" > .synapse-version

mkdir -p data/media_store
if [ ! -f homeserver.yaml ]; then
    name="${SYNAPSE_SERVER_NAME:-}"
    [ -n "$name" ] || fail "Set Server name (such as example.com), then reinstall: it's part of every user's ID and can't change later."
    secret() { openssl rand -hex 32; }
    cat > homeserver.yaml <<YAML
# Synapse's settings: https://element-hq.github.io/synapse/latest/usage/configuration/config_documentation.html
# Restart the server after changing this file. The listener (port and
# address) is written to .raptr-listeners.yaml at every start, from the
# server's settings: don't add listeners here.
server_name: "$name"
pid_file: /home/container/data/homeserver.pid
database:
  name: sqlite3
  args:
    database: /home/container/data/homeserver.db
media_store_path: /home/container/data/media_store
signing_key_path: /home/container/data/signing.key
# Sign-ups are off: the admin account comes from the server's settings,
# and more users can be made by an admin.
enable_registration: false
# No anonymous usage statistics sent to the Matrix developers.
report_stats: false
registration_shared_secret: "$(secret)"
macaroon_secret_key: "$(secret)"
form_secret: "$(secret)"
trusted_key_servers:
  - server_name: "matrix.org"
suppress_key_server_warning: true
YAML
    chmod 600 homeserver.yaml
    echo "Wrote a first configuration for $name."
fi
echo "Installed Synapse ${tag#v}; it's downloaded on the first start."
