#!/usr/bin/env bash
# Weekly check that the newest dump loads: into a throwaway database, then counts, then drop.
# Run by helvyx-restore-check.service, in three steps:
#
#   restore-check.sh prepare   (root)    free space, then an empty test database
#   restore-check.sh run       (helvyx)  restore, compare counts, drop, report
#   restore-check.sh clean     (root)    drop what a cut job left, record the result
#
# The live database is only read. restore-db.sh is NOT used: it empties the database of the live
# address. Here every command that writes names its target with flags, from constants.
# Exit status 3: the dump loads, but its content or its age needs a look.
set -euo pipefail

NAME=helvyx_restore_test # never from the environment, a file or the dump
TABLES="tasks notes events documents items sources"

lib=$(dirname "$0")
CONF="${HELVYX_CONFIG:-/srv/helvyx/config.toml}"
DATA="${HELVYX_DATA_DIR:-/srv/helvyx/data}"
SECRETS="${HELVYX_SECRETS_DIR:-$(dirname "$CONF")/secrets}"
BIN="${HELVYX_BIN:-/usr/local/bin/helvyx}"
for var in "${!PG@}"; do unset "$var"; done
. "$lib/pg-env.sh"

die() { echo "!! essai de restauration : $*" >&2; exit 1; }

# Where the live database is. Nothing of its address stays in the environment of this script.
read -r host port live < <(pg_env_load "$SECRETS" && echo "${PGHOST:-/var/run/postgresql} ${PGPORT:-5432} ${PGDATABASE:-${PGUSER:-helvyx}}") \
  || die "adresse de la base illisible"
[ "$live" != "$NAME" ] || die "la base de Helvyx s'appelle $NAME : rien n'est fait"
case "$host" in /*) covered=true ;; *) covered=false ;; esac
at=(-h "$host" -p "$port")

as_postgres() { runuser -u postgres -- "$@"; }
drop_test() { as_postgres dropdb --if-exists --force "${at[@]}" "$NAME"; }
in_test() { psql -X -At -v ON_ERROR_STOP=1 "${at[@]}" -d "$NAME" -c "$1"; }
# Read only, with the address Helvyx itself uses. For « run »: root cannot log in with it.
in_live() {
  (pg_env_load "$SECRETS" && PGOPTIONS='-c default_transaction_read_only=on' psql -X -At -v ON_ERROR_STOP=1 -c "$1")
}
# A message that cannot be sent never fails a good restore.
notify() {
  "$BIN" notify send "$@" || echo "!! message non envoyé : $*" >&2
}

prepare() {
  [ "$covered" = true ] || { echo "base sur une autre machine : essai de restauration non couvert"; return 0; }
  drop_test
  # The copy sits on the disk of the live database: filling it would stop Helvyx.
  local dir size free need
  dir=$(as_postgres psql -X -At "${at[@]}" -d postgres -c 'SHOW data_directory')
  # Root has no role of its own here. Asked from « postgres »: the hub owns the live database and
  # could give it a search_path with its own functions, which a superuser must not run.
  size=$(as_postgres psql -X -At -v ON_ERROR_STOP=1 -v live="$live" "${at[@]}" -d postgres <<< "SELECT pg_database_size(:'live')")
  free=$(($(df -Pk "$dir" | awk 'NR==2 {print $4}') * 1024))
  need=$((3 * size + 500 * 1024 * 1024))
  [ "$free" -ge "$need" ] || die "place insuffisante ($((free / 1048576)) Mo libres, $((need / 1048576)) Mo demandés)"
  as_postgres createdb "${at[@]}" --owner=helvyx --template=template0 --encoding=UTF8 "$NAME"
}

run() {
  [ "$covered" = true ] || return 0
  local dump="" file
  for file in "$DATA"/backups/helvyx-*.dump; do
    if [ -e "$file" ] && { [ -z "$dump" ] || [ "$file" -nt "$dump" ]; }; then dump=$file; fi
  done
  [ -n "$dump" ] || die "aucune copie dans $DATA/backups"
  [ -s "$dump" ] || die "copie vide : $(basename "$dump")"
  exec 3< "$dump" # opened once: the backup may remove old files meanwhile
  local age=$((($(date +%s) - $(stat -c %Y "$dump")) / 86400))

  [ "$(in_test 'SELECT current_database()')" = "$NAME" ] || die "mauvaise base : rien n'est restauré"
  pg_restore --exit-on-error --single-transaction --no-owner --no-privileges --no-comments \
    "${at[@]}" -d "$NAME" <&3 || die "copie illisible : $(basename "$dump")"

  local migrations counts="" doubts="" table there here
  migrations=$(in_test 'SELECT count(*) > 0 AND bool_and(success) FROM _sqlx_migrations')
  [ "$migrations" = t ] || die "migrations absentes ou en échec dans la copie"
  for table in $TABLES; do
    there=$(in_test "SELECT count(*) FROM public.$table")
    here=$(in_live "SELECT count(*) FROM public.$table")
    counts+="$table $there/$here, "
    # Sync goes on after the dump: only a large difference counts.
    if { [ "$here" -gt 0 ] && [ "$there" = 0 ]; } || { [ "$here" -ge 20 ] && [ $((2 * there)) -lt "$here" ]; }; then
      doubts+="$table : $there dans la copie, $here aujourd'hui. "
    fi
  done
  [ "$age" -lt 2 ] || doubts+="La copie date de $age jours. "
  # No --force: the owner may not stop an autovacuum worker, and PostgreSQL stops it by itself.
  dropdb --if-exists "${at[@]}" "$NAME" || die "la base d'essai n'a pas pu être supprimée"

  local summary
  summary="Copie du $(date -r "$dump" +%d.%m.%Y). Copie/aujourd'hui : ${counts%, }."
  echo "$summary $doubts"
  if [ -n "$doubts" ]; then
    notify "Helvyx : sauvegarde à vérifier" "$doubts$summary"
    exit 3
  fi
  notify --quiet "Helvyx : sauvegarde vérifiée" "$summary"
}

clean() {
  local result=${SERVICE_RESULT:-unknown}
  if [ "$covered" = true ] && ! drop_test; then
    echo "!! la base $NAME n'a pas pu être supprimée" >&2
    result=drop-failed
  fi
  SERVICE_RESULT=$result HELVYX_RESTORE_COVERED=$covered bash "$lib/backup-status.sh" restore
  [ "$result" != drop-failed ]
}

case "${1:-}" in
  prepare|run|clean) "$1" ;;
  *) echo "usage : $0 prepare|run|clean" >&2; exit 2 ;;
esac
