#!/usr/bin/env bash
# Throwaway PostgreSQL for `cargo test`: data in memory, this machine only. Never real data.
set -euo pipefail
# HELVYX_TEST_PG=18: another major version than the default one.
name=helvyx-pg-test
# PGDATA is not data/: the image of 17 has a volume there, on disk.
case "${1:-}" in
  start)
    docker rm "$name" >/dev/null 2>&1 || true # left "Created" by a Ctrl+C; without -f, a running one is not touched
    docker run -d --rm --name "$name" --memory 2g --tmpfs /var/lib/postgresql -e PGDATA=/var/lib/postgresql/test \
      -p 127.0.0.1:55432:5432 -e POSTGRES_PASSWORD=test "postgres:${HELVYX_TEST_PG:-17}-alpine" \
      -c max_connections=400 -c fsync=off -c synchronous_commit=off -c full_page_writes=off \
      -c wal_level=minimal -c max_wal_senders=0 -c max_wal_size=128MB -c shared_buffers=64MB >/dev/null
    for _ in $(seq 60); do
      # Over TCP: the first start answers on its socket, then restarts.
      docker exec "$name" pg_isready -q -h 127.0.0.1 -U postgres && exit 0
      sleep 0.5
    done
    echo "PostgreSQL de test ne répond pas" >&2; exit 1 ;;
  stop) docker stop "$name" >/dev/null ;;
  *) echo "usage: $0 start|stop" >&2; exit 2 ;;
esac
