#!/usr/bin/env bash
# Database address for pg_dump, pg_restore and psql. Sourced by backup.sh, restore-db.sh and
# self-update.sh, never run on its own. The address goes to PG* variables: on a command line,
# every user of the machine could read the password (ps). Values are never printed.
#
#   pg_env_load [SECRETS_DIR]     HELVYX_DATABASE_URL, else SECRETS_DIR/database.env
#   returns 1 when there is no address, or when it cannot be read

_pg_decode() { local s=${1//\\/\\\\}; printf '%b' "${s//%/\\x}"; }

pg_env_load() {
  local url=${HELVYX_DATABASE_URL:-} file="${1:-}/database.env" rest query="" auth="" host pair
  if [ -z "$url" ] && [ -r "$file" ]; then
    url=$(sed -n 's/^[[:space:]]*HELVYX_DATABASE_URL=//p' "$file" | tail -n 1)
    url=${url%$'\r'}
    case "$url" in \"*\"|\'*\') url=${url:1:${#url}-2} ;; esac
  fi
  case "$url" in
    postgres://*|postgresql://*) rest=${url#*://} ;;
    *) echo "!! adresse PostgreSQL absente ou illisible (HELVYX_DATABASE_URL ou $file)" >&2; return 1 ;;
  esac
  unset PGHOST PGPORT PGUSER PGPASSWORD PGDATABASE PGSSLMODE
  case "$rest" in *\?*) query=${rest#*\?}; rest=${rest%%\?*} ;; esac
  case "$rest" in */*) PGDATABASE=$(_pg_decode "${rest#*/}"); rest=${rest%%/*} ;; esac
  case "$rest" in *@*) auth=${rest%@*}; rest=${rest##*@} ;; esac
  case "$auth" in *:*) PGPASSWORD=$(_pg_decode "${auth#*:}"); auth=${auth%%:*} ;; esac
  [ -z "$auth" ] || PGUSER=$(_pg_decode "$auth")
  host=$rest
  case "$rest" in
    \[*\]:*) PGPORT=${rest##*:}; host=${rest%:*} ;;
    \[*\]) ;;
    *:*) PGPORT=${rest##*:}; host=${rest%:*} ;;
  esac
  host=${host#[}; host=${host%]}
  [ -z "$host" ] || PGHOST=$(_pg_decode "$host")
  local IFS='&'
  for pair in $query; do
    case "$pair" in
      host=*) PGHOST=$(_pg_decode "${pair#*=}") ;;
      port=*) PGPORT=${pair#*=} ;;
      user=*) PGUSER=$(_pg_decode "${pair#*=}") ;;
      password=*) PGPASSWORD=$(_pg_decode "${pair#*=}") ;;
      dbname=*) PGDATABASE=$(_pg_decode "${pair#*=}") ;;
      sslmode=*) PGSSLMODE=${pair#*=} ;;
    esac
  done
  local name
  for name in PGHOST PGPORT PGUSER PGPASSWORD PGDATABASE PGSSLMODE; do
    if [ -n "${!name:-}" ]; then export "${name?}"; fi
  done
}
