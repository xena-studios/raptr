#!/bin/bash
# Minecraft: MohistMC. Downloads the Mohist, Youer or Banner build for the
# chosen Minecraft version from MohistMC and checks it against MohistMC's
# checksum. Worlds, mods, plugins and settings are never touched, and the
# jar is only replaced once the new one has downloaded and checked out.
set -euo pipefail
cd /mnt/server
# Installers work in a folder of the server's own (the install container's
# /tmp is small), removed however the script ends.
trap 'rm -rf .raptr-installer' EXIT

ua="raptr-eggs/1.0 (+https://raptr.dev)"
get() { curl -fsSL -A "$ua" "$1"; }
fail() { echo "$1"; exit 1; }
# True when version $1 is $2 or older.
older_or_same() { [ "$(printf '%s\n%s\n' "$1" "$2" | sort -V | head -n 1)" = "$1" ]; }
# Downloads $1 to $2 and checks it against $3, its published checksum
# (sha256:…, sha1:… or md5:…); a jar with none must at least be a whole
# zip. Only then is it put in place.
fetch() {
    curl -fsSL -A "$ua" -o "$2.new" "$1" || { rm -f "$2.new"; fail "The download from $1 failed. Reinstall to try again."; }
    if [ -n "${3:-}" ]; then
        if [ "$("${3%%:*}sum" "$2.new" | cut -d' ' -f1)" != "${3#*:}" ]; then
            rm -f "$2.new"
            fail "The download didn't match its published checksum. Reinstall to try again."
        fi
    elif [[ $2 == *.jar ]] && ! unzip -tq "$2.new" >/dev/null 2>&1; then
        rm -f "$2.new"
        fail "The download isn't a whole jar file. Reinstall to try again."
    fi
    mv -f "$2.new" "$2"
}
# True when file $1 has the checksum $2 (as fetch takes it).
matches() { [ -f "$1" ] && [ "$("${2%%:*}sum" "$1" | cut -d' ' -f1)" = "${2#*:}" ]; }
# The Java version Minecraft $1 needs, from Mojang's version list (8 for
# versions older than the list says).
java_for() {
    local url
    url=$(get https://piston-meta.mojang.com/mc/game/version_manifest_v2.json | jq -r --arg v "$1" '.versions[] | select(.id == $v) | .url') || true
    if [ -n "$url" ]; then get "$url" | jq -r '.javaVersion.majorVersion // 8' || echo 8; else echo 8; fi
}
# Writes the Java versions the server runs on to .raptr-java, which the
# startup command checks: the oldest, and for $2 the newest, if any.
write_java() {
    echo "$1${2:+ $2}" > .raptr-java
}
# The newest Java that Forge, and the servers built on Forge or on its
# launcher, run on for Minecraft $1: 8 before 1.13 (LaunchWrapper), 11
# before 1.17 (the old ModLauncher fails on Java 16's locked-down
# internals). Nothing for newer versions.
java_most() {
    [[ $1 == 1.* ]] || return 0
    if older_or_same "$1" 1.12.2; then echo 8
    elif older_or_same "$1" 1.16.5; then echo 11; fi
}
# How to say which Java it runs on.
java_text() {
    if [ -z "${2:-}" ]; then echo "Java $1 or newer"
    elif [ "$1" = "$2" ]; then echo "Java $1 only"
    else echo "Java $1 to $2"; fi
}

project="${PROJECT:-mohist}"
api="https://api.mohistmc.com/project/$project"
jar="${SERVER_JARFILE:-server.jar}"
unreachable="MohistMC can't be reached right now. Reinstall to try again."

if [ -n "${DL_PATH:-}" ]; then
    echo "Downloading the server jar from $DL_PATH"
    fetch "$DL_PATH" "$jar"
    rm -f .raptr-java
    echo "Installed the server jar from $DL_PATH."
    exit 0
fi

versions=$(get "$api/versions" | jq -r '.[].name' | sort -rV) || fail "$unreachable"
mc="${MC_VERSION:-latest}"
want="${BUILD_NUMBER:-latest}"
if [ "$mc" = latest ]; then
    # The version MohistMC built most recently: the one it maintains.
    newest=""
    for v in $versions; do
        b=$(get "$api/$v/builds") || fail "$unreachable"
        date=$(jq -r 'max_by(.id).build_date // empty' <<<"$b")
        if [ -n "$date" ] && [[ $date > $newest ]]; then newest=$date mc=$v builds=$b; fi
    done
    [ "$mc" != latest ] || fail "${project^} has no build to install right now. Reinstall to try again later."
else
    grep -qxF -- "$mc" <<<"$versions" ||
        fail "${project^} has no Minecraft $mc. Set Minecraft version to latest, or to one of $(sort -V <<<"$versions" | paste -sd, | sed 's/,/, /g')."
    builds=$(get "$api/$mc/builds") || fail "$unreachable"
fi

if [ "$want" = latest ]; then
    build=$(jq -c 'max_by(.id) // empty' <<<"$builds")
    [ -n "$build" ] || fail "${project^} has no build for Minecraft $mc yet. Set Minecraft version to latest, or to another version."
else
    build=$(jq -c --arg b "$want" '.[] | select((.id | tostring) == $b)' <<<"$builds")
    [ -n "$build" ] || fail "${project^} has no build $want for Minecraft $mc. Set Build to latest, or to one of its builds."
fi
id=$(jq -r .id <<<"$build")
sum=$(jq -r .file_sha256 <<<"$build")
if matches "$jar" "sha256:$sum"; then
    echo "${project^} $mc build $id is already installed."
else
    echo "Downloading ${project^} $mc build $id"
    fetch "$api/$mc/builds/$id/download" "$jar" "sha256:$sum"
fi
need=$(java_for "$mc")
most=$(java_most "$mc")
write_java "$need" "$most"
echo "Installed ${project^} $mc build $id. It downloads the rest of what it needs the first time it starts, and runs on $(java_text "$need" "$most")."
