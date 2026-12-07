#!/bin/bash
# ntfy: downloads the ntfy server from its GitHub releases, checked
# against GitHub's SHA-256. server.yml, the users, the message cache and
# attachments are never touched.
set -euo pipefail
cd /mnt/server
# Downloads unpack in a folder in the server's (the install's /tmp is
# small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) echo "ntfy has no build for this CPU ($(uname -m))."; exit 1 ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag binwiederhier/ntfy "$version") || exit 1
name="ntfy_${tag#v}_linux_${arch}"

if [ -x ntfy ] && [ "$(cat .ntfy-version 2>/dev/null)" = "$tag" ]; then
    echo "ntfy $tag is already installed."
else
    echo "Downloading ntfy $tag."
    gh-release download binwiederhier/ntfy "$tag" "$name.tar.gz" $work/ntfy.tar.gz
    tar -xzf $work/ntfy.tar.gz -C $work "$name/ntfy"
    install -m 0755 "$work/$name/ntfy" ntfy.new
    mv -f ntfy.new ntfy
    echo "$tag" > .ntfy-version
fi

if [ ! -f server.yml ]; then
    cat > server.yml <<'YML'
# ntfy's settings: https://docs.ntfy.sh/config/
# The port, address, default access, admin login and the files below are
# set by the server's settings, which win over this file.
behind-proxy: false
YML
fi
echo "Installed ntfy $tag."
