#!/bin/bash
# PHP: clones the app's Git repository, if one is set. Files already in the
# server's folder are never deleted or overwritten; an empty folder gets a
# placeholder page in public/ to show the server works.
set -euo pipefail
cd /mnt/server

clone() {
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

if [ -n "${GIT_ADDRESS:-}" ]; then
    clone
elif [ -z "$(ls -A)" ]; then
    mkdir -p public
    cat > public/index.php <<'EOF'
<?php
// A placeholder: upload your site into this folder (public/), or set a Git repository and reinstall.
echo "PHP " . PHP_VERSION . " is running. Upload your site into the public folder.";
EOF
    echo "No Git repository set: upload your site into public/, then start the server."
else
    echo "No Git repository set: starting the files that are here."
fi
mkdir -p php.d
echo "Installed."
