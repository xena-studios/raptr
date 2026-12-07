#!/bin/bash
# Nova-Life: Amboise. Installs or updates the dedicated server (Steam app 1665030) with
# SteamCMD, signed in anonymously. Servers/ (saves and settings) is never
# touched.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-1665030}"
fail() { echo "$1"; exit 1; }

# SteamCMD stays in the server folder, so the server can update itself at start.
if [ ! -x steamcmd/steamcmd.sh ]; then
    echo "Downloading SteamCMD"
    mkdir -p steamcmd
    curl -fsSL --retry 3 https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz | tar -xz -C steamcmd
fi
mkdir -p steamapps
args=(+force_install_dir /mnt/server +login anonymous +app_update "$app")
[ -z "${SRCDS_BETAID:-}" ] || args+=(-beta "$SRCDS_BETAID")
[ -z "${SRCDS_BETAPASS:-}" ] || args+=(-betapassword "$SRCDS_BETAPASS")
[ "${VALIDATE:-0}" != 1 ] || args+=(validate)
# SteamCMD often fails once for no lasting reason (Missing configuration,
# state 0x202 or 0x602 after it updates itself): try again, up to 5 times.
for try in 1 2 3 4 5; do
    ./steamcmd/steamcmd.sh "${args[@]}" +quit 2>&1 | tee /tmp/steamcmd.log || true
    grep -aq "Success! App '$app'" /tmp/steamcmd.log && break
    err=$(grep -aE '^(ERROR|Error)!' /tmp/steamcmd.log | tail -n 1) || true
    case "$err" in
    *"No subscription"*) fail "Steam won't give this game to an anonymous account, so it can't be installed." ;;
    *"Invalid Password"* | *"Invalid beta"*) fail "Steam refused the beta branch or its password. Check Beta branch and Beta password, then reinstall." ;;
    esac
    [ "$try" = 5 ] && fail "SteamCMD failed 5 times (${err:-no error given}). If it mentions 0x202, the server may be out of disk space. Reinstall to try again."
    echo "SteamCMD failed; trying again ($((try + 1)) of 5)."
    sleep 5
done
# Steam's client library, where the game looks for it.
mkdir -p .steam/sdk32 .steam/sdk64
cp -f steamcmd/linux32/steamclient.so .steam/sdk32/
cp -f steamcmd/linux64/steamclient.so .steam/sdk64/
build=$(sed -n 's/^[[:space:]]*"buildid"[[:space:]]*"\([0-9]*\)".*/\1/p' "steamapps/appmanifest_$app.acf" | head -n 1)

# A new server's settings start from this file; the Panel sets the name,
# players, port and listing in Servers/<folder>/Config/server.json at every
# start, and the rest is the owner's.
cat > .raptr-server.json <<'EOF'
{
  "serverName": "Amboise",
  "serverListName": "A Nova-Life server",
  "serverSlot": 25,
  "serverPort": 7777,
  "isPublicServer": true,
  "useAdminPinAuth": false,
  "tabletUrl": "",
  "isWhitelisted": false,
  "useWhitelistProtection": false,
  "whitelist": {"intro": "", "questions": [], "date": ""},
  "autoSaveIntervalSeconds": 1800,
  "disconnectClientsBeforeStop": true,
  "mapId": 0,
  "serverFramerate": 60,
  "hasShop": false
}
EOF
echo "Installed Nova-Life: Amboise build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
