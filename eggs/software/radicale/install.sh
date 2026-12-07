#!/bin/bash
# Radicale: picks the chosen Radicale version from PyPI and writes a first
# configuration. Radicale itself is installed from PyPI when the server
# starts, for the Python version it runs. The settings (config), the users
# file and the calendars and address books (collections/) are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
json=$(curl -fsSL --retry 3 https://pypi.org/pypi/radicale/json) || fail "PyPI can't be reached right now. Reinstall to try again."
if [ "$want" = latest ]; then
    version=$(jq -r .info.version <<<"$json")
else
    version="${want#v}"
    jq -e --arg v "$version" '.releases[$v] | length > 0' <<<"$json" >/dev/null ||
        fail "Radicale has no version $want. Set Version to latest, or to a release such as 3.9.1, then reinstall."
    case "$version" in 3.*) ;; *) fail "This egg runs Radicale 3 only. Set Version to latest, or to a release such as 3.9.1." ;; esac
fi
echo "$version" > .radicale-version

mkdir -p collections
[ -f users ] || { touch users; chmod 600 users; }
if [ ! -f config ]; then
    cat > config <<'CONF'
# Radicale's settings: https://radicale.org/v3.html#configuration
[server]
# Raptr sets this to the server's port at every start.
hosts = 0.0.0.0:5232

[auth]
# Accounts are in the users file, one "name:bcrypt hash" per line. Raptr
# adds the admin account from the server's settings at the first start.
type = htpasswd
htpasswd_filename = /home/container/users
htpasswd_encryption = autodetect
# Wait a little after a wrong password, to slow down guessing.
delay = 2

[rights]
# Each user sees only their own calendars and address books.
type = owner_only

[storage]
filesystem_folder = /home/container/collections

[logging]
level = info
CONF
    echo "Wrote a first config."
fi
echo "Selected Radicale $version (it's installed from PyPI when the server starts)."
