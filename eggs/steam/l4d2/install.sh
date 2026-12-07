#!/bin/bash
# Left 4 Dead 2. Installs or updates the dedicated server (Steam app 222860)
# with SteamCMD, signed in anonymously. Settings in server.cfg, addons and
# maps are kept.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-222860}"
fail() { echo "$1"; exit 1; }

# SteamCMD stays in the server folder, so the server can update itself at start.
if [ ! -x steamcmd/steamcmd.sh ]; then
    echo "Downloading SteamCMD"
    mkdir -p steamcmd
    curl -fsSL --retry 3 https://steamcdn-a.akamaihd.net/client/installer/steamcmd_linux.tar.gz | tar -xz -C steamcmd
fi
mkdir -p steamapps
beta=()
[ -z "${SRCDS_BETAID:-}" ] || beta+=(-beta "$SRCDS_BETAID")
[ -z "${SRCDS_BETAPASS:-}" ] || beta+=(-betapassword "$SRCDS_BETAPASS")
validate=()
[ "${VALIDATE:-0}" != 1 ] || validate=(validate)
steam() { # platform, extra app_update arguments
    local platform=$1
    shift
    ./steamcmd/steamcmd.sh +force_install_dir /mnt/server +login anonymous \
        +@sSteamCmdForcePlatformType "$platform" +app_update "$app" "${beta[@]}" "$@" +quit 2>&1 | tee /tmp/steamcmd.log || true
    grep -aq "Success! App '$app'" /tmp/steamcmd.log
}
# SteamCMD often fails once for no lasting reason (Missing configuration,
# state 0x202 or 0x602 after it updates itself): try again, up to 5 times.
for try in 1 2 3 4 5; do
    steam linux "${validate[@]}" && break
    err=$(grep -aoE '(ERROR|Error)! .*' /tmp/steamcmd.log | tail -n 1) || true
    case "$err" in
    *"No subscription"*) fail "Steam won't give this game to an anonymous account, so it can't be installed." ;;
    *"Invalid Password"* | *"Invalid beta"*) fail "Steam refused the beta branch or its password. Check Beta branch and Beta password, then reinstall." ;;
    *"Invalid platform"*)
        # Steam refuses the Linux server to anonymous accounts until the
        # app is known on the disk: fetch it as Windows, then validate as
        # Linux, which swaps in the Linux files.
        echo "Steam refused the Linux files at first; fetching the game as Windows, then switching it to Linux."
        steam windows && steam linux validate && break
        err=$(grep -aoE '(ERROR|Error)! .*' /tmp/steamcmd.log | tail -n 1) || true
        ;;
    esac
    [ "$try" = 5 ] && fail "SteamCMD failed 5 times (${err:-no error given}). If it mentions 0x202, the server may be out of disk space. Reinstall to try again."
    echo "SteamCMD failed; trying again ($((try + 1)) of 5)."
    sleep 5
done
[ -x srcds_run ] || fail "Steam finished, but the Linux server (srcds_run) is missing. Reinstall to try again."
# Steam's client library, where the game looks for it.
mkdir -p .steam/sdk32 .steam/sdk64
cp -f steamcmd/linux32/steamclient.so .steam/sdk32/
cp -f steamcmd/linux64/steamclient.so .steam/sdk64/
build=$(sed -n 's/^[[:space:]]*"buildid"[[:space:]]*"\([0-9]*\)".*/\1/p' "steamapps/appmanifest_$app.acf" | head -n 1)

# The settings the Panel writes into server.cfg at every start need a line
# each to replace; the rest of the file is the owner's.
cfg=left4dead2/cfg/server.cfg
mkdir -p "$(dirname "$cfg")"
touch "$cfg"
for key in hostname sv_password rcon_password; do
    grep -q "^$key " "$cfg" || echo "$key \"\"" >> "$cfg"
done
echo "Installed Left 4 Dead 2 build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
