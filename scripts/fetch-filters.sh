#!/usr/bin/env bash
# Download the filter lists named in filters/lists.txt into filters/cache/.
# Runs in Codespaces, in CI (Linux and Windows' Git Bash) and on any Linux box.
#
#   fetch-filters.sh              all lists (for local use)
#   fetch-filters.sh --bundle DIR  copy the lists that may be redistributed into
#                                  DIR, with a SOURCES.md naming origin and licence
set -euo pipefail
cd "$(dirname "$0")/.."

lists() { grep -vE '^\s*(#|$)' filters/lists.txt; }

if [ "${1:-}" = "--bundle" ]; then
  out="${2:?usage: fetch-filters.sh --bundle DIR}"
  mkdir -p "$out"
  {
    echo "Filter lists bundled with this build. Each is a separate work under its own"
    echo "licence, as named by its maintainers; see LICENSES/ for the licence texts."
    echo "Sources:"
    echo
  } > "$out/SOURCES.md"
  lists | while read -r name url licence; do
    if [ "${licence:-none}" = "none" ] || [ ! -f "filters/cache/$name.txt" ]; then
      echo "not bundled: $name (licence: ${licence:-none})"
      continue
    fi
    cp "filters/cache/$name.txt" "$out/"
    printf '%-16s %s\n%-16s %s\n\n' "$name.txt" "$url" "" "licence: $licence" >> "$out/SOURCES.md"
  done
  exit 0
fi

mkdir -p filters/cache
lists | while read -r name url _licence; do
  echo "fetching $name"
  if ! curl -fsSL --retry 3 -o "filters/cache/$name.txt.part" "$url"; then
    echo "  warning: $name failed, keeping the previous copy" >&2
    rm -f "filters/cache/$name.txt.part"
    continue
  fi
  mv "filters/cache/$name.txt.part" "filters/cache/$name.txt"
done
ls -la filters/cache
