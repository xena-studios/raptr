#!/bin/bash
# Sons Of The Forest. Installs or updates the dedicated server (Steam app 2465200) with
# SteamCMD, signed in anonymously (the Windows version, run under Wine).
# Saves, dedicatedserver.cfg and ownerswhitelist.txt are never replaced.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-2465200}"
fail() { echo "$1"; exit 1; }

# SteamCMD stays in the server folder, so the server can update itself at start.
if [ ! -x steamcmd/steamcmd.sh ]; then
    echo "Downloading SteamCMD"
    mkdir -p steamcmd
    curl -fsSL --retry 3 https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz | tar -xz -C steamcmd
fi
mkdir -p steamapps
args=(+@sSteamCmdForcePlatformType windows +force_install_dir /mnt/server +login anonymous +app_update "$app")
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

# The server reads serverconfig/dedicatedserver.cfg. One is written when
# there's none; the Panel sets the name and save slot in it at every start
# (ports, players, password and mode are launch options), and the rest is
# yours. Admins go in ownerswhitelist.txt, one Steam ID per line.
mkdir -p serverconfig
if [ ! -f serverconfig/dedicatedserver.cfg ]; then
    cat > serverconfig/dedicatedserver.cfg <<'EOF'
{
    "IpAddress": "0.0.0.0",
    "GamePort": 8766,
    "QueryPort": 27016,
    "BlobSyncPort": 9700,
    "ServerName": "A Sons of the Forest server",
    "MaxPlayers": 8,
    "Password": "",
    "LanOnly": false,
    "SaveSlot": 1,
    "SaveMode": "Continue",
    "GameMode": "Normal",
    "SaveInterval": 600,
    "IdleDayCycleSpeed": 0.0,
    "IdleTargetFramerate": 5,
    "ActiveTargetFramerate": 60,
    "LogFilesEnabled": false,
    "TimestampLogFilenames": true,
    "TimestampLogEntries": true,
    "SkipNetworkAccessibilityTest": false,
    "GameSettings": {},
    "CustomGameModeSettings": {}
}
EOF
    echo "Made dedicatedserver.cfg."
fi
[ -f serverconfig/ownerswhitelist.txt ] || : > serverconfig/ownerswhitelist.txt
# The server's self-test stops at the first start ("Please restart the
# server") when steam_appid.txt is missing; it holds the game's app ID.
[ -f steam_appid.txt ] || echo 1326470 > steam_appid.txt
echo "Installed Sons Of The Forest build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
