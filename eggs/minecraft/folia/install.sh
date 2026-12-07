#!/bin/bash
# Minecraft: Folia. Downloads the Folia build for the chosen Minecraft
# version from PaperMC and checks it against PaperMC's checksum. Worlds,
# plugins and settings are never touched, and the jar is only replaced
# once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server

api=https://fill.papermc.io/v3/projects/folia
ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-server.jar}"
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }

if [ -n "${DL_PATH:-}" ]; then
    echo "Downloading the server jar from $DL_PATH"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$DL_PATH"
    mv -f "$jar.new" "$jar"
    rm -f .raptr-java
    echo "Installed."
    exit 0
fi

versions=$(get "$api/versions") || fail "PaperMC can't be reached right now. Reinstall to try again."
version="${MINECRAFT_VERSION:-}"
if [ -z "$version" ] || [ "$version" = latest ]; then
    # The newest version PaperMC supports, or the newest there is.
    version=$(jq -r '(first(.versions[] | select(.version.support.status == "SUPPORTED")) // .versions[0]) | .version.id' <<<"$versions")
elif ! jq -e --arg v "$version" 'any(.versions[]; .version.id == $v)' <<<"$versions" >/dev/null; then
    fail "Folia has no Minecraft $version. Set Version to latest, or to a version Folia has, such as $(jq -r '.versions[0].version.id' <<<"$versions")."
fi
build="${BUILD_NUMBER:-latest}"
[ -n "$build" ] || build=latest
# Folia's builds are all experimental (alpha or beta): latest is the newest.
build_json=$(get "$api/versions/$version/builds/$build" 2>/dev/null) || {
    [ "$build" = latest ] && fail "Folia has no build for Minecraft $version yet. Choose another version."
    fail "Folia has no build $build for Minecraft $version. Set Build to latest, or to one of its builds."
}

id=$(jq -r '.id' <<<"$build_json")
channel=$(jq -r '.channel | ascii_downcase' <<<"$build_json")
url=$(jq -r '.downloads."server:default".url' <<<"$build_json")
sum=$(jq -r '.downloads."server:default".checksums.sha256' <<<"$build_json")
java=$(jq -r --arg v "$version" '.versions[] | select(.version.id == $v) | .version.java.version.minimum // 17' <<<"$versions")

if [ -f "$jar" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Folia $version build $id is already installed."
else
    echo "Downloading Folia $version build $id ($channel)"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    [ "$(sha256sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match PaperMC's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed Folia $version build $id. It needs Java $java or newer."
