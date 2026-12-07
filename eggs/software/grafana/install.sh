#!/bin/bash
# Grafana: downloads the release for the chosen version from Grafana Labs
# and checks its checksum, then installs the plugins asked for. Your
# settings (conf/custom.ini, conf/provisioning) and the data folder (the
# database, plugins) are never touched.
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

want="${GRAFANA_VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(gh-release tag grafana/grafana latest) || fail "GitHub can't be reached right now. Reinstall to try again."
    version="${tag#v}"
else
    version="${want#v}"
fi
base="https://dl.grafana.com/oss/release/grafana-$version.linux-$arch.tar.gz"
code=$(curl -sSL -o $work/grafana.sha256 -w '%{http_code}' "$base.sha256") || fail "Grafana Labs can't be reached right now. Reinstall to try again."
[ "$code" = 404 ] && fail "Grafana has no version $want. Set Version to latest, or to a release such as 12.3.0."
[ "$code" = 200 ] || fail "Grafana Labs can't be reached right now (HTTP $code). Reinstall to try again."
sum=$(cut -d' ' -f1 $work/grafana.sha256)

if [ -f VERSION ] && [ "$(cat VERSION)" = "$version" ] && [ -x bin/grafana ]; then
    echo "Grafana $version is already installed."
else
    echo "Downloading Grafana $version"
    download "$base" $work/grafana.tar.gz "$sum"
    mkdir .raptr-new
    tar -xzf $work/grafana.tar.gz -C .raptr-new --strip-components=1
    rm -f $work/grafana.tar.gz
    # Your settings carry over into the new conf folder.
    if [ -f conf/custom.ini ]; then cp -a conf/custom.ini .raptr-new/conf/; fi
    if [ -d conf/provisioning ]; then rm -rf .raptr-new/conf/provisioning; cp -a conf/provisioning .raptr-new/conf/; fi
    put_release .raptr-new data
fi

mkdir -p data/plugins
if [ ! -f conf/custom.ini ]; then
    cat > conf/custom.ini <<'EOF'
; Your Grafana settings: https://grafana.com/docs/grafana/latest/setup-grafana/configure-grafana/
; They override conf/defaults.ini, which a reinstall replaces, so make changes here.
; The port is set from the server's own port each time it starts.
[server]
http_port = 3000

[paths]
data = data
logs = data/log
plugins = data/plugins
EOF
fi

if [ -n "${GRAFANA_PLUGINS:-}" ]; then
    for p in $(tr ',' ' ' <<<"$GRAFANA_PLUGINS"); do
        echo "Installing the plugin $p"
        ./bin/grafana cli --homepath /mnt/server --pluginsDir /mnt/server/data/plugins plugins install "$p" >/dev/null ||
            fail "The plugin $p couldn't be installed. Check its name in Grafana's plugin catalog, then reinstall."
    done
fi
echo "Installed Grafana $version."
