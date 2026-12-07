#!/bin/bash
# Lua: clones the app's Git repository, if one is set. Files already in
# the server's folder are never deleted or overwritten.
set -euo pipefail
cd /mnt/server

clone() {
    if [ -z "${GIT_ADDRESS:-}" ]; then
        echo "No Git repository set: upload your app's files, then start the server."
        return 0
    fi
    local url="${GIT_ADDRESS}"
    case "$url" in *.git) ;; *) url="$url.git" ;; esac
    if [ -n "${GIT_USERNAME:-}" ] && [ -n "${GIT_TOKEN:-}" ]; then
        url="https://${GIT_USERNAME}:${GIT_TOKEN}@${url#https://}"
    fi
    if [ -d .git ]; then
        echo "The repository is already here: pulling the latest changes."
        git pull --ff-only
    elif [ -n "$(ls -A)" ]; then
        echo "The folder already has files and isn't a Git repository, so nothing was cloned."
    else
        GIT_TERMINAL_PROMPT=0 git clone --depth 1 ${GIT_BRANCH:+--branch "$GIT_BRANCH"} "$url" . || {
            echo "The repository couldn't be cloned: check its address, and the username and access token for a private one."
            exit 1
        }
    fi
}

clone

# Luvit: luvi (the runtime) from its GitHub releases, then lit and luvit
# built with it from lit.luvit.io, as luvit's own get-lit.sh does.
want="${VERSION:-latest}"
versions=$(curl -fsSL --retry 3 https://lit.luvit.io/packages/luvit/luvit) || { echo "Luvit's package list couldn't be fetched."; exit 1; }
if [ "$want" = latest ]; then
    want=$(jq -r 'keys[]' <<<"$versions" | sort -V | tail -n 1)
elif ! jq -e --arg v "$want" 'has($v)' <<<"$versions" >/dev/null; then
    echo "Luvit ${want} doesn't exist: see https://lit.luvit.io/packages/luvit/luvit for the versions."
    exit 1
fi
if [ -x luvit ] && [ "$(./luvit --version 2>/dev/null | head -n 1)" = "luvit version: ${want}" ]; then
    echo "Luvit ${want} is already installed."
else
    case "$(uname -m)" in
        x86_64) arch=x86_64 ;;
        aarch64|arm64) arch=aarch64 ;;
        *) echo "Luvit has no build for $(uname -m)."; exit 1 ;;
    esac
    luvi=$(gh-release tag luvit/luvi latest) || exit 1
    lit=$(curl -fsSL --retry 3 https://lit.luvit.io/packages/luvit/lit | jq -r 'keys[]' | sort -V | tail -n 1)
    work=/mnt/server/.raptr-build
    rm -rf "$work"
    mkdir -p "$work"
    trap 'rm -rf "$work"' EXIT
    export HOME="$work"
    gh-release download luvit/luvi "$luvi" "luvi-Linux-${arch}-luajit-regular" "$work/luvi"
    chmod +x "$work/luvi"
    curl -fsSL --retry 3 -o "$work/lit.zip" "https://lit.luvit.io/packages/luvit/lit/v${lit}.zip"
    (cd "$work" && ./luvi lit.zip -- make lit.zip lit luvi >/dev/null && ./lit make "lit://luvit/luvit@${want}" luvit luvi >/dev/null)
    mv -f "$work/lit" "$work/luvit" .
    export HOME=/mnt/server
    echo "Installed Luvit ${want} (luvi ${luvi#v}, lit ${lit})."
fi

