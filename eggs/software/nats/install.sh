#!/bin/bash
# NATS: downloads nats-server from its GitHub releases, checked against
# GitHub's SHA-256. nats.conf and the JetStream data are never touched.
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
    *) echo "NATS has no build for this CPU ($(uname -m))."; exit 1 ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag nats-io/nats-server "$version") || exit 1
asset="nats-server-${tag}-linux-${arch}.tar.gz"

if [ -x nats-server ] && [ "$(cat .nats-version 2>/dev/null)" = "$tag" ]; then
    echo "NATS $tag is already installed."
else
    echo "Downloading NATS $tag."
    gh-release download nats-io/nats-server "$tag" "$asset" $work/nats.tar.gz
    tar -xzf $work/nats.tar.gz -C $work
    install -m 0755 "$work/nats-server-${tag}-linux-${arch}/nats-server" nats-server.new
    mv -f nats-server.new nats-server
    echo "$tag" > .nats-version
fi

if [ ! -f nats.conf ]; then
    cat > nats.conf <<'EOF'
# NATS configuration: https://docs.nats.io/running-a-nats-service/configuration
# The port, JetStream and the login are set by the server's settings.
server_name: nats
max_payload: 1MB
EOF
fi
mkdir -p data
echo "Installed NATS $tag."
