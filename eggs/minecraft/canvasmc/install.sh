#!/bin/bash
# Minecraft: CanvasMC. Downloads the CanvasMC build for the chosen Minecraft
# version from CanvasMC. CanvasMC publishes no checksums, so the jar is
# checked to be a whole, readable archive before it's used. Worlds, plugins
# and settings are never touched, and the jar is only replaced once the new
# one checks out.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-server.jar}"
get() { curl -fsSL --retry 3 -A "$ua" -H "Accept: application/json" "$1"; }
fail() { echo "$1"; exit 1; }

all=$(get "https://canvasmc.io/api/v2/builds?project=canvas") || fail "CanvasMC can't be reached right now. Reinstall to try again."
# Successful builds of known Minecraft versions, newest first.
builds=$(jq -c '[.builds[] | select(.result == "SUCCESS" and .channelVersion != "unknown")] | sort_by(-.buildNumber)' <<<"$all")
version="${MC_VERSION:-latest}"
build="${CANVAS_BUILD:-latest}"
[ -n "$version" ] || version=latest
[ -n "$build" ] || build=latest

if [ "$build" != latest ]; then
    info=$(jq -c --argjson b "$build" 'first(.[] | select(.buildNumber == $b)) // empty' <<<"$builds")
    [ -n "$info" ] || fail "CanvasMC has no successful build $build. Set Build to latest, or to one of its builds."
    if [ "$version" != latest ] && [ "$(jq -r '.channelVersion' <<<"$info")" != "$version" ]; then
        fail "CanvasMC build $build is for Minecraft $(jq -r '.channelVersion' <<<"$info"), not $version. Set Build to latest, or to a build for $version."
    fi
elif [ "$version" = latest ]; then
    info=$(jq -c '.[0] // empty' <<<"$builds")
    [ -n "$info" ] || fail "CanvasMC has no build to install right now. Reinstall to try again later."
else
    info=$(jq -c --arg v "$version" 'first(.[] | select(.channelVersion == $v)) // empty' <<<"$builds")
    [ -n "$info" ] || fail "CanvasMC has no Minecraft $version. Set Version to latest, or to a version CanvasMC has, such as $(jq -r '.[0].channelVersion' <<<"$builds")."
fi
version=$(jq -r '.channelVersion' <<<"$info")
id=$(jq -r '.buildNumber' <<<"$info")
url=$(jq -r '.downloadUrl' <<<"$info")

# The Java version that Minecraft version needs, from Mojang (CanvasMC
# itself needs 21 or newer).
java=21
if manifest=$(get https://piston-meta.mojang.com/mc/game/version_manifest_v2.json); then
    meta_url=$(jq -r --arg v "$version" '.versions[] | select(.id == $v) | .url' <<<"$manifest")
    if [ -n "$meta_url" ] && meta=$(get "$meta_url"); then
        java=$(jq -r '.javaVersion.majorVersion // 21' <<<"$meta")
        [ "$java" -ge 21 ] || java=21
    fi
fi

if [ -f "$jar" ] && [ "$(cat .raptr-canvasmc 2>/dev/null)" = "$version $id" ]; then
    echo "CanvasMC $version build $id is already installed."
else
    echo "Downloading CanvasMC $version build $id"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$url"
    unzip -tqq "$jar.new" >/dev/null 2>&1 || { rm -f "$jar.new"; fail "The download is incomplete or damaged. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
    echo "$version $id" > .raptr-canvasmc
fi
# The Java version it needs, which the startup command checks.
echo "$java" > .raptr-java
echo "Installed CanvasMC $version build $id. It needs Java $java or newer."
