#!/bin/bash
# Type-checks the workspace for Windows and Linux from macOS (or any host), so code
# behind `#[cfg(windows)]` / `#[cfg(target_os = "linux")]` can't silently break.
#
#   scripts/check-cross.sh            # both targets
#   scripts/check-cross.sh windows    # or: linux
#
# Checking never links, but build scripts still call a C compiler, archiver and
# resource compiler for the target. Those are replaced (for the target only, through
# `CC_<target>` and friends) by a stub that just creates the file it was asked for, so
# no cross toolchain is needed. Nothing built here runs. Runs clippy, so warnings in
# platform-specific code fail too.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

toolchain="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)"
targets=()
case "${1:-all}" in
    windows) targets=(x86_64-pc-windows-msvc) ;;
    linux) targets=(x86_64-unknown-linux-gnu) ;;
    all) targets=(x86_64-pc-windows-msvc x86_64-unknown-linux-gnu) ;;
    *) echo "usage: $0 [windows|linux]"; exit 2 ;;
esac

installed="$(rustup target list --installed --toolchain "$toolchain")"
for target in "${targets[@]}"; do
    if ! grep -qx "$target" <<<"$installed"; then
        rustup target add --toolchain "$toolchain" "$target"
    fi
done

# The stub: finds the output path in the usual flag spellings (cc/clang `-o out`,
# MSVC `-Fo`/`/Fo`, `lib`/`link` `-out:`, `ar crs out.a`, `rc /fo out`, `llvm-rc`)
# and creates an empty file there.
stubs="$root/target/cross/stubs"
mkdir -p "$stubs"
cat >"$stubs/stub" <<'STUB'
#!/bin/bash
out=""
prev=""
for arg in "$@"; do
    case "$prev" in
        -o|/fo|-fo|/Fo|-Fo) out="$arg" ;;
    esac
    case "$arg" in
        -Fo?*|/Fo?*) out="${arg:3}" ;;
        -out:*|/out:*|-OUT:*|/OUT:*) out="${arg#*:}" ;;
        *.a|*.lib) [ -z "$out" ] && [ "$prev" != "-o" ] && out="$arg" ;;
    esac
    prev="$arg"
done
for arg in "$@"; do
    # `cc -E` (compiler detection) wants something on stdout.
    [ "$arg" = "-E" ] && { echo ""; exit 0; }
    # embed-resource asks the resource compiler what it is; answer like llvm-rc.
    [ "$arg" = "/?" ] && { echo "OVERVIEW: LLVM Resource Converter (stub) /no-preprocess"; exit 0; }
done
[ -n "$out" ] && { mkdir -p "$(dirname "$out")"; : >"$out"; }
exit 0
STUB
chmod +x "$stubs/stub"

# raptr-desktop is left out: Tauri needs the real GTK/WebKit libraries for Linux, which
# a stub compiler can't provide. CI builds it on every OS.
export CARGO_TARGET_DIR="$root/target/cross"
export RUST_FONTCONFIG_DLOPEN=1
export PKG_CONFIG_ALLOW_CROSS=1

status=0
for target in "${targets[@]}"; do
    env_target="${target//-/_}"
    echo "==> $target"
    if ! env \
        "CC_$env_target=$stubs/stub" \
        "CXX_$env_target=$stubs/stub" \
        "AR_$env_target=$stubs/stub" \
        "RC_$env_target=$stubs/stub" \
        cargo +"$toolchain" clippy --workspace --exclude raptr-desktop --all-targets --locked --target "$target" -- -D warnings; then
        status=1
    fi
done
exit $status
