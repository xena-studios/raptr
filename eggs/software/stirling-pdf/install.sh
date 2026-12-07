#!/bin/bash
# Stirling-PDF: downloads Stirling-PDF's jar with sign-in (and its web
# interface) from its GitHub releases, checked against GitHub's SHA-256. Settings, users
# and stored files (configs/, customFiles/, pipeline/) are never touched,
# and the jar is only replaced once the new one checks out.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

want="${VERSION:-latest}"
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag Stirling-Tools/Stirling-PDF "$want") || fail "Set Version to latest, or to a release such as 3.3.0, then reinstall."

if [ -f Stirling-PDF.jar ] && [ "$(cat .stirling-version 2>/dev/null)" = "$tag" ]; then
    echo "Stirling-PDF $tag is already installed."
else
    echo "Downloading Stirling-PDF $tag"
    gh-release download Stirling-Tools/Stirling-PDF "$tag" Stirling-PDF-with-login.jar Stirling-PDF.jar.new
    mv -f Stirling-PDF.jar.new Stirling-PDF.jar
    echo "$tag" > .stirling-version
fi
mkdir -p configs customFiles logs pipeline .tmp
echo "Installed Stirling-PDF $tag."
