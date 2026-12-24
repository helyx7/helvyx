#!/usr/bin/env bash
# Replace the content of the Helvyx database with a dump made by backup.sh.
#
#   ./scripts/restore-db.sh helvyx-<date>.dump     (stop the hub first)
#
# Everything in the target database is replaced, in one transaction: a failure leaves it as it was.
# Reads HELVYX_DATABASE_URL, else <secrets>/database.env. "-" reads the dump from standard input.
set -euo pipefail

CONF="${HELVYX_CONFIG:-$HOME/.config/helvyx/config.toml}"
. "$(dirname "$0")/pg-env.sh"
pg_env_load "${HELVYX_SECRETS_DIR:-$(dirname "$CONF")/secrets}"

[ $# = 1 ] || { echo "usage : $0 <fichier.dump>" >&2; exit 2; }
umask 077
sql=$(mktemp); trap 'rm -f "$sql"' EXIT
# The whole dump is read before the database is touched. Dropping the schema also removes what a
# newer version added. No comments: only a superuser may comment on the extension.
echo 'SET client_min_messages = warning; DROP SCHEMA public CASCADE; CREATE SCHEMA public;' > "$sql"
if [ "$1" = - ]; then
  pg_restore --no-owner --no-privileges --no-comments -f - >> "$sql"
else
  pg_restore --no-owner --no-privileges --no-comments -f - < "$1" >> "$sql"
fi
psql -X -q --single-transaction -v ON_ERROR_STOP=1 < "$sql" >/dev/null
# Only a superuser may analyze the system tables: without the SET, one warning for each.
if ! psql -X -q -c 'SET client_min_messages = error;' -c 'ANALYZE;' >/dev/null; then
  echo "attention : ANALYZE a échoué après la restauration" >&2
fi
echo "==> base restaurée"
