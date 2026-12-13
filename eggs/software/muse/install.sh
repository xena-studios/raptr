#!/bin/bash
# Muse: downloads the chosen release from GitHub, with the FFmpeg and yt-dlp
# it plays music with (both checked against their checksums). The data
# folder (settings, cache) and .env are never touched. Its dependencies are
# installed when the server starts, for the Node.js version it runs.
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
download() {
    curl -fsSL -o "$2.part" "$1" || { rm -f "$2.part"; fail "The download failed ($1). Reinstall to try again."; }
    if [ -n "${3:-}" ] && [ "$(sha256sum "$2.part" | cut -d' ' -f1)" != "$3" ]; then
        rm -f "$2.part"; fail "The download didn't match its checksum. Reinstall to try again."
    fi
    mv -f "$2.part" "$2"
}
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

want="${VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag museofficial/muse "$tag") || fail "Set Version to latest, or to a release such as 2.12.0, then reinstall."
version="${tag#v}"

if [ -f package.json ] && [ "$(jq -r .version package.json)" = "$version" ] && [ -d src ]; then
    echo "Muse $version is already installed."
else
    echo "Downloading Muse $version"
    download "https://github.com/museofficial/muse/archive/refs/tags/$tag.tar.gz" $work/muse.tar.gz
    mkdir .raptr-new
    tar -xzf $work/muse.tar.gz -C .raptr-new --strip-components=1
    rm -rf $work/muse.tar.gz .raptr-new/.github .raptr-new/Dockerfile .raptr-new/.dockerignore
    put_release .raptr-new data
fi
mkdir -p bin data

# FFmpeg: the newest release build for Linux.
ff=https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/latest
case "$arch" in amd64) ffa=linux64 ;; arm64) ffa=linuxarm64 ;; esac
sums=$(curl -fsSL "$ff/checksums.sha256") || fail "FFmpeg's builds can't be reached right now. Reinstall to try again."
line=$(grep -E "  ffmpeg-n[0-9.]+-latest-$ffa-gpl-[0-9.]+\.tar\.xz$" <<<"$sums" | sort -V -k2 | tail -n1)
[ -n "$line" ] || fail "There's no FFmpeg build for this CPU ($arch) right now. Reinstall to try again later."
ffsum="${line%% *}"; ffname="${line##* }"
if [ -x bin/ffmpeg ] && [ "$(cat bin/.ffmpeg 2>/dev/null)" = "$ffsum" ]; then
    echo "FFmpeg is up to date."
else
    echo "Downloading FFmpeg (${ffname%.tar.xz})"
    download "$ff/$ffname" $work/ffmpeg.tar.xz "$ffsum"
    mkdir $work/ffmpeg
    tar -xJf $work/ffmpeg.tar.xz -C $work/ffmpeg --strip-components=2 --wildcards '*/bin/ffmpeg' '*/bin/ffprobe'
    mv -f $work/ffmpeg/ffmpeg $work/ffmpeg/ffprobe bin/
    echo "$ffsum" > bin/.ffmpeg
    rm -rf $work/ffmpeg $work/ffmpeg.tar.xz
fi

# yt-dlp: the newest release.
case "$arch" in amd64) yta='yt-dlp_linux' ;; arm64) yta='yt-dlp_linux_aarch64' ;; esac
yt=https://github.com/yt-dlp/yt-dlp/releases/latest/download
ytsum=$(curl -fsSL "$yt/SHA2-256SUMS" | awk -v n="$yta" '$2 == n { print $1 }') || true
[ -n "$ytsum" ] || fail "yt-dlp's releases can't be reached right now. Reinstall to try again."
if [ -x bin/yt-dlp ] && [ "$(sha256sum bin/yt-dlp | cut -d' ' -f1)" = "$ytsum" ]; then
    echo "yt-dlp is up to date."
else
    echo "Downloading yt-dlp"
    download "$yt/$yta" bin/yt-dlp "$ytsum"
    chmod +x bin/yt-dlp
fi
echo "Installed Muse $version."
