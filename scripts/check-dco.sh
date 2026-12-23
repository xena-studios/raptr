#!/usr/bin/env bash
# Fails if any commit in <base>..<head> lacks a Signed-off-by line matching its author.
# Commits by bots (Renovate, GitHub Actions and other `[bot]` accounts) are exempt:
# a bot can't certify the DCO, and its changes are reviewed by whoever merges them.
# Usage: scripts/check-dco.sh <base> <head>
set -euo pipefail

base=$1
head=$2
fail=0

# On its own line, so a range git can't read fails the check: inside the loop it would pass.
commits=$(git rev-list --no-merges "$base..$head")
for sha in $commits; do
  author=$(git show -s --format='%an <%ae>' "$sha")
  case "$author" in
    *"[bot] <"* | *"[bot]@users.noreply.github.com>")
      echo "bot commit, no sign-off needed: $(git show -s --format='%h %an' "$sha")"
      continue
      ;;
  esac
  if ! git show -s --format='%B' "$sha" | grep -qxF "Signed-off-by: $author"; then
    echo "missing sign-off: $(git show -s --format='%h %s' "$sha") (expected: Signed-off-by: $author)"
    fail=1
  fi
done

if [ "$fail" -ne 0 ]; then
  echo "Fix with: git rebase --signoff $base"
  exit 1
fi
echo "dco ok"
