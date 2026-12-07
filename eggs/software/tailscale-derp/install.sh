#!/bin/bash
# Tailscale DERP: builds derper, Tailscale's relay server, from Tailscale's
# source at the chosen release, with the newest Go from go.dev (checked
# against its SHA-256). The key (derper.json) and certificates are never
# touched.
set -euo pipefail
cd /mnt/server
fail() { echo "$1"; exit 1; }
ua="raptr-installer (+https://raptr.dev)"
# Go and its build cache live in the server's folder while building (the
# install's /tmp is small), removed when the script ends.
work=/mnt/server/.raptr-build
rm -rf "$work" && mkdir -p "$work"
trap 'chmod -R u+w "$work" 2>/dev/null; rm -rf "$work"' EXIT

case "$(uname -m)" in
    x86_64) arch=amd64 ;;
    aarch64) arch=arm64 ;;
    *) fail "derper can't be built for this CPU ($(uname -m))." ;;
esac

# Tailscale's releases, from Go's module proxy.
want="${VERSION:-latest}"
if [ "$want" = latest ]; then
    tag=$(curl -fsSL -A "$ua" https://proxy.golang.org/tailscale.com/@latest | jq -r .Version) ||
        fail "Go's module proxy can't be reached right now. Reinstall to try again."
else
    tag="v${want#v}"
    code=$(curl -sSL -A "$ua" -o /dev/null -w '%{http_code}' "https://proxy.golang.org/tailscale.com/@v/$tag.info") ||
        fail "Go's module proxy can't be reached right now. Reinstall to try again."
    [ "$code" = 200 ] || fail "Tailscale has no release $tag. Set Version to latest, or to a release such as 1.104.7, then reinstall."
fi

if [ -x derper ] && [ "$(cat .derper-version 2>/dev/null)" = "$tag" ]; then
    echo "derper $tag is already installed."
else
    go=$(curl -fsSL -A "$ua" 'https://go.dev/dl/?mode=json' |
        jq -r --arg a "$arch" '.[0] as $r | $r.files[] | select(.os == "linux" and .arch == $a and .kind == "archive") | "\($r.version) \(.filename) \(.sha256)"') ||
        fail "go.dev can't be reached right now. Reinstall to try again."
    read -r gover gofile gosum <<<"$go"
    echo "Downloading $gover to build with."
    curl -fsSL -A "$ua" -o "$work/$gofile" "https://go.dev/dl/$gofile"
    echo "$gosum  $work/$gofile" | sha256sum -c --quiet - || fail "The Go download doesn't match its checksum. Reinstall to try again."
    tar -xzf "$work/$gofile" -C "$work"
    rm -f "$work/$gofile"
    echo "Building derper $tag."
    mkdir -p "$work/tmp"
    # Two build jobs, so the build fits in about 1 GiB of memory.
    env -u GOFLAGS PATH="$work/go/bin:$PATH" HOME="$work" GOPATH="$work/gopath" GOCACHE="$work/cache" GOTMPDIR="$work/tmp" \
        GOTOOLCHAIN=auto CGO_ENABLED=0 GOBIN="$work/bin" \
        go install -p 2 -trimpath -ldflags=-s "tailscale.com/cmd/derper@$tag"
    install -m 0755 "$work/bin/derper" derper.new
    mv -f derper.new derper
    echo "$tag" > .derper-version
fi
mkdir -p certs
echo "Installed derper $tag."
