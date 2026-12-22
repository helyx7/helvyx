#!/usr/bin/env bash
# Web styles: crates/server/assets/css/ -> crates/server/assets/dashboard.css (committed, so cargo needs no Node and no network).
#   bash scripts/css.sh           build
#   bash scripts/css.sh --check   exit 1 when the committed file is stale
# Tailwind is the standalone program, pinned by version and SHA-256, kept in target/ (about 110 MB, downloaded once).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=4.3.5
case "$(uname -sm)" in
  "Linux x86_64") NAME=linux-x64 SUM=e47695cee3f0d90623a91f3939b08bdee610eb5ad99340adff9d4145b284d6cc ;;
  "Linux aarch64") NAME=linux-arm64 SUM=ffcd0d21dbd7c605dc12743ff0c0b47debc963c86b399674084c1c8f2c96ecad ;;
  *) echo "css.sh: no pinned Tailwind for $(uname -sm)" >&2; exit 2 ;;
esac
BIN="target/tailwind/tailwindcss-v$VERSION-$NAME"
OUT=crates/server/assets/dashboard.css

matches() { echo "$SUM  $1" | sha256sum --check --status; }
if ! { [ -x "$BIN" ] && matches "$BIN"; }; then
  mkdir -p target/tailwind
  curl --fail --silent --show-error --location --max-time 600 --output "$BIN.part" \
    "https://github.com/tailwindlabs/tailwindcss/releases/download/v$VERSION/tailwindcss-$NAME"
  matches "$BIN.part" || { echo "css.sh: wrong SHA-256 for the Tailwind download" >&2; exit 2; }
  chmod +x "$BIN.part"
  mv "$BIN.part" "$BIN"
fi

build() { "$BIN" --input crates/server/assets/css/tailwind.css --output "$1" --minify; }
if [ "${1:-}" = "--check" ]; then
  FRESH="$(mktemp)"
  trap 'rm -f "$FRESH"' EXIT
  LOG="$(build "$FRESH" 2>&1)" || { echo "$LOG" >&2; echo "css.sh: the sources in crates/server/assets/css/ do not compile" >&2; exit 1; }
  cmp --silent "$FRESH" "$OUT" || { echo "css.sh: $OUT is stale, run: bash scripts/css.sh" >&2; exit 1; }
  echo "css.sh: $OUT is up to date"
else
  build "$OUT"
fi
