#!/bin/bash
# Ollama: downloads the release for this CPU from GitHub, checked against its
# SHA-256, and keeps only what runs on the CPU (the GPU libraries are most of
# the download, and a server here has no GPU). Downloaded models (models/)
# are never touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Ollama has no build for this CPU ($(uname -m))." ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag ollama/ollama "$version") || exit 1
asset="ollama-linux-${arch}.tar.zst"
mkdir -p models

if [ -x ollama/bin/ollama ] && [ "$(cat ollama/.raptr-version 2>/dev/null)" = "$tag" ]; then
    echo "Ollama $tag is already installed."
    exit 0
fi
sum=$(gh-release assets ollama/ollama "$tag" | awk -v a="$asset" '$1 == a { print $2 }')
[ -n "$sum" ] || fail "Ollama $tag has no build for this CPU ($asset)."

work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work/new"
trap 'rm -rf "$work"' EXIT
echo "Downloading Ollama $tag. Only its CPU parts (about 70 MB of the 1.5 GB) are kept."
# The archive is unpacked as it arrives, so it never takes up the disk; it's
# checked against the release's SHA-256 before anything is replaced.
mkfifo "$work/pipe"
tar --zstd -x -C "$work/new" --exclude='lib/ollama/cuda_*' --exclude='lib/ollama/rocm*' --exclude='lib/ollama/vulkan*' < "$work/pipe" &
untar=$!
curl -fsSL --retry 3 -A "raptr-installer (+https://raptr.dev)" \
    "https://github.com/ollama/ollama/releases/download/$tag/$asset" | tee "$work/pipe" | sha256sum | cut -d' ' -f1 > "$work/sum" ||
    fail "The download of Ollama $tag failed. Reinstall to try again."
wait "$untar" || fail "Ollama $tag's archive couldn't be unpacked. Reinstall to try again."
if [ "$sum" = - ]; then
    echo "GitHub shows no SHA-256 for $asset, so it wasn't checked."
elif [ "$(cat "$work/sum")" != "$sum" ]; then
    fail "Ollama $tag's download doesn't match its SHA-256. Reinstall to try again."
fi
[ -x "$work/new/bin/ollama" ] || fail "Ollama $tag's archive has no bin/ollama."

echo "$tag" > "$work/new/.raptr-version"
rm -rf ollama.old
[ ! -e ollama ] || mv ollama ollama.old
mv "$work/new" ollama
rm -rf ollama.old
echo "Installed Ollama $tag."
