#!/usr/bin/env bash
# Real round trip on the throwaway PostgreSQL (scripts/test-db.sh start): backup.sh, then
# restore-db.sh, as a role that owns its database and nothing else, like on the server.
# pg_dump, pg_restore and psql run inside the container: none is needed on this machine.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
box=${HELVYX_TEST_PG_BOX:-helvyx-pg-test}; name=helvyx_restore_$$
t=$(mktemp -d)
root() { docker exec -i "$box" psql -X -q -At -v ON_ERROR_STOP=1 -U postgres -d "${1:-postgres}"; }
cleanup() { rm -rf "$t"; echo "DROP DATABASE IF EXISTS $name WITH (FORCE); DROP ROLE IF EXISTS $name;" | root || true; }
trap cleanup EXIT
mkdir "$t/bin" "$t/data"
for tool in pg_dump pg_restore psql; do
  printf '#!/bin/sh\nexec docker exec -i -e PGUSER -e PGPASSWORD -e PGDATABASE -e PGHOST=127.0.0.1 %s %s "$@"\n' "$box" "$tool" > "$t/bin/$tool"
done
chmod +x "$t/bin/"*
echo "CREATE ROLE $name LOGIN PASSWORD 'p@ss/w'; CREATE DATABASE $name OWNER $name;" | root
export HELVYX_DATABASE_URL="postgres://$name:p%40ss%2Fw@127.0.0.1:55432/$name"
export PATH="$t/bin:$PATH" HELVYX_DATA_DIR="$t/data" HELVYX_CONFIG="$t/config.toml"

(. "$src/pg-env.sh"; pg_env_load; cat "$src"/../crates/core/migrations-pg/*.sql | psql -X -q -v ON_ERROR_STOP=1 --single-transaction)
echo "INSERT INTO notes (title, body_md) VALUES ('Étude', 'Les réseaux'); INSERT INTO tasks (title, due_at, due_all_day) VALUES ('t', '2026-12-24T22:59:00Z', true); INSERT INTO events (uid, title, start_at, end_at) VALUES ('e', 'e', '2026-12-24T09:00Z', '2026-12-24T10:00Z');" | root "$name"
bash "$src/backup.sh" > /dev/null
dump=$(ls "$t"/data/backups/helvyx-*.dump)

# What a failed update may leave: a changed row, a new table.
echo "UPDATE notes SET title = 'abîmée'; DELETE FROM tasks; CREATE TABLE added_later (id int);" | root "$name"
for pass in 1 2; do   # twice: a restored database can be restored again
  bash "$src/restore-db.sh" "$dump" > /dev/null
  got=$(echo "SELECT title FROM notes WHERE search @@ search_query('reseau etude');
    SELECT due_date FROM tasks;
    SELECT uid FROM events WHERE span && tstzrange('2026-12-24T09:59Z', '2026-12-24T12:00Z');
    SELECT to_regclass('added_later') IS NULL;
    SELECT count(*) > 0 FROM pg_stats WHERE schemaname = 'public';
    INSERT INTO tasks (title) VALUES ('suivante') RETURNING id;" | root "$name" | tr '\n' ' ')
  [ "$got" = "Étude 2026-12-24 e t t 2 " ] || { echo "FAIL restore $pass: $got"; exit 1; }
done
echo "ok  backup.sh (zstd) then restore-db.sh + ANALYZE, twice"

# Restore from standard input ("-"), as self-update.sh does on rollback.
echo "UPDATE notes SET title = 'abîmée';" | root "$name"
bash "$src/restore-db.sh" - < "$dump" > /dev/null
[ "$(echo 'SELECT title FROM notes' | root "$name")" = "Étude" ] || { echo "FAIL restore from -"; exit 1; }
echo "ok  restore-db.sh from stdin (-)"

# Older gzip dump still restores cleanly.
(. "$src/pg-env.sh"; pg_env_load; pg_dump --format=custom --compress=gzip --no-password > "$t/old-gzip.dump")
echo "UPDATE notes SET title = 'abîmée';" | root "$name"
bash "$src/restore-db.sh" "$t/old-gzip.dump" > /dev/null
[ "$(echo 'SELECT title FROM notes' | root "$name")" = "Étude" ] || { echo "FAIL gzip restore"; exit 1; }
echo "ok  gzip dump still restores"

echo broken > "$t/broken.dump"
if bash "$src/restore-db.sh" "$t/broken.dump" > /dev/null 2>&1; then echo "FAIL broken dump accepted"; exit 1; fi
[ "$(echo 'SELECT count(*) FROM notes' | root "$name")" = 1 ] || { echo "FAIL broken dump emptied the database"; exit 1; }
echo "ok  a broken dump changes nothing"

# A real dump cut in the middle must fail before touching the database (both file and stdin).
half=$(( $(wc -c < "$dump") / 2 ))
head -c "$half" "$dump" > "$t/cut.dump"
if bash "$src/restore-db.sh" "$t/cut.dump" > /dev/null 2>&1; then echo "FAIL cut dump accepted"; exit 1; fi
if bash "$src/restore-db.sh" - < "$t/cut.dump" > /dev/null 2>&1; then echo "FAIL cut stdin dump accepted"; exit 1; fi
[ "$(echo 'SELECT title FROM notes' | root "$name")" = "Étude" ] || { echo "FAIL cut dump damaged the database"; exit 1; }
echo "ok  a cut dump changes nothing (file and stdin)"
