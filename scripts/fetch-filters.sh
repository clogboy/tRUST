#!/usr/bin/env bash
# Download the filter lists named in filters/lists.txt into filters/cache/.
# Runs in Codespaces, in CI (Linux and Windows' Git Bash) and on any Linux box.
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p filters/cache

grep -vE '^\s*(#|$)' filters/lists.txt | while read -r name url; do
  echo "fetching $name"
  if ! curl -fsSL --retry 3 -o "filters/cache/$name.txt.part" "$url"; then
    echo "  warning: $name failed, keeping the previous copy" >&2
    rm -f "filters/cache/$name.txt.part"
    continue
  fi
  mv "filters/cache/$name.txt.part" "filters/cache/$name.txt"
done
ls -la filters/cache
