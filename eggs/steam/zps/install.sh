#!/bin/bash
# Zombie Panic! Source. Installs or updates the dedicated server (Steam app 17505) with
# SteamCMD, signed in anonymously.
# Maps, configs and add-ons are never touched; server.cfg only gets the lines the Panel fills in.
set -euo pipefail
cd /mnt/server
export HOME=/mnt/server
app="${SRCDS_APPID:-17505}"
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

# ZPS's own curl (zps/bin/libcurl.so, which its server library needs)
# links 32-bit OpenLDAP 2.4, which current distributions no longer ship:
# take it and the libraries it needs from Debian 11, checked against
# Debian's package index. Only once; reinstalls keep it.
libs=.raptr-libs
if [ ! -f "$libs/.complete" ]; then
    echo "Downloading the 32-bit OpenLDAP 2.4 libraries ZPS's bundled curl needs"
    work=/mnt/server/.raptr-build
    rm -rf "$work"
    trap 'rm -rf "$work"' EXIT
    mkdir -p "$work/root"
    mirror=https://deb.debian.org/debian
    curl -fsSL --retry 3 -A "Raptr egg installer" "$mirror/dists/bullseye/main/binary-i386/Packages.xz" | xz -d > "$work/Packages"
    for pkg in libldap-2.4-2 libsasl2-2 libgnutls30 libnettle8 libhogweed6 libgmp10 libidn2-0 libunistring2 libtasn1-6 libp11-kit0 libffi7; do
        read -r file sha < <(awk -v p="$pkg" '/^Package: /{ok=($2==p)} ok&&/^Filename: /{f=$2} ok&&/^SHA256: /{print f, $2; exit}' "$work/Packages") || true
        [ -n "${file:-}" ] || fail "Debian's package index has no $pkg any more, so the libraries ZPS needs can't be installed."
        curl -fsSL --retry 3 -A "Raptr egg installer" -o "$work/$pkg.deb" "$mirror/$file"
        echo "$sha  $work/$pkg.deb" | sha256sum -c --quiet - || fail "The download of $pkg didn't match Debian's checksum; reinstall to try again."
        dpkg-deb -x "$work/$pkg.deb" "$work/root"
        file=
    done
    mkdir -p "$work/libs"
    cp -a "$work"/root/usr/lib/i386-linux-gnu/*.so.* "$work/libs/"
    [ ! -d "$work/root/lib/i386-linux-gnu" ] || cp -a "$work"/root/lib/i386-linux-gnu/*.so.* "$work/libs/"
    touch "$work/libs/.complete"
    rm -rf "$libs"
    mv "$work/libs" "$libs"
fi

# The settings the Panel writes into zps/cfg/server.cfg at every start need a line
# each to replace; the rest of the file is the owner's.
cfg=zps/cfg/server.cfg
mkdir -p "$(dirname "$cfg")"
touch "$cfg"
for key in hostname sv_password rcon_password; do
    grep -q "^$key " "$cfg" || echo "$key \"\"" >> "$cfg"
done
echo "Installed Zombie Panic! Source build ${build:-unknown}${SRCDS_BETAID:+ from the $SRCDS_BETAID branch}."
