#!/bin/bash
# Euro Truck Simulator 2. Installs or updates the dedicated server (Steam app
# 1948160) with SteamCMD, signed in anonymously. Settings and server packages
# in .local/share/Euro Truck Simulator 2 are never replaced.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-1948160}"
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

# The server keeps its settings in its home folder. It won't start without
# server_packages.sii and .dat, which only the game can export (console
# command export_server_packages, with your DLC and mods). Until you upload
# yours, a pair for the base map without DLC is put there.
home=".local/share/Euro Truck Simulator 2"
mkdir -p "$home"
pkg=https://raw.githubusercontent.com/pterodactyl/game-eggs/60ef9fbfdac42eef89d656c3f587e96376f90aba/truck-simulator/euro-truck-simulator2/ets2-files
for f in sii:87c192641c26bd525c98c58af75c23bc7bbec25d17445514eb0808b1a5c2c138 dat:1ef4ac7e1a85ff68357903803a461193ca9e349c7cef10756a45a038521f9a7c; do
    ext=${f%%:*} sum=${f#*:}
    [ -f "$home/server_packages.$ext" ] && continue
    curl -fsSL --retry 3 -o "$home/server_packages.$ext.new" "$pkg/server_packages.$ext" ||
        fail "The base server packages couldn't be downloaded. Reinstall to try again, or upload your own."
    echo "$sum  $home/server_packages.$ext.new" | sha256sum -c --status || fail "The base server packages download is damaged. Reinstall to try again."
    mv "$home/server_packages.$ext.new" "$home/server_packages.$ext"
    echo "Added server_packages.$ext for the base map without DLC."
done
# The Panel sets the name, password, player count, ports and token in
# server_config.sii at every start; the rest of it is yours.
cfg="$home/server_config.sii"
if [ ! -f "$cfg" ]; then
    cat > "$cfg" <<'EOF'
SiiNunit
{
server_config : _nameless.raptr.cfg {
 lobby_name: "A Euro Truck Simulator 2 server"
 description: ""
 welcome_message: ""
 password: ""
 max_players: 8
 max_vehicles_total: 100
 max_ai_vehicles_player: 50
 max_ai_vehicles_player_spawn: 50
 connection_virtual_port: 100
 query_virtual_port: 101
 connection_dedicated_port: 27015
 query_dedicated_port: 27016
 server_logon_token: ""
 player_damage: true
 traffic: true
 hide_in_company: false
 hide_colliding: true
 force_speed_limiter: false
 mods_optioning: false
 timezones: 0
 service_no_collision: false
 in_menu_ghosting: false
 name_tags: true
 friends_only: false
 show_server: true
 moderator_list: 0
}

}
EOF
    echo "Made server_config.sii."
fi
echo "Installed Euro Truck Simulator 2 build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
