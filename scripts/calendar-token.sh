#!/usr/bin/env bash
# Remplacé par « helvyx token calendar status|init|migrate|rotate » ; gardé pour une version. En root, sur le serveur.
set -euo pipefail

bin=/usr/local/bin/helvyx
[ -x "$bin" ] || { echo "!! $bin manque : lance d'abord ./scripts/install.sh system" >&2; exit 1; }
"$bin" token --help >/dev/null 2>&1 \
  || { echo "!! $bin est trop ancien pour « helvyx token » : mets Helvyx à jour (./scripts/install.sh system)" >&2; exit 1; }
export HELVYX_CONFIG=/srv/helvyx/config.toml HELVYX_SECRETS_DIR=/srv/helvyx/secrets HELVYX_DATA_DIR=/srv/helvyx/data
exec "$bin" token calendar "${1:-status}"
