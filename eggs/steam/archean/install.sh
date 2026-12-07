#!/bin/bash
# Archean. Installs or updates the dedicated server (Steam app 3557220) with
# SteamCMD, signed in anonymously. Worlds and server.ini are never touched,
# once written.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-3557220}"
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

# Archean asks for its settings on the console when server.ini lacks them,
# and on a console that isn't a terminal it asks forever. So the install
# writes the whole file once; the Panel owns the settings it sets at start.
ini=Archean-data/server/server.ini
if [ ! -f "$ini" ]; then
    mkdir -p Archean-data/server
    cat > "$ini" <<'INI'
[server]
server_online = no
server_public_name = An Archean server
game_mode = 0
accept_remote_connections = yes
max_simultaneous_players = 16
password =
external_mods_dir =

[game]
world = world
spawn = earth

[networking]
listen_port = 8881
listen_new_connection_timeout_ms = 500
automatic_blacklist = no

[performance]
updates_per_second = 25
physics_steps_per_update = 8
auto_save_interval_seconds = 30
screens_compression_level = 2
server_loop_thread_cpu_affinity = -1
INI
fi
echo "Installed Archean build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
