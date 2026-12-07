#!/bin/bash
# Minecraft: Leaf. Downloads the Leaf build for the chosen Minecraft version
# from Leaf's download API and checks it against the published checksum.
# Worlds, plugins and settings are never touched, and the jar is only
# replaced once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server

api=https://api.leafmc.one/v2/projects/leaf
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

project=$(get "$api") || fail "Leaf's download site can't be reached right now. Reinstall to try again."
newest=$(jq -r '.versions[]' <<<"$project" | sort -V | tail -n 1)
version="${MINECRAFT_VERSION:-}"
build="${BUILD_NUMBER:-latest}"
if [ -z "$version" ] || [ "$version" = latest ]; then
    version=$newest
fi
jq -e --arg v "$version" 'any(.versions[]; . == $v)' <<<"$project" >/dev/null ||
    fail "Leaf has no Minecraft $version. Set Version to latest, or to a version Leaf has, such as $newest."

builds=$(get "$api/versions/$version/builds") || fail "Leaf's download site can't be reached right now. Reinstall to try again."
if [ "$build" = latest ]; then
    # The newest build Leaf calls stable, or else its newest build.
    build_json=$(jq -c '[.builds[] | select(.channel == "default")] | max_by(.build) // empty' <<<"$builds")
    if [ -z "$build_json" ]; then
        build_json=$(jq -c '.builds | max_by(.build) // empty' <<<"$builds")
        [ -n "$build_json" ] || fail "Leaf has no build for Minecraft $version yet. Reinstall to try again later."
        echo "Leaf has no stable build for Minecraft $version yet, so this is an experimental one."
    fi
else
    build_json=$(jq -c --argjson b "$build" '.builds[] | select(.build == $b)' <<<"$builds")
    [ -n "$build_json" ] || fail "Leaf has no build $build for Minecraft $version. Set Build to latest, or to one of its builds."
fi

id=$(jq -r '.build' <<<"$build_json")
name=$(jq -r '.downloads.primary.name' <<<"$build_json")
sum=$(jq -r '.downloads.primary.sha256' <<<"$build_json")
url="$api/versions/$version/builds/$id/downloads/$name"
# Minecraft 26.1 and newer need Java 25; Leaf's 1.21 builds need Java 21.
case "$version" in 1.*) java=21 ;; *) java=25 ;; esac

if [ -f "$jar" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Leaf $version build $id is already installed."
else
    echo "Downloading Leaf $version build $id"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    [ "$(sha256sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match Leaf's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
# Leaf's loader stops on its first start to let the owner check its
# settings when they don't exist yet; an empty file skips that, and the
# loader fills in its defaults. An existing file is left as it is.
if [ ! -e config/leaf-loader.yml ]; then
    mkdir -p config
    echo "# Leaf's loader settings. Leaf fills in the defaults when the server starts." > config/leaf-loader.yml
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed Leaf $version build $id. It needs Java $java or newer."
