#!/bin/bash
# Minecraft: Velocity. Downloads the chosen Velocity build from PaperMC
# and checks it against PaperMC's checksum. Settings and plugins are never
# touched, and the jar is only replaced once the new one checks out.
project=velocity
name=Velocity
jar="${SERVER_JARFILE:-velocity.jar}"
want_version="${VELOCITY_VERSION:-latest}"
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

api="https://fill.papermc.io/v3/projects/$project"
if [ -n "${custom_url:-}" ]; then
    install_jar "$custom_url" none "" "the server jar from the download link"
    jar_java > .raptr-java
    echo "Installed the jar from the download link. It needs Java $(cat .raptr-java) or newer."
    exit 0
fi

versions=$(get "$api/versions") || fail "PaperMC can't be reached right now. Reinstall to try again."
version="${want_version:-latest}"
build="${BUILD_NUMBER:-latest}"
stable() { get "$api/versions/$1/builds?channel=STABLE" | jq -c '.[0] // empty'; }
if [ "$version" = latest ]; then
    # The newest version PaperMC still supports with a stable build, or,
    # for a project it no longer develops, its newest one.
    build_json=""
    for v in $(jq -r '(.versions | map(select(.version.support.status == "SUPPORTED"))) as $s | (if ($s | length) > 0 then $s else .versions end)[] | .version.id' <<<"$versions"); do
        if [ "$build" = latest ]; then
            build_json=$(stable "$v") || true
        else
            build_json=$(get "$api/versions/$v/builds/$build" 2>/dev/null) || true
        fi
        if [ -n "$build_json" ]; then version=$v; break; fi
    done
    [ -n "$build_json" ] || fail "PaperMC has no stable $name build to install right now. Reinstall to try again later."
else
    jq -e --arg v "$version" 'any(.versions[]; .version.id == $v)' <<<"$versions" >/dev/null ||
        fail "$name has no version $version. Set Version to latest, or to one $name has, such as $(jq -r '.versions[0].version.id' <<<"$versions")."
    if [ "$build" = latest ]; then
        build_json=$(stable "$version") || true
        if [ -z "$build_json" ]; then
            build_json=$(get "$api/versions/$version/builds/latest") || fail "PaperMC can't be reached right now. Reinstall to try again."
            echo "$name $version has no stable build, so this is an experimental one."
        fi
    else
        build_json=$(get "$api/versions/$version/builds/$build" 2>/dev/null) ||
            fail "$name has no build $build for version $version. Set Build to latest, or to one of its builds."
    fi
fi

id=$(jq -r '.id' <<<"$build_json")
dl=$(jq -c '.downloads."server:default" // .downloads.application // empty' <<<"$build_json")
[ -n "$dl" ] || fail "$name $version build $id has no server jar. Choose another build."
url=$(jq -r .url <<<"$dl")
sha=$(jq -r .checksums.sha256 <<<"$dl")
java=$(jq -r --arg v "$version" '.versions[] | select(.version.id == $v) | .version.java.version.minimum // 8' <<<"$versions")
install_jar "$url" sha256 "$sha" "$name $version build $id"
echo "$java" > .raptr-java
# Waterfall's and Travertine's commands (glist, send, alert...) are modules
# they'd download from a link PaperMC has retired, so they come from here.
while IFS=$'\t' read -r mod murl msha; do
    mkdir -p modules
    if [ -f "modules/$mod.jar" ] && [ "$(sum sha256 "modules/$mod.jar")" = "$msha" ]; then continue; fi
    curl -fsSL --retry 3 -A "$ua" -o "modules/$mod.jar.new" "$murl"
    [ "$(sum sha256 "modules/$mod.jar.new")" = "$msha" ] || { rm -f "modules/$mod.jar.new"; fail "The $mod module didn't match PaperMC's checksum. Reinstall to try again."; }
    mv -f "modules/$mod.jar.new" "modules/$mod.jar"
done < <(jq -r '.downloads | to_entries[] | select(.key | startswith("module:")) | [(.key | ltrimstr("module:")), .value.url, .value.checksums.sha256] | @tsv' <<<"$build_json")
# Velocity fills in the rest of its settings on its first start.
[ -s velocity.toml ] || printf 'bind = "0.0.0.0:%s"\n' "${SERVER_PORT:-25565}" > velocity.toml
echo "Installed Velocity $version build $id. It needs Java $java or newer."
