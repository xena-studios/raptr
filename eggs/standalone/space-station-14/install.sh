#!/bin/bash
# Space Station 14: downloads a server build from the build manifest (Space
# Wizards' by default, or a fork's) and checks it against the manifest's
# SHA-256. The database, config and logs are never touched; the server's
# files are replaced only once the new build is downloaded and unpacked.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT

manifest_url="${BUILD_MANIFEST:-https://wizards.cdn.spacestation14.com/fork/wizards/manifest}"
manifest=$(curl -fsSL -A "$ua" "$manifest_url") || fail "The build manifest at $manifest_url can't be reached right now. Reinstall to try again."
jq -e '.builds | type == "object"' <<<"$manifest" >/dev/null 2>&1 || fail "$manifest_url isn't a Space Station 14 build manifest."

case "$(uname -m)" in
    x86_64) platform=linux-x64 ;;
    aarch64) platform=linux-arm64 ;;
    *) fail "Space Station 14 has no server for this CPU." ;;
esac

want="${SS14_VERSION:-latest}"
if [ "$want" = latest ]; then
    version=$(jq -r --arg p "$platform" '[.builds | to_entries[] | select(.value.server[$p])] | sort_by(.value.time) | last | .key // empty' <<<"$manifest")
    [ -n "$version" ] || fail "The manifest has no server build for $platform."
else
    version=$(jq -r --arg v "$want" '[.builds | keys[] | select(startswith($v))] | if length == 1 then .[0] else empty end' <<<"$manifest")
    [ -n "$version" ] || fail "The manifest has no build $want (or more than one starts with it). Set Version to latest, or to a build's full commit hash."
fi
url=$(jq -r --arg v "$version" --arg p "$platform" '.builds[$v].server[$p].url // empty' <<<"$manifest")
sum=$(jq -r --arg v "$version" --arg p "$platform" '.builds[$v].server[$p].sha256 // empty | ascii_downcase' <<<"$manifest")
[ -n "$url" ] || fail "Build $version has no server for $platform."

if [ -f Robust.Server ] && [ "$(cat .raptr-version 2>/dev/null)" = "$version $platform" ]; then
    echo "Space Station 14 build ${version:0:12} is already installed."
else
    mkdir -p "$build/x"
    echo "Downloading Space Station 14 build ${version:0:12} ($platform)"
    curl -fsSL -A "$ua" -o "$build/server.zip" "$url" || fail "The download failed. Reinstall to try again."
    if [ -n "$sum" ]; then
        [ "$(sha256sum "$build/server.zip" | cut -d' ' -f1)" = "$sum" ] || fail "The download didn't match the manifest's checksum. Reinstall to try again."
    fi
    unzip -q "$build/server.zip" -d "$build/x"
    # The server's settings are its own after the first install.
    if [ -f server_config.toml ]; then rm -f "$build/x/server_config.toml"; fi
    # Files the last build had and this one doesn't are removed; nothing else.
    (cd "$build/x" && find . -type f | sort) > "$build/files"
    if [ -f .raptr-files ]; then
        comm -23 <(sort .raptr-files) "$build/files" | while read -r f; do rm -f -- "$f"; rmdir -p --ignore-fail-on-non-empty "$(dirname "$f")" 2>/dev/null || true; done
    fi
    cp -a "$build/x/." .
    mv -f "$build/files" .raptr-files
    chmod +x Robust.Server
    echo "$version $platform" > .raptr-version
fi
echo "Installed Space Station 14 build ${version:0:12}."
