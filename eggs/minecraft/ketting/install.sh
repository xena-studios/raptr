#!/bin/bash
# Minecraft: Ketting. Downloads Ketting's launcher (checked against its
# published checksum) and has it install Ketting for the chosen Minecraft
# version. The server then starts what was installed, without updating
# itself. Worlds, mods, plugins and settings are never touched.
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

jar="${SERVER_JAR_FILE:-server.jar}"
unreachable="Ketting can't be reached right now. Reinstall to try again."
meta=$(get https://repo.kettingpowered.org/Ketting-Server-Releases/org/kettingpowered/server/forge/maven-metadata.xml) || fail "$unreachable"
# Ketting's builds are Minecraft-Forge-Ketting (1.20.1-47.4.22-0.6.1).
builds=$(grep -o '<version>[^<]*</version>' <<<"$meta" | sed -e 's/<[^>]*>//g')
newest=$(grep -o '<release>[^<]*</release>' <<<"$meta" | sed -e 's/<[^>]*>//g')
mc="${GAME_VERSION:-latest}"
if [ "$mc" = latest ]; then
    mc=${newest%%-*}
else
    grep -q "^$mc-" <<<"$builds" ||
        fail "Ketting has no Minecraft $mc. Set Game version to latest, or to one of $(cut -d- -f1 <<<"$builds" | sort -uV | paste -sd, | sed 's/,/, /g')."
fi
build=$(grep "^$mc-" <<<"$builds" | sort -V | tail -n 1)

repo=https://repo.kettingpowered.org/Ketting/org/kettingpowered/kettinglauncher
launchers=$(get "$repo/maven-metadata.xml") || fail "$unreachable"
tag="${TAG_VERSION:-latest}"
tag=${tag#v}
if [ "$tag" = latest ]; then
    tag=$(grep -o '<release>[^<]*</release>' <<<"$launchers" | sed -e 's/<[^>]*>//g')
else
    grep -q "<version>$tag</version>" <<<"$launchers" ||
        fail "Ketting's launcher has no version $tag. Set Launcher version to latest, or to one of its versions."
fi
sum=$(get "$repo/$tag/kettinglauncher-$tag.jar.sha256") || fail "$unreachable"
if matches "$jar" "sha256:$sum"; then
    echo "Ketting's launcher $tag is already here."
else
    echo "Downloading Ketting's launcher $tag"
    fetch "$repo/$tag/kettinglauncher-$tag.jar" "$jar" "sha256:$sum"
fi

# The launcher installs Ketting (Forge and its libraries) for the version,
# and the server then starts whatever it installed.
echo "Installing Ketting $build. This takes a minute or two."
mkdir -p .raptr-installer
log=.raptr-installer/installer-output.log
if ! HOME="$PWD/.raptr-installer" java -XX:MaxRAMPercentage=75.0 -Djava.io.tmpdir="$PWD/.raptr-installer" -jar "$jar" -minecraftVersion "$mc" -installOnly -noui -nologo -daul >"$log" 2>&1 ||
    ! grep -q "Successfully installed Ketting" "$log"; then
    grep -v 'Loading libs' "$log" | tail -n 20
    fail "Ketting's launcher couldn't install Ketting $build (its last lines are above). Reinstall to try again."
fi
need=$(java_for "$mc")
most=$(java_most "$mc")
write_java "$need" "$most"
echo "Installed Ketting $build for Minecraft $mc. It runs on $(java_text "$need" "$most")."
