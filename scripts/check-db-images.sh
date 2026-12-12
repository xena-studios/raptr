#!/usr/bin/env bash
# Checks the database images Raptr pins (crates/raptr-core/src/databases/versions.json,
# decision 0010): every pinned digest is still in its registry as a multi-arch index
# with amd64 and arm64 (an error when not), and says when a newer patch release of one
# of the versions is out (a warning: test it, and add it once it's two weeks old).
# Needs docker buildx, jq and curl.
set -euo pipefail

table="${1:-crates/raptr-core/src/databases/versions.json}"
summary="${GITHUB_STEP_SUMMARY:-/dev/null}"
failed=0

echo "## Database images" >> "$summary"
while read -r engine version image; do
  # Tried three times: registries limit how often they're asked.
  ok=""
  for try in 1 2 3; do
    if manifest=$(docker buildx imagetools inspect "$image" --format '{{json .Manifest}}' 2>&1); then
      ok=1
      break
    fi
    [[ "$manifest" == *"not found"* || "$manifest" == *"manifest unknown"* ]] && break
    sleep $((try * 20))
  done
  if [[ -z "$ok" ]]; then
    if [[ "$manifest" == *"not found"* || "$manifest" == *"manifest unknown"* ]]; then
      echo "::error::$engine $version: $image is gone from its registry"
      echo "- $image is gone" >> "$summary"
    else
      echo "::error::$engine $version: couldn't check $image (${manifest//$'\n'/ })"
    fi
    failed=1
    continue
  fi
  arches=$(jq -r '[.manifests[]?.platform | select(.os == "linux") | .architecture] | unique | join(",")' <<< "$manifest")
  for arch in amd64 arm64; do
    if [[ ",$arches," != *",$arch,"* ]]; then
      echo "::error::$engine $version: $image has no linux/$arch build"
      failed=1
    fi
  done
  echo "$engine $version: $image ($arches)"
done < <(jq -r 'del(._comment) | to_entries[] | .key as $e | .value[].releases[] | "\($e) \(.version) \(.image)"' "$table")

# Newer patch releases, from Docker Hub's tags (`<version>.<n>`).
while read -r engine line newest repo; do
  [[ "$repo" == */* ]] || repo="library/$repo"
  pattern="^${line//./\\.}\\.[0-9]+$"
  latest=$(curl -fsS "https://hub.docker.com/v2/repositories/$repo/tags?name=$line.&page_size=100" \
    | jq -r --arg p "$pattern" '.results[] | select(.name | test($p)) | "\(.name) \(.tag_last_pushed[0:10])"' \
    | sort -V | tail -n 1)
  if [[ -z "$latest" ]]; then
    echo "::warning::$engine $line: no releases found on Docker Hub"
    continue
  fi
  read -r tag pushed <<< "$latest"
  if [[ "$(printf '%s\n%s\n' "$newest" "$tag" | sort -V | tail -n 1)" != "$newest" ]]; then
    echo "::warning::$engine $line: $tag is out (pushed $pushed); Raptr pins up to $newest"
    echo "- $engine $line: $tag is out (pushed $pushed), Raptr pins up to $newest" >> "$summary"
  else
    echo "$engine $line: $newest is the newest"
  fi
done < <(jq -r 'del(._comment) | to_entries[] | .key as $e | .value[] | "\($e) \(.line) \(.releases[-1].version) \(.releases[-1].image | split(":")[0])"' "$table")

exit "$failed"
