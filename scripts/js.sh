#!/usr/bin/env bash
# The page script: crates/server/assets/js/*.js, joined in the order of crates/server/src/app_js.rs (the only list).
#   bash scripts/js.sh           print it, as served at /app.js
#   bash scripts/js.sh --check   exit 1 when a file is not listed exactly once, or when the whole is not valid JavaScript
set -euo pipefail
cd "$(dirname "$0")/../crates/server/assets/js"

FILES="$(sed -n 's|^ *include_str!("\.\./assets/js/\(.*\)"),$|\1|p' ../../src/app_js.rs)"
if [ "${1:-}" = "--check" ]; then
  diff <(sort <<<"$FILES") <(printf '%s\n' *.js | sort) >&2 || { echo "js.sh: app_js.rs (<) and assets/js/ (>) do not hold the same files" >&2; exit 1; }
  # One slice is not a valid script: only the whole is checked.
  xargs cat <<<"$FILES" | node --check -
  echo "js.sh: $(wc -l <<<"$FILES") files, valid JavaScript"
else
  xargs cat <<<"$FILES"
fi
