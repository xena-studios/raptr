#!/usr/bin/env bash
# CI: installs the compiler rust-toolchain.toml pins, with the minimal profile and only
# the components and targets this job needs, and makes it the job's toolchain.
#
# rust-toolchain.toml lists every release target. Left to itself, rustup adds all of
# them (and the file's components) on the first cargo call; with RUSTUP_TOOLCHAIN set
# to the same version, it uses the toolchain as installed here instead.
#
# Usage: scripts/rust-toolchain.sh [--component <name>]... [<target>]...
# The runner's own target is always there.
set -euo pipefail

cd "$(dirname "$0")/.."
channel="$(sed -n 's/^channel *= *"\([^"]*\)".*/\1/p' rust-toolchain.toml)"
if [ -z "$channel" ]; then
  echo "::error::rust-toolchain.toml has no channel"
  exit 1
fi

args=(--profile minimal --no-self-update)
while [ $# -gt 0 ]; do
  case "$1" in
    --component)
      args+=(--component "$2")
      shift 2
      ;;
    *)
      args+=(--target "$1")
      shift
      ;;
  esac
done

rustup toolchain install "$channel" "${args[@]}"
echo "RUSTUP_TOOLCHAIN=$channel" >> "${GITHUB_ENV:?this is for CI}"
RUSTUP_TOOLCHAIN="$channel" rustc --version
