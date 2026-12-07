#!/bin/bash
# Day of Dragons. Installs or updates the dedicated server (Steam app 1088320) with
# SteamCMD, signed in anonymously.
# Game.ini, the admins and saves are never replaced.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-1088320}"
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
chmod +x Dragons/Binaries/Linux/DragonsServer-Linux-Shipping
# The server reads Game.ini. One is written when there's none; the Panel sets
# the player count and autosave interval in it at every start, and the rest
# (PvP, AI, clans, the welcome message) is yours.
ini=Dragons/Saved/Config/LinuxServer/Game.ini
mkdir -p "$(dirname "$ini")"
if [ ! -s "$ini" ]; then
    cat > "$ini" <<'EOF'
[/Game/_Dev/Runtime/Classes/DragonsGI.DragonsGI_C]
iMaxPlayers=100
iAutoSaveSeconds=300
bDisablePVP=False
sServerMOTD=
sServerDiscord=
EOF
    echo "Made Game.ini."
fi
# The lines the Panel replaces, added when Game.ini lacks them.
sec='[/Game/_Dev/Runtime/Classes/DragonsGI.DragonsGI_C]'
if ! grep -qxF "$sec" "$ini"; then
    { echo "$sec"; cat "$ini"; } > "$ini.new" && mv "$ini.new" "$ini"
fi
for key in iMaxPlayers iAutoSaveSeconds; do
    if ! grep -q "^$key=" "$ini"; then
        awk -v s="$sec" -v k="$key=" '{ print } $0 == s { print k }' "$ini" > "$ini.new" && mv "$ini.new" "$ini"
    fi
done
echo "Installed Day of Dragons build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
