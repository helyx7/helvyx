#!/usr/bin/env bash
# restore-check.sh on the throwaway PostgreSQL (scripts/test-db.sh start). psql, createdb, dropdb
# and pg_restore run inside the container; runuser, df and helvyx are stand-ins.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
box=${HELVYX_TEST_PG_BOX:-helvyx-pg-test}; live=helvyx_live_$$; test_db=helvyx_restore_test
t=$(mktemp -d)
root() { docker exec -i "$box" psql -X -q -At -v ON_ERROR_STOP=1 -U postgres -d "${1:-postgres}"; }
exists() { echo "SELECT count(*) FROM pg_database WHERE datname = '$1'" | root; }
# A database of the test name that was already there is someone's: stop.
[ "$(exists $test_db)" = 0 ] || { echo "FAIL $test_db existe déjà dans $box" >&2; exit 1; }
made_role=$(echo "SELECT count(*) = 0 FROM pg_roles WHERE rolname = 'helvyx'" | root)
cleanup() {
  rm -rf "$t"
  for db in "$live" "$test_db" "${test_db}_2"; do echo "DROP DATABASE IF EXISTS $db WITH (FORCE)" | root || true; done
  [ "$made_role" != t ] || echo "DROP ROLE IF EXISTS helvyx" | root || true
}
trap cleanup EXIT
mkdir -p "$t/bin" "$t/data/backups" "$t/secrets"
# As with peer login: the role is the one of the address, else the account that runs the command (AS).
for tool in psql createdb dropdb pg_restore pg_dump; do
  cat > "$t/bin/$tool" <<EOF
#!/bin/sh
echo "$tool \$*" >> "$t/calls"
exec docker exec -i -e PGUSER=\${PGUSER:-\${AS:-helvyx}} -e PGDATABASE="\${PGDATABASE:-}" -e PGOPTIONS="\${PGOPTIONS:-}" $box $tool "\$@"
EOF
done
printf '#!/bin/sh\nshift 3\nAS=postgres exec "$@"\n' > "$t/bin/runuser"
printf '#!/bin/sh\necho Filesystem 1024-blocks Used Available\necho x 1 1 ${FREE_KB:-100000000}\n' > "$t/bin/df"
printf '#!/bin/sh\necho "$*" >> "%s"\nexit ${SEND_EXIT:-0}\n' "$t/sent" > "$t/bin/helvyx"
chmod +x "$t/bin/"*

