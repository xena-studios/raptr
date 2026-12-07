#!/bin/bash
# Alertmanager: downloads the release for the chosen version from GitHub
# (checked against GitHub's checksum). alertmanager.yml and the data folder
# (silences, notification log) are never touched; only the alertmanager and
# amtool programs are replaced, once the new ones have arrived.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }
case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Alertmanager has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
tag=latest
if [ "$want" != latest ]; then tag="v${want#v}"; fi
tag=$(gh-release tag prometheus/alertmanager "$tag") || fail "Alertmanager has no version $want. Set Version to latest, or to a release such as 0.35.0, then reinstall."
version="${tag#v}"

if [ -x alertmanager ] && ./alertmanager --version 2>&1 | grep -q "version $version "; then
    echo "Alertmanager $version is already installed."
else
    echo "Downloading Alertmanager $version"
    gh-release download prometheus/alertmanager "$tag" "alertmanager-$version.linux-$arch.tar.gz" "$work/am.tar.gz"
    tar -xzf "$work/am.tar.gz" -C "$work" --strip-components=1
    [ -x "$work/alertmanager" ] || fail "The download isn't Alertmanager. Reinstall to try again."
    mv -f "$work/amtool" amtool
    mv -f "$work/alertmanager" alertmanager
fi

mkdir -p data
if [ ! -f alertmanager.yml ]; then
    cat > alertmanager.yml <<'YML'
# Alertmanager's settings: https://prometheus.io/docs/alerting/latest/configuration/
# Add receivers (email, Slack, webhooks...) and route alerts to them.
route:
  receiver: "none"
  group_by: ["alertname"]

receivers:
  # Alerts are received and shown, but sent nowhere, until you add a receiver.
  - name: "none"
YML
fi
echo "Installed Alertmanager $version."
