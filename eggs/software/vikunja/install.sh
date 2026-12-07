#!/bin/bash
# Vikunja: downloads Vikunja (with its web interface built in) from its
# GitHub releases, checked against GitHub's and Vikunja's SHA-256, and
# writes a first config.yml with a secret of its own. The database,
# attachments and an existing config.yml are never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Vikunja has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
[ "$want" = latest ] || want="v${want#v}"
tag=$(gh-release tag go-vikunja/vikunja "$want") || fail "Set Version to latest, or to a release such as 2.8.0, then reinstall."

if [ -x vikunja ] && [ "$(cat .vikunja-version 2>/dev/null)" = "$tag" ]; then
    echo "Vikunja $tag is already installed."
else
    echo "Downloading Vikunja $tag"
    bin="vikunja-$tag-linux-$arch"
    gh-release download go-vikunja/vikunja "$tag" "$bin-full.zip" "$work/vikunja.zip"
    unzip -qo "$work/vikunja.zip" -d "$work/v"
    [ "$(sha256sum "$work/v/$bin" | cut -d' ' -f1)" = "$(cut -d' ' -f1 "$work/v/$bin.sha256")" ] ||
        fail "The download didn't match Vikunja's checksum. Reinstall to try again."
    install -m 0755 "$work/v/$bin" vikunja.new
    mv -f vikunja.new vikunja
    echo "$tag" > .vikunja-version
fi

mkdir -p files
# A first configuration: SQLite in the server's folder and a secret for
# sign-ins made here, so sessions survive restarts. The port, sign-ups
# and address come from the server's settings at every start.
if [ ! -f config.yml ]; then
    secret=$(head -c 48 /dev/urandom | base64 | tr -d '/+=\n' | head -c 48)
    cat > config.yml <<YAML
# Vikunja's settings: https://vikunja.io/docs/config-options
service:
  secret: "$secret"
  rootpath: "/home/container"
  timezone: "UTC"
database:
  type: "sqlite"
  path: "/home/container/vikunja.db"
files:
  basepath: "/home/container/files"
sentry:
  enabled: false
  frontendenabled: false
YAML
    chmod 600 config.yml
    echo "Wrote a first config.yml."
fi
echo "Installed Vikunja $tag."