[ "$made_role" != t ] || echo "CREATE ROLE helvyx LOGIN" | root
echo "CREATE DATABASE $live OWNER helvyx" | root
export PATH="$t/bin:$PATH" HELVYX_DATA_DIR="$t/data" HELVYX_CONFIG="$t/config.toml" HELVYX_BIN="$t/bin/helvyx" HELVYX_BACKUP_STATE="$t/state"
: > "$t/calls"
address() { echo "HELVYX_DATABASE_URL=postgres:///$1?host=/var/run/postgresql" > "$t/secrets/database.env"; }
address "$live"
schema() {
  { cat "$src"/../crates/core/migrations-pg/*.sql
    echo "CREATE TABLE _sqlx_migrations (version bigint, success boolean); INSERT INTO _sqlx_migrations VALUES (1, true);"
  } | docker exec -i "$box" psql -X -q -v ON_ERROR_STOP=1 -U helvyx -d "$1" > /dev/null
}
rows() { echo "INSERT INTO tasks (title) SELECT 'tâche ' || g FROM generate_series(1, 30) g; INSERT INTO notes (title, body_md) VALUES ('Étude', 'x');" | root "$1"; }
witness() { echo "SELECT (SELECT count(*) FROM tasks) || ' ' || (SELECT count(*) FROM notes)" | root "$1"; }
dump() { docker exec "$box" pg_dump -U postgres --format=custom "$live" > "$t/data/backups/helvyx-1.dump"; }
# « prepare » and « clean » run as root, which has no role in PostgreSQL.
step() { AS=$([ "$1" = run ] && echo helvyx || echo root) bash "$src/restore-check.sh" "$1" > "$t/out" 2>&1; }
# The three steps as systemd runs them; prints the status of the failed step, else of « run ».
job() {
  local code=0
  step prepare || code=$?
  [ "$code" != 0 ] || step run || code=$?
  cp "$t/out" "$t/log"
  SERVICE_RESULT=$([ "$code" = 0 ] || [ "$code" = 3 ] && echo success || echo exit-code) EXIT_STATUS=$code step clean || true
  echo "$code"
}
expect() { [ "$2" = "$3" ] || { echo "FAIL $1: « $2 » au lieu de « $3 »"; cat "$t/log" 2>/dev/null; exit 1; }; }
ok() { echo "ok  $1"; }

# 1. The live database bears the test name: every step refuses, nothing is touched.
echo "CREATE DATABASE $test_db OWNER helvyx" | root
schema "$test_db"; rows "$test_db"; address "$test_db"
for s in prepare run clean; do
  if step "$s"; then echo "FAIL $s accepted the live name"; exit 1; fi
done
expect "live named like the test" "$(witness "$test_db")" "30 1"
if grep -q '^dropdb\|^createdb\|^pg_restore' "$t/calls"; then echo "FAIL a write command ran"; exit 1; fi
ok "the live name is refused"
echo "DROP DATABASE $test_db WITH (FORCE)" | root
address "$live"; schema "$live"; rows "$live"; dump
echo "CREATE DATABASE ${test_db}_2" | root

: > "$t/calls"
expect "good dump" "$(job)" 0
expect "test database gone" "$(exists $test_db)" 0
expect "live unchanged" "$(witness "$live")" "30 1"
grep -q -- '--quiet Helvyx : sauvegarde vérifiée .*tasks 30/30' "$t/sent" || { echo "FAIL message"; cat "$t/sent"; exit 1; }
grep -q '"result":"success","exit_status":"0".*"covered":true' "$t/state/restore.json" || { echo "FAIL status"; exit 1; }
# « prepare » and « clean » force the drop. « run » must not: an autovacuum worker would make it fail.
expect "forced drops" "$(grep '^dropdb' "$t/calls" | grep -c -- --force) $(grep '^dropdb' "$t/calls" | sed -n 2p | grep -c -- --force)" "2 0"
ok "good dump: restored, compared, dropped, quiet message"

# 2. Wrong variables never move the target.
(export HELVYX_DATABASE_URL= PGDATABASE=$live PGHOST=example.invalid PGSERVICE=x; expect "stray variables" "$(job)" 0)
echo "HELVYX_DATABASE_URL=postgres:///ailleurs?host=/var/run/postgresql&dbname=$live" > "$t/secrets/database.env"
expect "?dbname= in the address" "$(job)" 0
address "$live"
expect "live unchanged" "$(witness "$live")" "30 1"
expect "similar name kept" "$(exists ${test_db}_2)" 1
ok "PG variables, empty address and ?dbname= leave the live database alone"

# 3. No message channel: the restore is still good.
expect "send fails" "$(SEND_EXIT=1 job)" 0
grep -q 'message non envoyé' "$t/log" || { echo "FAIL no log line"; exit 1; }
ok "a message that cannot be sent does not fail the job"

# 4. Broken, truncated, empty, missing dump.
cp "$t/data/backups/helvyx-1.dump" "$t/good"
: > "$t/sent"
echo broken > "$t/data/backups/helvyx-1.dump"; expect broken "$(job)" 1
head -c 3000 "$t/good" > "$t/data/backups/helvyx-1.dump"; expect truncated "$(job)" 1
: > "$t/data/backups/helvyx-1.dump"; expect empty "$(job)" 1
rm "$t/data/backups/helvyx-1.dump"; expect missing "$(job)" 1
expect "no success message" "$(cat "$t/sent")" ""
expect "test database gone" "$(exists $test_db)" 0
expect "live unchanged" "$(witness "$live")" "30 1"
grep -q '"result":"exit-code"' "$t/state/restore.json" || { echo "FAIL status"; exit 1; }
ok "bad dumps fail and change nothing"

# 5. A dump that lost its tasks, and an old one.
cp "$t/good" "$t/data/backups/helvyx-1.dump"
touch -d '5 days ago' "$t/data/backups/helvyx-1.dump"
expect "old dump" "$(job)" 3
grep -q 'à vérifier.*date de 5 jours' "$t/sent" || { echo "FAIL age message"; exit 1; }
echo "CREATE TABLE kept AS SELECT * FROM notes; DELETE FROM tasks" | root "$live"; dump
rows "$live"
expect "empty table in the dump" "$(job)" 3
grep -q 'tasks : 0 dans la copie, 30' "$t/sent" || { echo "FAIL count message"; cat "$t/sent"; exit 1; }
ok "old or emptied dump: warning with the numbers"

# 6. Not enough space: nothing is created.
: > "$t/calls"
expect "disk full" "$(FREE_KB=1000 job)" 1
if grep -q '^createdb' "$t/calls"; then echo "FAIL database created"; exit 1; fi
ok "not enough space: nothing created"

# The hub owns the live database: what it puts there must never run as a superuser.
echo "CREATE FUNCTION pg_database_size(name) RETURNS bigint LANGUAGE sql AS 'SELECT (1 / 0)::bigint'; ALTER DATABASE $live SET search_path = public, pg_catalog" | root "$live"
expect "function of the hub not used" "$(job)" 3
echo "ALTER DATABASE $live RESET search_path; DROP FUNCTION public.pg_database_size(name)" | root "$live"
ok "the size is not read inside the live database"

# 7. A cut job leaves nothing; a leftover is replaced.
step prepare; step clean
expect "clean after a cut" "$(exists $test_db)" 0
step prepare; echo "CREATE TABLE leftover (id int)" | root "$test_db"
dump; expect "leftover replaced" "$(job)" 0
ok "leftovers are removed"

# 8. Another port is used by every command; a remote database is left alone, quietly.
: > "$t/calls"
echo "HELVYX_DATABASE_URL=postgres:///$live?host=/var/run/postgresql&port=5433" > "$t/secrets/database.env"
job > /dev/null
if grep -E '^(createdb|dropdb|pg_restore)' "$t/calls" | grep -qv -- '-p 5433'; then echo "FAIL port"; cat "$t/calls"; exit 1; fi
: > "$t/calls"; : > "$t/sent"
echo "HELVYX_DATABASE_URL=postgres://u:p@db.example/$live" > "$t/secrets/database.env"
expect "remote database" "$(job)" 0
expect "no command" "$(cat "$t/calls")" ""
expect "no message" "$(cat "$t/sent")" ""
grep -q '"covered":false' "$t/state/restore.json" || { echo "FAIL not covered"; exit 1; }
address "$live"
ok "other port followed; remote database not covered"

# 9. A database that restore-db.sh once restored owns its schema « public »: its dump still loads.
dump
HELVYX_DATABASE_URL="postgres:///$live?host=/var/run/postgresql" bash "$src/restore-db.sh" "$t/data/backups/helvyx-1.dump" > /dev/null
dump
expect "dump of a restored database" "$(job)" 0
ok "dump of a restored database loads"
