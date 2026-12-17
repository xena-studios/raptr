#!/usr/bin/env bash
# Checks the third-party images the eggs pin by digest (Pelican's yolks and steamcmd, as
# `ghcr.io/pelican-eggs/<image>:<tag>@sha256:…` in eggs/**/egg.yaml): every pinned digest
# must still be in its registry (an error when not: installs of those eggs would fail),
# and a tag that has moved on to a newer image is flagged (a warning: test the new
# digest, and pin it once it's two weeks old).
# Needs docker buildx. Usage: scripts/check-egg-images.sh [eggs folder]
set -euo pipefail

eggs="${1:-eggs}"
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
failed=0

# Tried three times: registries limit how often they're asked.
inspect() {
  local out try
  for try in 1 2 3; do
    if out=$(docker buildx imagetools inspect "$1" --format '{{json .Manifest}}' 2>&1); then
      printf '%s' "$out"
      return 0
    fi
    [[ "$out" == *"not found"* || "$out" == *"manifest unknown"* ]] && break
    sleep $((try * 10))
  done
  printf '%s' "$out"
  return 1
}

echo "## Pinned egg images" >> "$summary"
refs=$(grep -rhoE '[a-z0-9.-]+\.[a-z]+/[a-z0-9_./-]+:[A-Za-z0-9_.-]+@sha256:[0-9a-f]{64}' "$eggs" --include=egg.yaml | sort -u)
[[ -n "$refs" ]] || { echo "::error::No digest-pinned images found under $eggs"; exit 1; }

while read -r ref; do
  image_tag=${ref%@*}
  digest=${ref#*@}
  users=$(grep -rlF "$ref" "$eggs" --include=egg.yaml | wc -l | tr -d ' ')
  if ! manifest=$(inspect "$ref"); then
    if [[ "$manifest" == *"not found"* || "$manifest" == *"manifest unknown"* ]]; then
      echo "::error::$ref is gone from its registry ($users eggs use it)"
      echo "- $ref is gone ($users eggs)" >> "$summary"
    else
      echo "::error::couldn't check $ref (${manifest//$'\n'/ })"
    fi
    failed=1
    continue
  fi
  now=$(docker buildx imagetools inspect "$image_tag" --format '{{json .Manifest.Digest}}' 2>/dev/null | tr -d '"' || true)
  if [[ -n "$now" && "$now" != "$digest" ]]; then
    echo "::warning::$image_tag has moved on to $now; $users eggs pin $digest"
    echo "- $image_tag has moved on to $now ($users eggs pin the older one)" >> "$summary"
    continue
  fi
  echo "$image_tag: pinned digest is current ($users eggs)"
done <<< "$refs"

exit "$failed"
