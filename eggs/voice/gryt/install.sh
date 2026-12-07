#!/bin/bash
# Gryt: downloads the self-hosted bundle for the chosen version from GitHub
# and checks its checksum. Your settings (config.env), the data folder
# (messages, uploads) and the session secret are never touched.
set -euo pipefail
cd /mnt/server
# Downloads unpack in a folder in the server's (the install's /tmp is
# small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
rm -rf .raptr-new
fail() { echo "$1"; exit 1; }
case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "This server's CPU ($(uname -m)) isn't supported." ;;
esac
put_release() {
    local new=$1 e; shift
    local keep=" $* "
    if [ -f .raptr-files ]; then
        while IFS= read -r e; do
            if [ -n "$e" ] && [ ! -e "$new/$e" ] && [ "${keep#* "$e" }" = "$keep" ]; then rm -rf -- "./$e"; fi
        done < .raptr-files
    fi
    : > .raptr-files.new
    while IFS= read -r e; do
        if [ "${keep#* "$e" }" != "$keep" ] && [ -e "./$e" ]; then
            if [ -d "$new/$e" ]; then cp -rn "$new/$e/." "./$e/" || true; fi
        else
            rm -rf -- "./$e"
            mv "$new/$e" "./$e"
        fi
        echo "$e" >> .raptr-files.new
    done < <(find "$new" -mindepth 1 -maxdepth 1 -printf '%f\n')
    mv -f .raptr-files.new .raptr-files
    rm -rf "$new"
}

[ "$arch" = amd64 ] || fail "Gryt is only built for x86-64 CPUs, and this server is $arch."
want="${GRYT_VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag Gryt-chat/server "$tag") || fail "Set Version to latest, or to a release such as 1.12.0, then reinstall."
version="${tag#v}"
name="gryt-server-linux-x64-v$version.zip"

if [ -f server/package.json ] && [ "$(jq -r .version server/package.json)" = "$version" ]; then
    echo "Gryt $version is already installed."
else
    echo "Downloading Gryt $version"
    gh-release download Gryt-chat/server "$tag" "$name" $work/gryt.zip
    unzip -q $work/gryt.zip -d $work/gryt
    mv $work/gryt/gryt-server-linux-x64 .raptr-new
    rm -rf $work/gryt $work/gryt.zip .raptr-new/*.bat .raptr-new/*.sh
    chmod +x .raptr-new/gryt_sfu
    put_release .raptr-new config.env
fi
mkdir -p data
echo "Installed Gryt $version."
