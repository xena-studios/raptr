#!/bin/bash
# Java: clones the app's Git repository, if one is set. Files already in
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

if [ -n "${JAR_URL:-}" ]; then
    jar="${JARFILE:-app.jar}"
    case "$jar" in /*|*..*) echo "The jar file must be a path inside the server's folder."; exit 1 ;; esac
    echo "Downloading ${JAR_URL}"
    mkdir -p "$(dirname "$jar")"
    curl -fsSL --retry 3 -o "$jar.part" "$JAR_URL" || { rm -f "$jar.part"; echo "The jar couldn't be downloaded from ${JAR_URL}."; exit 1; }
    if ! unzip -tq "$jar.part" >/dev/null 2>&1; then
        rm -f "$jar.part"; echo "${JAR_URL} isn't a jar file."; exit 1
    fi
    mv -f "$jar.part" "$jar"
    echo "Installed ${jar}."
    exit 0
fi
echo "Installed."
