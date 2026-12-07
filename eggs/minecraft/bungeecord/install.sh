#!/bin/bash
# Minecraft: BungeeCord. Downloads the chosen BungeeCord build from its
# official build server. Settings and plugins are never touched, and the
# jar is only replaced once the new one has downloaded whole.
jar="${SERVER_JARFILE:-bungeecord.jar}"
custom_url="${DL_PATH:-}"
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

ci=https://ci.md-5.net/job/BungeeCord
if [ -n "${custom_url:-}" ]; then
    install_jar "$custom_url" none "" "the server jar from the download link"
else
    build="${BUNGEE_VERSION:-latest}"
    case "$build" in latest|lastStableBuild) build=lastStableBuild ;; lastSuccessfulBuild) ;; *[!0-9]*|"") fail "Version is latest or a BungeeCord build number, such as 1900." ;; esac
    info=$(get "$ci/$build/api/json?tree=number,result,artifacts%5BrelativePath%5D") ||
        fail "BungeeCord has no build $build. Set Version to latest, or to one of its build numbers."
    [ "$(jq -r .result <<<"$info")" = SUCCESS ] || fail "BungeeCord build $build didn't build successfully. Choose another build."
    number=$(jq -r .number <<<"$info")
    jq -e 'any(.artifacts[]; .relativePath == "bootstrap/target/BungeeCord.jar")' <<<"$info" >/dev/null ||
        fail "BungeeCord build $number has no server jar. Choose another build."
    # md_5's builds publish no checksum: the jar is checked to be whole, and
    # the build number is kept so a reinstall doesn't download it again.
    if [ -f "$jar" ] && [ "$(cat .raptr-build 2>/dev/null)" = "$number" ]; then
        echo "BungeeCord build $number is already installed."
    else
        install_jar "$ci/$number/artifact/bootstrap/target/BungeeCord.jar" none "" "BungeeCord build $number"
        echo "$number" > .raptr-build
    fi
fi
java=$(jar_java)
echo "$java" > .raptr-java
echo "Installed BungeeCord${number:+ build $number}. It needs Java $java or newer."
