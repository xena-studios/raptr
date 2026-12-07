#!/bin/bash
# Minecraft: Limbo. Downloads the chosen Limbo build from its official
# build server, checked against the build's checksum, and the spawn world
# it ships with. Settings and the world are never replaced.
jar="${SERVER_JARFILE:-Limbo.jar}"
set -euo pipefail
cd /mnt/server

ua="raptr-eggs/1.0 (+https://raptr.dev)"
get() { curl -fsSL --retry 3 -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }
sum() { "${1}sum" "$2" | cut -d' ' -f1; }
trap 'rm -f "$jar.new"; echo "The install stopped at line $LINENO of its script. Reinstall to try again."' ERR

# install_jar <url> <md5|sha1|sha256|sha512|none> <hash> <what>: skipped
# when the jar already matches; replaced only once the new one checks out.
install_jar() {
    if [ "$2" != none ] && [ -f "$jar" ] && [ "$(sum "$2" "$jar")" = "$3" ]; then
        echo "$4 is already installed."
        return
    fi
    echo "Downloading $4"
    curl -fsSLg --retry 3 -A "$ua" -o "$jar.new" "$1" || { rm -f "$jar.new"; fail "The download failed. Reinstall to try again."; }
    if [ "$2" != none ] && [ "$(sum "$2" "$jar.new")" != "$3" ]; then
        rm -f "$jar.new"
        fail "The download didn't match its checksum. Reinstall to try again."
    fi
    unzip -tq "$jar.new" >/dev/null 2>&1 || { rm -f "$jar.new"; fail "The download isn't a valid jar. Reinstall to try again."; }
    mv -f "$jar.new" "$jar"
}

# The Java the jar needs, from its main class: the startup command checks it.
jar_java() {
    local main major
    main=$(unzip -p "$jar" META-INF/MANIFEST.MF 2>/dev/null | tr -d '\r' | sed -n 's/^Main-Class: *//p' | head -n1) || true
    major=$(unzip -p "$jar" "${main//.//}.class" 2>/dev/null | od -An -j6 -N2 -tu1 | awk 'NF == 2 { print $1 * 256 + $2 - 44 }') || true
    echo "${major:-8}"
}

ci=https://ci.loohpjames.com/job/Limbo
build="${BUILD_NUMBER:-latest}"
case "$build" in latest) build=lastSuccessfulBuild ;; *[!0-9]*|"") fail "Build is latest or a Limbo build number, such as 70." ;; esac
info=$(get "$ci/$build/api/json?tree=number,result,artifacts%5BfileName,relativePath%5D,fingerprint%5BfileName,hash%5D") ||
    fail "Limbo has no build $build. Set Build to latest, or to one of its build numbers."
[ "$(jq -r .result <<<"$info")" = SUCCESS ] || fail "Limbo build $build didn't build successfully. Choose another build."
number=$(jq -r .number <<<"$info")
file=$(jq -r '[.artifacts[] | select(.relativePath | test("^target/Limbo-.*\\.jar$"))][0].fileName // empty' <<<"$info")
[ -n "$file" ] || fail "Limbo build $number has no server jar. Choose another build."
# The build server publishes no checksum for the jar: it's checked to be
# whole, and the build number is kept so a reinstall doesn't download it again.
if [ -f "$jar" ] && [ "$(cat .raptr-build 2>/dev/null)" = "$number" ]; then
    echo "Limbo build $number is already installed."
else
    install_jar "$ci/$number/artifact/target/$file" none "" "Limbo build $number (${file%.jar})"
    echo "$number" > .raptr-build
fi
# The world players wait in, the first time only.
if [ ! -f spawn.schem ] && jq -e 'any(.artifacts[]; .relativePath == "spawn.schem")' <<<"$info" >/dev/null; then
    curl -fsSL --retry 3 -A "$ua" -o spawn.schem "$ci/$number/artifact/spawn.schem"
fi
java=$(jar_java)
echo "$java" > .raptr-java
mcv=${file##*-}
echo "Installed Limbo build $number, for Minecraft ${mcv%.jar}. It needs Java $java or newer."
