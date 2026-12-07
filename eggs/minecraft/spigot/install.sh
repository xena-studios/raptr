#!/bin/bash
# Minecraft: Spigot. SpigotMC only publishes its server as source, so this
# builds it with SpigotMC's BuildTools, on the Java it asks for (Eclipse
# Temurin, checked against Adoptium's checksum). Worlds, plugins and
# settings are never touched, and the jar is only replaced once the new
# one has built.
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
jar="${SERVER_JARFILE:-server.jar}"
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }

if [ -n "${DL_PATH:-}" ]; then
    echo "Downloading the server jar from $DL_PATH"
    curl -fsSL --retry 3 -A "$ua" -o "$jar.new" "$DL_PATH"
    mv -f "$jar.new" "$jar"
    rm -f .raptr-java .raptr-spigot
    echo "Installed."
    exit 0
fi

version="${DL_VERSION:-latest}"
[ -n "$version" ] || version=latest
info=$(get "https://hub.spigotmc.org/versions/$version.json" 2>/dev/null) || {
    get "https://hub.spigotmc.org/versions/latest.json" >/dev/null || fail "SpigotMC can't be reached right now. Reinstall to try again."
    fail "Spigot has no Minecraft $version. Set Version to latest, or to a Minecraft version Spigot builds, such as 1.21.4."
}
build=$(jq -r '.name' <<<"$info")
# SpigotMC's builds are reproducible, and it publishes the jar's SHA-256
# (builds from before 2023 don't have one).
sum=$(jq -r '.hashes.Spigot // empty' <<<"$info")

# The Java versions this build supports, as class file versions (52 is
# Java 8). Builds older than the field are Java 8.
min=$(jq -r '(.javaVersions[0] // 52) - 44' <<<"$info")
max=$(jq -r '(.javaVersions[1] // 52) - 44' <<<"$info")
jdk=""
for v in 25 21 17 11 8; do
    if [ "$v" -ge "$min" ] && [ "$v" -le "$max" ]; then jdk=$v; break; fi
done
[ -n "$jdk" ] || jdk=$max

# The same build is already installed: nothing to do.
read -r had_version had_build had_mc 2>/dev/null < .raptr-spigot || true
if [ -f "$jar" ] && { { [ -n "$sum" ] && [ "$(sha256sum "$jar" | cut -d' ' -f1)" = "$sum" ]; } || [ "${had_version:-} ${had_build:-}" = "$version $build" ]; }; then
    echo "$min" > .raptr-java
    echo "Spigot ${had_mc:-$version} (SpigotMC build $build) is already installed."
    exit 0
fi

case "$(uname -m)" in
    x86_64) arch=x64 ;;
    aarch64) arch=aarch64 ;;
    *) fail "Spigot can't be built on this CPU ($(uname -m))." ;;
esac

# The JDK and the build need about 1 GB, more than the install's small
# /tmp holds, so they go in a folder in the server's, removed at the end.
work=/mnt/server/.raptr-build
rm -rf "$work"
mkdir -p "$work/tmp"
trap 'rm -rf "$work"' EXIT
cd "$work"

echo "Downloading Java $jdk to build Spigot with"
temurin=$(get "https://api.adoptium.net/v3/assets/latest/$jdk/hotspot?architecture=$arch&image_type=jdk&os=linux&vendor=eclipse") ||
    fail "Adoptium can't be reached right now. Reinstall to try again."
link=$(jq -r '.[0].binary.package.link' <<<"$temurin")
jdksum=$(jq -r '.[0].binary.package.checksum' <<<"$temurin")
curl -fsSL --retry 3 -A "$ua" -o jdk.tar.gz "$link"
[ "$(sha256sum jdk.tar.gz | cut -d' ' -f1)" = "$jdksum" ] || fail "The Java download didn't match Adoptium's checksum. Reinstall to try again."
mkdir jdk
tar -xzf jdk.tar.gz -C jdk --strip-components=1
rm jdk.tar.gz
export JAVA_HOME="$work/jdk" PATH="$work/jdk/bin:$PATH"
# BuildTools runs Maven and the decompiler as Java programs of their own,
# so each gets a share of the memory instead of the default quarter.
export JAVA_TOOL_OPTIONS="-XX:MaxRAMPercentage=40.0 -Djava.io.tmpdir=$work/tmp" HOME="$work"

echo "Downloading BuildTools"
curl -fsSL --retry 3 -A "$ua" -o BuildTools.jar https://hub.spigotmc.org/jenkins/job/BuildTools/lastSuccessfulBuild/artifact/target/BuildTools.jar ||
    fail "SpigotMC's BuildTools can't be downloaded right now. Reinstall to try again."

echo "Building Spigot $version (SpigotMC build $build). This takes a few minutes."
if ! java -jar BuildTools.jar --rev "$version" --output-dir "$work/out" --final-name spigot.jar > build.log 2>&1; then
    tail -n 30 build.log
    fail "BuildTools couldn't build Spigot $version (the end of its log is above). It needs at least 1.5 GB of memory; give the server more, then reinstall."
fi
[ -f out/spigot.jar ] || { tail -n 30 build.log; fail "BuildTools finished without a Spigot jar. Reinstall to try again."; }
if [ -n "$sum" ] && [ "$(sha256sum out/spigot.jar | cut -d' ' -f1)" != "$sum" ]; then
    fail "The jar BuildTools built doesn't match SpigotMC's checksum. Reinstall to try again."
fi

# BuildTools says which Minecraft version "latest" was.
mc=$(grep -o 'minecraftVersion=[^,)]*' build.log | head -n 1 | cut -d= -f2) || true
[ -n "$mc" ] || mc=$version

cd /mnt/server
mv -f "$work/out/spigot.jar" "$jar"
echo "$version $build $mc" > .raptr-spigot
# The Java version it needs, which the startup command checks.
echo "$min" > .raptr-java
echo "Installed Spigot $mc (SpigotMC build $build). It needs Java $min or newer."
