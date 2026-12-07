#!/bin/bash
# Minecraft: Purpur. Downloads the Purpur build for the chosen Minecraft
# version from PurpurMC and checks it against PurpurMC's checksum, and
# with Bedrock players on, Geyser and Floodgate from GeyserMC, checked
# against theirs. Worlds, plugins and settings are never touched, and a
# jar is only replaced once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server

api=https://api.purpurmc.org/v2/purpur
ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-server.jar}"
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }

# Geyser and Floodgate, newest builds, into plugins/ (updating the files
# already there, whatever they're called).
geyser() {
    [ "${BEDROCK_SUPPORT:-0}" = 1 ] || [ "${BEDROCK_SUPPORT:-0}" = true ] || return 0
    mkdir -p plugins
    local project file name sum have build
    for project in geyser floodgate; do
        build=$(get "https://download.geysermc.org/v2/projects/$project/versions/latest/builds/latest") ||
            fail "GeyserMC can't be reached right now. Reinstall to try again."
        name=$(jq -r '.downloads.spigot.name' <<<"$build")
        sum=$(jq -r '.downloads.spigot.sha256' <<<"$build")
        file=$(find plugins -maxdepth 1 -type f -iname "$project-spigot*.jar" | head -n 1)
        [ -n "$file" ] || file="plugins/$name"
        have=$(sha256sum "$file" 2>/dev/null | cut -d' ' -f1) || true
        if [ "$have" = "$sum" ]; then
            echo "$name $(jq -r '.version' <<<"$build") is already installed."
            continue
        fi
        echo "Downloading $name $(jq -r '.version' <<<"$build")"
        curl -fsSL --retry 3 -A "$ua" -o "$file.new" "https://download.geysermc.org/v2/projects/$project/versions/latest/builds/latest/downloads/spigot"
        [ "$(sha256sum "$file.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$file.new"; fail "The $name download didn't match GeyserMC's checksum. Reinstall to try again."; }
        mv -f "$file.new" "$file"
    done
}

if [ -n "${DL_PATH:-}" ]; then
    echo "Downloading the server jar from $DL_PATH"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$DL_PATH"
    mv -f "$jar.new" "$jar"
    rm -f .raptr-java
    geyser
    echo "Installed."
    exit 0
fi

versions=$(get "$api") || fail "PurpurMC can't be reached right now. Reinstall to try again."
version="${MINECRAFT_VERSION:-latest}"
if [ -z "$version" ] || [ "$version" = latest ]; then
    version=$(jq -r '.versions[-1]' <<<"$versions")
elif ! jq -e --arg v "$version" 'any(.versions[]; . == $v)' <<<"$versions" >/dev/null; then
    fail "Purpur has no Minecraft $version. Set Version to latest, or to a version Purpur has, such as $(jq -r '.versions[-1]' <<<"$versions")."
fi
builds=$(get "$api/$version") || fail "PurpurMC can't be reached right now. Reinstall to try again."
build="${BUILD_NUMBER:-latest}"
if [ -z "$build" ] || [ "$build" = latest ]; then
    build=$(jq -r '.builds.latest' <<<"$builds")
elif ! jq -e --arg b "$build" 'any(.builds.all[]; . == $b)' <<<"$builds" >/dev/null; then
    fail "Purpur has no build $build for Minecraft $version. Set Build to latest, or to one of its builds, such as $(jq -r '.builds.latest' <<<"$builds")."
fi
info=$(get "$api/$version/$build") || fail "PurpurMC can't be reached right now. Reinstall to try again."
[ "$(jq -r '.result' <<<"$info")" = SUCCESS ] || fail "Purpur build $build for Minecraft $version failed to build upstream. Choose another build."
sum=$(jq -r '.md5' <<<"$info")

# The Java version that Minecraft version needs, from Mojang.
java=8
if manifest=$(get https://piston-meta.mojang.com/mc/game/version_manifest_v2.json); then
    meta_url=$(jq -r --arg v "$version" '.versions[] | select(.id == $v) | .url' <<<"$manifest")
    if [ -n "$meta_url" ] && meta=$(get "$meta_url"); then
        java=$(jq -r '.javaVersion.majorVersion // 8' <<<"$meta")
    fi
fi

if [ -f "$jar" ] && [ "$(md5sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Purpur $version build $build is already installed."
else
    echo "Downloading Purpur $version build $build"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$api/$version/$build/download"
    [ "$(md5sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match PurpurMC's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
geyser
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed Purpur $version build $build. It needs Java $java or newer."
