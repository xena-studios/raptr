#!/bin/bash
# Memos: downloads Memos from its GitHub releases, checked against GitHub's
# SHA-256. The data folder (memos, attachments, the database) is never
# touched.
set -euo pipefail
cd /mnt/server
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
fail() { echo "$1"; exit 1; }

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "Memos has no build for this CPU ($(uname -m))." ;;
esac

want="${VERSION:-latest}"
want="${want#v}"
tag=$(gh-release tag usememos/memos "$want") || fail "Set Version to latest, or to a release such as 26.11.1, then reinstall."
version="${tag#v}"

if [ -x memos ] && [ "$(cat .memos-version 2>/dev/null)" = "$tag" ]; then
    echo "Memos $version is already installed."
else
    echo "Downloading Memos $version"
    gh-release download usememos/memos "$tag" "memos_${version}_linux_${arch}.tar.gz" "$work/memos.tar.gz"
    tar -xzf "$work/memos.tar.gz" -C "$work" memos
    install -m 0755 "$work/memos" memos.new
    mv -f memos.new memos
    echo "$tag" > .memos-version
fi
mkdir -p data .memos-config
# Memos' declarative configuration, written at every start from Open
# sign-ups: it owns only that switch, so every other setting stays the
# admin's to change in Memos.
cat > .memos-config.template <<'JSON'
{
  "instanceSettings": [
    { "name": "instance/settings/GENERAL", "generalSetting": { "disallowUserRegistration": @CLOSED@ } }
  ],
  "lifecycle": [
    { "resource": "instance/settings/GENERAL", "ignoreChanges": ["generalSetting.customProfile", "generalSetting.disallowPasswordAuth", "generalSetting.disallowChangeUsername", "generalSetting.disallowChangeNickname", "generalSetting.weekStartDayOffset", "generalSetting.additionalStyle", "generalSetting.additionalScript"] }
  ]
}
JSON
echo "Installed Memos $version."
