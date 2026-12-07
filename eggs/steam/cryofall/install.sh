#!/bin/bash
# CryoFall. Installs or updates the dedicated server (Steam app 1061710) with
# SteamCMD, signed in anonymously. Saves and settings in Data are never
# touched. The .NET image can't run SteamCMD, so updates take a reinstall.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-1061710}"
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

# CryoFall writes Data/SettingsServer.xml with every setting on its first
# start. Until then, give it one with the settings the Panel owns: without
# version="20" it would throw the file away.
mkdir -p Data
if [ ! -f Data/SettingsServer.xml ]; then
    cat > Data/SettingsServer.xml <<'EOF'
<?xml version="1.0" encoding="utf-8" standalone="yes"?>
<settings version="20">
    <network>
        <port>6000</port>
        <is_public_server>1</is_public_server>
    </network>
    <server>
        <name>A CryoFall server</name>
        <players_max_count>100</players_max_count>
    </server>
</settings>
EOF
fi
echo "Installed CryoFall build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
