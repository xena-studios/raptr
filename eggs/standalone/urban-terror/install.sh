#!/bin/bash
# Urban Terror. Installs the chosen Urban Terror release from FrozenSand's
# own update service, the way its updater does, checking every file against
# FrozenSand's checksums. Only files that changed are downloaded, and they
# replace the old ones only once all have arrived. server.cfg, mapcycle.txt
# and your own maps are never touched.
set -euo pipefail
cd /mnt/server
api=https://www.urbanterror.info/api/updaterv4/
ua="raptr-installer (+https://raptr.dev)"
fail() { echo "$1"; exit 1; }
build=/mnt/server/.raptr-build
trap 'rm -rf "$build"' EXIT
rm -rf "$build" && mkdir -p "$build/new"

# ask <query> <version id> <download server>: the service's answer, as XML.
ask() {
    curl -fsSL --retry 3 -A "$ua" -X POST -d platform=Linux64 -d "query=$1" -d password= -d "version=$2" \
        -d engine=1 -d "server=$3" -d updaterVersion=4.0.3 "$api"
}
info=$(ask versionInfo -1 -1) || fail "Urban Terror's update service can't be reached right now. Reinstall to try again."
# One "<id> <name>" line per release, newest first.
versions=$(tr -d '\r\n' <<<"$info" | grep -oE '<Version>.*</Version>' | sed 's#</Version>#&\n#g' |
    sed -nE 's#.*<VersionName>([^<]*)</VersionName><VersionNumber>([0-9]+)</VersionNumber>.*#\2 \1#p')
[ -n "$versions" ] || fail "Urban Terror's update service sent a release list this script can't read. Reinstall to try again later."
want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    read -r id name < <(head -n 1 <<<"$versions")
else
    read -r id name < <(awk -v v="$want" '$2 == v { print; exit }' <<<"$versions") || true
    [ -n "${id:-}" ] || fail "Urban Terror has no release $want. Set Version to latest, or to one of: $(awk '{ print $2 }' <<<"$versions" | tr '\n' ' ')"
fi
version=${name%% *}
# FrozenSand's download server.
srv=$(tr -d '\r\n' <<<"$info" | grep -oE '<Server>.*</Server>' | sed 's#</Server>#&\n#g' | sed -n 1p)
mirror=$(sed -nE 's#.*<ServerId>([0-9]+)</ServerId>.*#\1#p' <<<"$srv")
base=$(sed -nE 's#.*<ServerURL>([^<]*)</ServerURL>.*#\1#p' <<<"$srv")
[ -n "$mirror" ] && [ -n "$base" ] || fail "Urban Terror's update service listed no download server. Reinstall to try again later."

files=$(ask versionFiles "$id" "$mirror") || fail "Urban Terror's update service can't be reached right now. Reinstall to try again."
# One "<md5> <dir>/<name> <url>" line per file.
tr -d '\r\n' <<<"$files" | sed 's#</File>#&\n#g' | sed -nE 's#.*<File>(.*)</File>.*#\1#p' | while read -r f; do
    dir=$(sed -nE 's#.*<FileDir>([^<]*)</FileDir>.*#\1#p' <<<"$f")
    name=$(sed -nE 's#.*<FileName>([^<]*)</FileName>.*#\1#p' <<<"$f")
    md5=$(sed -nE 's#.*<FileMD5>([^<]*)</FileMD5>.*#\1#p' <<<"$f")
    url=$(grep -oE '<FileUrl>[^<]*</FileUrl>' <<<"$f" | tail -n 1 | sed -E 's#</?FileUrl>##g')
    case "$url" in http*) ;; *) url="${base%/}/$url" ;; esac
    printf '%s %s%s %s\n' "$md5" "$dir" "$name" "$url"
done > "$build/files"
[ -s "$build/files" ] || fail "Urban Terror's update service sent no files. Reinstall to try again later."

: > "$build/todo"
while read -r md5 path url; do
    case "$path" in /* | *..* | Quake3-UrT.*) continue ;; esac   # the game client isn't needed
    [ -n "$md5" ] || continue
    if [ ! -f "$path" ] || [ "$(md5sum "$path" | cut -d' ' -f1)" != "$md5" ]; then
        echo "$md5 $path $url" >> "$build/todo"
    fi
done < "$build/files"
total=$(wc -l < "$build/todo")
if [ "$total" -eq 0 ]; then
    echo "Urban Terror $version is already installed."
else
    echo "Downloading Urban Terror $version ($total files)"
    while read -r md5 path url; do
        mkdir -p "$build/new/$(dirname "$path")"
        curl -fsSL --retry 3 -A "$ua" -o "$build/new/$path" "$url" ||
            fail "The download of $path failed. Reinstall to try again."
        [ "$(md5sum "$build/new/$path" | cut -d' ' -f1)" = "$md5" ] ||
            fail "$path didn't match its checksum. Reinstall to try again."
    done < "$build/todo"
    cp -a "$build/new/." .
fi
chmod +x Quake3-UrT-Ded.x86_64

# Starting settings, from the game's examples, only when there are none.
[ -f q3ut4/server.cfg ] || cp q3ut4/server_example.cfg q3ut4/server.cfg
[ -f q3ut4/mapcycle.txt ] || cp q3ut4/mapcycle_example.txt q3ut4/mapcycle.txt
echo "Installed Urban Terror $version."
