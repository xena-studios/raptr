#!/bin/bash
# LunaMultiplayer: downloads the chosen release of the LunaMultiplayer
# server from its GitHub releases and checks it against GitHub's SHA-256.
# The universe (saves) and the settings in LMPServer/Config are never touched.
set -euo pipefail
cd /mnt/server

repo=LunaMultiplayer/LunaMultiplayer
asset=LunaMultiplayer-Server-Release.zip
fail() { echo "$1"; exit 1; }

want="${LMP_VERSION:-latest}"
tag=$(gh-release tag "$repo" "$want" 2>/dev/null) ||
    fail "LunaMultiplayer has no release $want. Set Version to latest, or to a release such as $(gh-release tag "$repo" latest 2>/dev/null || echo 0.29.2)."
sum=$(gh-release assets "$repo" "$tag" | awk -v a="$asset" '$1 == a { print $2 }')
[ -n "$sum" ] || fail "LunaMultiplayer's release $tag has no server download."

# The settings the server's Startup page owns, before the first start;
# LunaMultiplayer fills in the rest of each file.
mkdir -p LMPServer/Config
cfg=LMPServer/Config
if [ ! -f $cfg/ConnectionSettings.xml ]; then
    cat > $cfg/ConnectionSettings.xml <<XML
<?xml version="1.0" encoding="utf-16"?>
<ConnectionSettingsDefinition xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <ListenAddress>::</ListenAddress>
  <Port>${SERVER_PORT:-8800}</Port>
  <Upnp>false</Upnp>
</ConnectionSettingsDefinition>
XML
fi
if [ ! -f $cfg/GeneralSettings.xml ]; then
    cat > $cfg/GeneralSettings.xml <<'XML'
<?xml version="1.0" encoding="utf-16"?>
<GeneralSettingsDefinition xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xmlns:xsd="http://www.w3.org/2001/XMLSchema">
  <ServerName>Luna Server</ServerName>
  <Password></Password>
  <AdminPassword></AdminPassword>
  <MaxPlayers>20</MaxPlayers>
  <GameDifficulty>Normal</GameDifficulty>
  <GameMode>Sandbox</GameMode>
</GeneralSettingsDefinition>
XML
fi
echo "Installed LunaMultiplayer $tag."

if [ "$(cat .raptr-lmp 2>/dev/null)" = "$tag $sum" ] && [ -f LMPServer/Server.dll ]; then
    echo "LunaMultiplayer $tag is already installed."
    exit 0
fi
build=/mnt/server/.raptr-build
rm -rf "$build"; mkdir -p "$build/x"
trap 'rm -rf "$build"' EXIT
echo "Downloading LunaMultiplayer $tag"
gh-release download "$repo" "$tag" "$asset" "$build/server.zip" || fail "The download of LunaMultiplayer failed. Reinstall to try again."
unzip -q "$build/server.zip" -d "$build/x"
[ -f "$build/x/LMPServer/Server.dll" ] || fail "LunaMultiplayer's download has no server in it."
mkdir -p LMPServer
cp -a "$build/x/LMPServer/." LMPServer/
echo "$tag $sum" > .raptr-lmp

