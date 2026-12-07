#!/bin/bash
# Wine. Downloads and unpacks a Windows server's files from a link, if one
# is set; otherwise the files are uploaded by hand. Unpacking adds and
# replaces the archive's own files only: nothing else is deleted.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

if [ -z "${DOWNLOAD_URL:-}" ]; then
    echo "No download link set: upload the server's files, then set its program and start it."
    exit 0
fi
case "$DOWNLOAD_URL" in https://* | http://*) ;; *) fail "The download link must start with https:// or http://." ;; esac
dir="${INSTALL_DIR:-.}"
case "$dir" in /* | *..*) fail "The install folder must be inside the server's folder." ;; esac
mkdir -p "$dir"

build=/mnt/server/.raptr-build
rm -rf "$build"
mkdir -p "$build"
trap 'rm -rf "$build"' EXIT
name="${DOWNLOAD_URL%%\?*}"
name="${name##*/}"
echo "Downloading $name"
curl -fsSL --retry 3 -o "$build/download" "$DOWNLOAD_URL" || fail "The download failed. Check the link, then reinstall."
case "$(file -b "$build/download")" in
Zip*) unzip -oq "$build/download" -d "$dir" ;;
gzip*) tar -xzf "$build/download" -C "$dir" ;;
XZ*) tar -xJf "$build/download" -C "$dir" ;;
bzip2*) tar -xjf "$build/download" -C "$dir" ;;
Zstandard*) tar --zstd -xf "$build/download" -C "$dir" ;;
*tar\ archive*) tar -xf "$build/download" -C "$dir" ;;
*) mv "$build/download" "$dir/${name:-download}"; echo "Saved $name as it is (not an archive)." ;;
esac
echo "Installed the files from $name."
