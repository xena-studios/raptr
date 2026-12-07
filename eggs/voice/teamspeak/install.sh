#!/bin/bash
# TeamSpeak 3: downloads the TeamSpeak 3 server for Linux from
# teamspeak.com (the x86-64 build, which ARM64 servers run through the image's Box64),
# checked against the published SHA-256 for the current version. The
# database, uploaded files, licence key and query allow lists are kept.
set -euo pipefail
cd /mnt/server
# Downloads unpack in a folder in the server's (the install's /tmp is
# small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

latest=$(curl -fsSL https://teamspeak.com/versions/server.json) || { echo "Couldn't reach teamspeak.com to look up the version. Try again in a few minutes."; exit 1; }
version="${TS_VERSION:-latest}"
sha=""
if [ "$version" = latest ] || [ "$version" = "$(echo "$latest" | jq -r .linux.x86_64.version)" ]; then
    version=$(echo "$latest" | jq -r .linux.x86_64.version)
    sha=$(echo "$latest" | jq -r .linux.x86_64.checksum)
fi
url="https://files.teamspeak-services.com/releases/server/$version/teamspeak3-server_linux_amd64-$version.tar.bz2"
if [ "$(curl -sIL -o /dev/null -w '%{http_code}' "$url")" != 200 ]; then
    echo "TeamSpeak 3 version $version doesn't exist: see https://teamspeak.com/en/downloads/#server."
    exit 1
fi

if [ -x ts3server ] && [ "$(cat .ts3-version 2>/dev/null)" = "$version" ]; then
    echo "TeamSpeak 3 $version is already installed."
else
    echo "Downloading TeamSpeak 3 $version."
    curl -fsSL -o $work/ts3.tar.bz2 "$url"
    if [ -n "$sha" ]; then
        echo "$sha  $work/ts3.tar.bz2" | sha256sum -c --quiet - || { echo "The download is damaged (checksum mismatch). Try again."; exit 1; }
    fi
    mkdir -p $work/ts3
    tar -xjf $work/ts3.tar.bz2 -C $work/ts3 --strip-components=1
    cp -a $work/ts3/. .
    echo "$version" > .ts3-version
fi
touch .ts3server_license_accepted
echo "Installed TeamSpeak 3 $version."
