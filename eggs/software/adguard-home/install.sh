#!/bin/bash
# AdGuard Home: downloads AdGuard Home from its GitHub releases, checked
# against GitHub's SHA-256, and writes a starting AdGuardHome.yaml if there's
# none (the admin account is added when the server first starts). An
# existing configuration and the data folder are never touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) echo "AdGuard Home has no build for this CPU ($(uname -m))."; exit 1 ;;
esac

version="${VERSION:-latest}"
[ "$version" = latest ] || version="v${version#v}"
# gh-release says why when the release doesn't exist or GitHub can't be reached.
tag=$(gh-release tag AdguardTeam/AdGuardHome "$version") || exit 1

if [ -x adguardhome ] && [ "$(cat .adguardhome-version 2>/dev/null)" = "$tag" ]; then
    echo "AdGuard Home $tag is already installed."
else
    echo "Downloading AdGuard Home $tag."
    gh-release download AdguardTeam/AdGuardHome "$tag" "AdGuardHome_linux_${arch}.tar.gz" "$work/agh.tar.gz"
    tar -xzf "$work/agh.tar.gz" -C "$work"
    install -m 0755 "$work/AdGuardHome/AdGuardHome" adguardhome.new
    mv -f adguardhome.new adguardhome
    echo "$tag" > .adguardhome-version
fi

if [ ! -f AdGuardHome.yaml ]; then
    # The ports are set at every start from the server's allocation and DNS
    # port. users stays empty until the first start adds the admin.
    cat > AdGuardHome.yaml <<'YAML'
http:
  address: 0.0.0.0:3000
users: []
dns:
  bind_hosts:
    - 0.0.0.0
  port: 53
  upstream_dns:
    - https://dns10.quad9.net/dns-query
  bootstrap_dns:
    - 9.9.9.10
    - 149.112.112.10
    - 2620:fe::10
    - 2620:fe::fe:10
# The configuration format of AdGuard Home v0.107.80; newer releases update it.
schema_version: 34
YAML
    echo "Wrote a starting AdGuardHome.yaml."
fi
mkdir -p data
echo "Installed AdGuard Home $tag."
