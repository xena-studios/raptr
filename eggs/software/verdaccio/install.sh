#!/bin/bash
# Verdaccio: picks the version from npm's registry and writes it to
# app/package.json; the server installs it (and its dependencies, for the
# Node.js version it runs) when it next starts. Packages, accounts and
# settings (storage/, htpasswd, config.yaml) are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
pkg=verdaccio

meta=$(curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" -H "Accept: application/vnd.npm.install-v1+json" "https://registry.npmjs.org/$pkg") ||
    fail "npm's registry can't be reached right now. Reinstall to try again."
latest=$(jq -r '."dist-tags".latest' <<<"$meta")
want="${VERSION:-latest}"
want="${want#v}"
[ "$want" = latest ] && want="$latest"
jq -e --arg v "$want" '.versions[$v]' <<<"$meta" >/dev/null ||
    fail "Verdaccio has no version $want. Set Version to latest, or to a release such as $latest, then reinstall."

mkdir -p app storage plugins
if [ -f app/package.json ] && [ "$(jq -r ".dependencies.$pkg" app/package.json)" = "$want" ]; then
    echo "Verdaccio $want is already chosen."
else
    jq -n --arg v "$want" '{name: "raptr-verdaccio", private: true, dependencies: {verdaccio: $v}}' > app/package.json.new
    mv -f app/package.json.new app/package.json
fi
# A first configuration: everything (your packages, and npmjs packages it
# passes through) needs an account, and sign-ups stay closed (Raptr sets
# max_users from Max users at every start).
if [ ! -f config.yaml ]; then
    cat > config.yaml <<'YAML'
# Verdaccio's settings: https://verdaccio.org/docs/configuration
storage: ./storage
plugins: ./plugins

web:
  title: Verdaccio

auth:
  htpasswd:
    file: ./htpasswd
    # Raptr sets this from Max users at every start: -1 closes sign-ups.
    max_users: -1

uplinks:
  npmjs:
    url: https://registry.npmjs.org/

packages:
  '@*/*':
    access: $authenticated
    publish: $authenticated
    unpublish: $authenticated
    proxy: npmjs
  '**':
    access: $authenticated
    publish: $authenticated
    unpublish: $authenticated
    proxy: npmjs

server:
  keepAliveTimeout: 60

middlewares:
  audit:
    enabled: true

log:
  type: stdout
  format: pretty
  level: http
YAML
    echo "Wrote a first config.yaml (an account is needed for everything; sign-ups closed)."
fi
echo "Installed Verdaccio $want; it's set up when the server starts."
