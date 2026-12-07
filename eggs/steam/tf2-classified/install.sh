#!/bin/bash
# Team Fortress 2 Classified. Installs or updates the dedicated server (Steam
# app 3557020) with SteamCMD, signed in anonymously, and the Team Fortress 2
# dedicated server (app 232250) it needs in tf2/. Settings in server.cfg,
# addons and maps are kept.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-3557020}"
fail() { echo "$1"; exit 1; }

# SteamCMD stays in the server folder, so the server can update itself at start.
if [ ! -x steamcmd/steamcmd.sh ]; then
    echo "Downloading SteamCMD"
    mkdir -p steamcmd
    curl -fsSL --retry 3 https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz | tar -xz -C steamcmd
fi
# steam_install <app> <folder> [beta options]: install or update one app.
steam_install() {
    local id=$1 dir=$2
    shift 2
    mkdir -p "$dir/steamapps"
    local args=(+force_install_dir "$dir" +login anonymous +app_update "$id" "$@")
    [ "${VALIDATE:-0}" != 1 ] || args+=(validate)
    # SteamCMD often fails once for no lasting reason (Missing configuration,
    # state 0x202 or 0x602 after it updates itself): try again, up to 5 times.
    for try in 1 2 3 4 5; do
        ./steamcmd/steamcmd.sh "${args[@]}" +quit 2>&1 | tee /tmp/steamcmd.log || true
        grep -aq "Success! App '$id'" /tmp/steamcmd.log && return 0
        err=$(grep -aE '^(ERROR|Error)!' /tmp/steamcmd.log | tail -n 1) || true
        case "$err" in
        *"No subscription"*) fail "Steam won't give app $id to an anonymous account, so it can't be installed." ;;
        *"Invalid Password"* | *"Invalid beta"*) fail "Steam refused the beta branch or its password. Check Beta branch and Beta password, then reinstall." ;;
        esac
        [ "$try" = 5 ] && fail "SteamCMD failed 5 times (${err:-no error given}). If it mentions 0x202, the server may be out of disk space. Reinstall to try again."
        echo "SteamCMD failed; trying again ($((try + 1)) of 5)."
        sleep 5
    done
}
echo "Installing the Team Fortress 2 dedicated server, which Classified runs on"
steam_install 232250 /mnt/server/tf2
beta=()
[ -z "${SRCDS_BETAID:-}" ] || beta+=(-beta "$SRCDS_BETAID")
[ -z "${SRCDS_BETAPASS:-}" ] || beta+=(-betapassword "$SRCDS_BETAPASS")
steam_install "$app" /mnt/server "${beta[@]}"
# Steam's client library, where the game looks for it.
mkdir -p .steam/sdk32 .steam/sdk64
cp -f steamcmd/linux32/steamclient.so .steam/sdk32/
cp -f steamcmd/linux64/steamclient.so .steam/sdk64/
build=$(sed -n 's/^[[:space:]]*"buildid"[[:space:]]*"\([0-9]*\)".*/\1/p' "steamapps/appmanifest_$app.acf" | head -n 1)

# The settings the Panel writes into server.cfg at every start need a line
# each to replace; the rest of the file is the owner's.
cfg=tf2classified/cfg/server.cfg
mkdir -p "$(dirname "$cfg")"
touch "$cfg"
for key in hostname sv_password rcon_password; do
    grep -q "^$key " "$cfg" || echo "$key \"\"" >> "$cfg"
done
echo "Installed Team Fortress 2 Classified build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
