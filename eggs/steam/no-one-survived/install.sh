#!/bin/bash
# No One Survived. Installs or updates the dedicated server (Steam app 2329680) with
# SteamCMD, signed in anonymously (the Windows version, run under Wine).
# Saves and the server's settings are never replaced.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-2329680}"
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

# The server reads Engine.ini and Game.ini. Each is written when it's missing;
# the Panel sets the ports, name, passwords and game settings in them at
# every start.
cfg=WRSH/Saved/Config/WindowsServer
mkdir -p "$cfg"
if [ ! -f "$cfg/Engine.ini" ]; then
    printf '[URL]\nPort=7777\n\n[OnlineSubsystemSteam]\nbUseSteamNetworking=False\nGameServerQueryPort=27015\n' > "$cfg/Engine.ini"
    echo "Made Engine.ini."
fi
if [ ! -f "$cfg/Game.ini" ]; then
    printf '[ServerSetting]\nSaveName=MySave\nServerName=A No One Survived server\nNeedPassword=False\nPassword=\nMaxPlayers=8\nNumOfZombieSpawn=50\nRegion=All\nAdminPassword=\n' > "$cfg/Game.ini"
    echo "Made Game.ini."
fi
echo "Installed No One Survived build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
