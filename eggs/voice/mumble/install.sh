#!/bin/bash
# Mumble: the server program comes with the runtime image, so this only
# writes a starting murmur.ini. An existing murmur.ini and the database
# (murmur.sqlite, with channels, users and certificates) are kept.
set -euo pipefail
cd /mnt/server

if [ -f murmur.ini ]; then
    echo "murmur.ini is already here: keeping it."
else
    cat > murmur.ini <<'CONF'
; Mumble server settings: https://www.mumble.info/documentation/administration/config-file/
; The port, user limit, password and welcome message are set by the
; server's settings.
database=murmur.sqlite
logfile=
port=64738
host=
users=100
serverpassword=
welcometext="Welcome to this Mumble server."
bandwidth=558000
timeout=30
textmessagelength=5000
imagemessagelength=131072
allowhtml=true
opusthreshold=0
sendversion=true
CONF
    echo "Wrote murmur.ini."
fi
echo "Installed Mumble's settings. Start the server to create its database."
