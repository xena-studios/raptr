#!/bin/bash
# Minecraft: Velocity-CTD. Downloads the chosen Velocity-CTD build from its
# GitHub releases and checks it against GitHub's checksum. Settings and
# plugins are never touched, and the jar is only replaced once the new one
# has downloaded and checked out.
set -euo pipefail
cd /mnt/server

repo=GemstoneGG/Velocity-CTD
ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-velocity.jar}"
fail() { echo "$1"; exit 1; }
# Velocity-CTD's own default settings, from inside the jar, when there are
# none yet. The Panel creates an empty velocity.toml to set the port before
# the first start, which the proxy would refuse; a non-empty one is the
# owner's and is left as it is.
default_config() {
    [ -s velocity.toml ] && return 0
    # In the server's folder: the install's /tmp is small.
    local tmp=/mnt/server/.raptr-build
    rm -rf "$tmp" && mkdir -p "$tmp"
    trap 'rm -rf /mnt/server/.raptr-build' EXIT
    if unzip -p "$jar" default-velocity.toml > "$tmp/velocity.toml" 2>/dev/null && [ -s "$tmp/velocity.toml" ] ||
        { unzip -p "$jar" 'jar-in-jar/velocity-proxy-*.jar' > "$tmp/proxy.jar" 2>/dev/null &&
          unzip -p "$tmp/proxy.jar" default-velocity.toml > "$tmp/velocity.toml" 2>/dev/null && [ -s "$tmp/velocity.toml" ]; }; then
        mv -f "$tmp/velocity.toml" velocity.toml
        echo "Wrote Velocity-CTD's default settings to velocity.toml."
    else
        echo "This jar has no default settings, so the proxy writes velocity.toml on its first start."
        [ -e velocity.toml ] && [ ! -s velocity.toml ] && rm -f velocity.toml
    fi
    rm -rf "$tmp"
}

if [ -n "${DL_PATH:-}" ]; then
    echo "Downloading the proxy jar from $DL_PATH"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$DL_PATH"
    mv -f "$jar.new" "$jar"
    default_config
    echo "Installed."
    exit 0
fi

build="${BUILD_NUMBER:-latest}"
# The bootstrap jar, which Velocity-CTD recommends (not the fatjar): it
# downloads the proxy's libraries on first start and checks each one.
# Builds before it shipped one have a single proxy jar named -all.
jar_name='^(velocity-ctd-[0-9][^/]*|velocity-proxy-[^/]*-all)\.jar$'
# GitHub releases through the installer's gh-release (GitHub's API has a low
# anonymous limit), checked against GitHub's SHA-256.
if [ "$build" = latest ]; then want=latest; else want="build-$build"; fi
if ! tag=$(gh-release tag "$repo" "$want" 2>&1); then
    case "$tag" in
    *"has no release"* | *"no releases"*) fail "Velocity-CTD has no build $build. Set Build to latest, or to one of its builds on its GitHub releases page." ;;
    *) fail "GitHub can't be reached right now. Reinstall to try again." ;;
    esac
fi
id=${tag#build-}
assets=$(gh-release assets "$repo" "$tag") || fail "GitHub can't be reached right now. Reinstall to try again."
read -r name sum < <(re="$jar_name" awk '$1 ~ ENVIRON["re"] { print; exit }' <<<"$assets") || true
[ -n "${name:-}" ] || fail "Velocity-CTD build $id has no proxy jar to download. Set Build to latest, or to another build."

if [ "$sum" != - ] && [ -f "$jar" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; then
    echo "Velocity-CTD build $id is already installed."
else
    echo "Downloading Velocity-CTD build $id"
    # gh-release replaces the jar only once the new one has arrived and checked out.
    gh-release download "$repo" "$tag" "$name" "$jar" || fail "The download failed or didn't match GitHub's checksum. Reinstall to try again."
    [ "$sum" != - ] || echo "GitHub has no checksum for this older build, so it couldn't be checked."
fi
default_config
echo "Installed Velocity-CTD build $id."
