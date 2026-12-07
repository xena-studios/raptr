#!/bin/bash
# Minecraft: Vanilla. Downloads Mojang's server jar for the chosen version
# and checks it against Mojang's SHA-1. Worlds and settings are never
# touched, and the jar is only replaced once the new one checks out.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-server.jar}"
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }

manifest=$(get https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) ||
    fail "Mojang can't be reached right now. Reinstall to try again."
version="${VANILLA_VERSION:-latest}"
case "$version" in
    "" | latest) version=$(jq -r '.latest.release' <<<"$manifest") ;;
    snapshot) version=$(jq -r '.latest.snapshot' <<<"$manifest") ;;
esac
meta_url=$(jq -r --arg v "$version" '.versions[] | select(.id == $v) | .url' <<<"$manifest")
[ -n "$meta_url" ] ||
    fail "Minecraft has no version $version. Set Version to latest, snapshot, or a version such as $(jq -r '.latest.release' <<<"$manifest")."
meta=$(get "$meta_url") || fail "Mojang can't be reached right now. Reinstall to try again."
url=$(jq -r '.downloads.server.url // empty' <<<"$meta")
[ -n "$url" ] || fail "Minecraft $version has no server download from Mojang. Choose a newer version."
sum=$(jq -r '.downloads.server.sha1' <<<"$meta")
java=$(jq -r '.javaVersion.majorVersion // 8' <<<"$meta")

if [ -f "$jar" ] && [ "$(sha1sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Minecraft $version is already installed."
else
    echo "Downloading Minecraft $version"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    [ "$(sha1sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match Mojang's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed Minecraft $version. It needs Java $java or newer."
