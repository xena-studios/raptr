#!/bin/bash
# Minecraft: DivineMC. Downloads the DivineMC build for the chosen Minecraft
# version from BX Team's download API and checks it against the published
# checksum. Worlds, plugins and settings are never touched, and the jar is
# only replaced once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server

api=https://api.bxteam.org/v1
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

project=$(get "$api/projects/divinemc") || fail "DivineMC's download site can't be reached right now. Reinstall to try again."
newest=$(jq -r '.latest' <<<"$project")
version="${MINECRAFT_VERSION:-}"
build="${BUILD_NUMBER:-latest}"
if [ -z "$version" ] || [ "$version" = latest ]; then
    version=$newest
fi
jq -e --arg v "$version" 'any(.versions[]; . == $v)' <<<"$project" >/dev/null ||
    fail "DivineMC has no Minecraft $version. Set Version to latest, or to a version DivineMC has, such as $newest."

info=$(get "$api/builds/divinemc/$version") || fail "DivineMC's download site can't be reached right now. Reinstall to try again."
if [ "$build" = latest ]; then
    # The newest stable build, or else the newest beta one.
    build_json=$(jq -c '[.builds.items[] | select(.channel == "stable")] | max_by(.build) // empty' <<<"$info")
    if [ -z "$build_json" ]; then
        build_json=$(jq -c '.builds.items | max_by(.build) // empty' <<<"$info")
        [ -n "$build_json" ] || fail "DivineMC has no build for Minecraft $version yet. Reinstall to try again later."
        echo "DivineMC has no stable build for Minecraft $version yet, so this is a beta one."
    fi
else
    build_json=$(get "$api/builds/divinemc/$version/$build" 2>/dev/null) ||
        fail "DivineMC has no build $build for Minecraft $version. Set Build to latest, or to one of its builds."
fi

id=$(jq -r '.build' <<<"$build_json")
url=$(jq -r '.downloads.application.url' <<<"$build_json")
sum=$(jq -r '.downloads.application.sha256' <<<"$build_json")
java=$(jq -r '.java_min // 21' <<<"$info")

if [ -f "$jar" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "DivineMC $version build $id is already installed."
else
    echo "Downloading DivineMC $version build $id"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    [ "$(sha256sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match DivineMC's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed DivineMC $version build $id. It needs Java $java or newer."
