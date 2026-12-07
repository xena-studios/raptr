#!/bin/bash
# Mordhau. Installs or updates the dedicated server (Steam app 629800) with
# SteamCMD, signed in anonymously.
# Game.ini and the rest of the server's settings are never replaced.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-629800}"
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
chmod +x Mordhau/Binaries/Linux/MordhauServer-Linux-Shipping
# The server reads Game.ini. One is written when there's none; the Panel sets
# the name, passwords and player count in it at every start, and the rest
# (map rotation, bans, admins) is yours.
ini=Mordhau/Saved/Config/LinuxServer/Game.ini
mkdir -p "$(dirname "$ini")"
if [ ! -f "$ini" ]; then
    printf '[/Script/Mordhau.MordhauGameSession]\nServerName=A Mordhau server\nServerPassword=\nAdminPassword=\nMaxSlots=48\n' > "$ini"
    echo "Made Game.ini."
fi
for key in ServerName ServerPassword AdminPassword MaxSlots; do
    grep -q "^$key=" "$ini" || sed -i "/^\[\/Script\/Mordhau.MordhauGameSession\]/a $key=" "$ini"
    grep -q "^$key=" "$ini" || printf '[/Script/Mordhau.MordhauGameSession]\n%s=\n' "$key" >> "$ini"
done
echo "Installed Mordhau build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
