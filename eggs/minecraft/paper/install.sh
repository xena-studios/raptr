#!/bin/bash
# Minecraft: Paper. Downloads the Paper build for the chosen Minecraft
# version from PaperMC and checks it against PaperMC's checksum. Worlds,
# plugins and settings are never touched, and the jar is only replaced
# once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server

api=https://fill.papermc.io/v3/projects/paper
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
build="${BUILD_NUMBER:-latest}"
if [ -z "$version" ] || [ "$version" = latest ]; then
    # The newest version PaperMC supports that has a stable build.
    build_json=""
    for v in $(jq -r '.versions[] | select(.version.support.status == "SUPPORTED") | .version.id' <<<"$versions"); do
        if [ "$build" = latest ]; then
            build_json=$(get "$api/versions/$v/builds?channel=STABLE" | jq -c '.[0] // empty') || true
        else
            build_json=$(get "$api/versions/$v/builds/$build") || true
        fi
        if [ -n "$build_json" ]; then version=$v; break; fi
    done
    [ -n "$build_json" ] || fail "PaperMC has no stable build to install right now. Reinstall to try again later."
else
    jq -e --arg v "$version" 'any(.versions[]; .version.id == $v)' <<<"$versions" >/dev/null ||
        fail "Paper has no Minecraft $version. Set Version to latest, or to a version Paper has, such as $(jq -r '.versions[0].version.id' <<<"$versions")."
    if [ "$build" = latest ]; then
        build_json=$(get "$api/versions/$version/builds?channel=STABLE" | jq -c '.[0] // empty') || true
        if [ -z "$build_json" ]; then
            build_json=$(get "$api/versions/$version/builds/latest") || fail "PaperMC can't be reached right now. Reinstall to try again."
            echo "Minecraft $version has no stable Paper build yet, so this is an experimental one."
        fi
    else
        build_json=$(get "$api/versions/$version/builds/$build") ||
            fail "Paper has no build $build for Minecraft $version. Set Build to latest, or to one of its builds."
    fi
fi

id=$(jq -r '.id' <<<"$build_json")
url=$(jq -r '.downloads."server:default".url' <<<"$build_json")
sum=$(jq -r '.downloads."server:default".checksums.sha256' <<<"$build_json")
java=$(jq -r --arg v "$version" '.versions[] | select(.version.id == $v) | .version.java.version.minimum // 8' <<<"$versions")

if [ -f "$jar" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Paper $version build $id is already installed."
else
    echo "Downloading Paper $version build $id"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    [ "$(sha256sum "$jar.new" | cut -d' ' -f1)" = "$sum" ] || { rm -f "$jar.new"; fail "The download didn't match PaperMC's checksum. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed Paper $version build $id. It needs Java $java or newer."
