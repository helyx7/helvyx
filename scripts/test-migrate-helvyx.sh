#!/usr/bin/env bash
# Runs migrate-to-helvyx.sh on a fake root (MIGRATE_ROOT): path moves, config and SQLite
# rewrites, Syncthing folder move (stubbed API), unit swap, rollback. Stubs for systemctl,
# id, usermod, groupmod, curl, pkill and sleep sit first on PATH.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)/migrate-to-helvyx.sh
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
mkdir -p "$t/stub" "$t/repo/deploy/helvyx-offsite.service.d" "$t/repo/scripts"

# ---- stubs (log to $T/calls; usermod renames entries in $T/users) ----
cat > "$t/stub/systemctl" <<'STUB'
#!/bin/sh
echo "systemctl $*" >> "$T/calls"
[ "$1" = is-active ] && exit 1
exit 0
STUB
cat > "$t/stub/id" <<'STUB'
#!/bin/sh
[ "$1" = -u ] && grep -qx "$2" "$T/users" && { echo 1000; exit 0; }
exit 1
STUB
cat > "$t/stub/usermod" <<'STUB'
#!/bin/sh
echo "usermod $*" >> "$T/calls"
# usermod -l NEW -d DIR OLD
sed -i "s/^$5\$/$2/" "$T/users"
STUB
cat > "$t/stub/groupmod" <<'STUB'
#!/bin/sh
echo "groupmod $*" >> "$T/calls"
STUB
cat > "$t/stub/pkill" <<'STUB'
#!/bin/sh
exit 0
STUB
cat > "$t/stub/sleep" <<'STUB'
#!/bin/sh
exit 0
STUB
cat > "$t/stub/curl" <<'STUB'
#!/bin/sh
echo "curl $*" >> "$T/calls"
case "$*" in
  *healthz*) [ -e "$T/unhealthy" ] && exit 22; exit 0 ;;
  *PATCH*) echo "$*" >> "$T/patch.log"; exit 0 ;;
  *folders*)
    # The folder keeps the path of the last PATCH, like Syncthing would.
    last=$(tail -n 1 "$T/patch.log" 2>/dev/null || true)
    case "$last" in *helvyx*) base=/srv/helvyx ;; *) base=/srv/helix ;; esac
    printf '[{"id":"note-zoko","path":"%s/vault/note-zoko"},{"id":"autre","path":"/home/x/autre"}]\n' "$base"
    exit 0 ;;
esac
exit 0
STUB
chmod +x "$t/stub/"*

# ---- fixtures ----
echo helvyx-binary > "$t/helvyx-bin"
for f in helvyx.service helvyx-update.service helvyx-update.timer helvyx-backup.service helvyx-backup.timer \
  helvyx-offsite.service helvyx-alert@.service helvyx-offsite.service.d/usb-readwrite.conf; do
  echo "new $f" > "$t/repo/deploy/$f"
done
for s in backup.sh self-update.sh offsite.sh backup-status.sh calendar-token.sh restic-env.sh; do
  echo "new $s" > "$t/repo/scripts/$s"
done

make_old() { # old layout of a Helix server under $1
  local r=$1
  mkdir -p "$r/srv/helix/data" "$r/srv/helix/secrets" "$r/srv/helix/davmail" "$r/etc/helix" \
    "$r/var/lib/helix-update" "$r/var/lib/helix-build/cargo" "$r/var/lib/helix-backup" \
    "$r/usr/local/lib/helix" "$r/usr/local/bin" "$r/etc/systemd/system/helix-offsite.service.d" \
    "$r/var/cache/helix-offsite" "$r/var/backups" "$r/root/helix"
  printf 'port = 8787\ndata_dir = "/srv/helix/data"\ndatabase = "/srv/helix/data/helix.db"\nlocal = "/srv/helix/vault"\n' \
    > "$r/srv/helix/config.toml"
  printf 'HELIX_NTFY_TOKEN=tok-secret-123\n' > "$r/srv/helix/secrets/ntfy.env"
  printf 'port=1143\nlog=/srv/helix/davmail/davmail.log\n' > "$r/srv/helix/davmail/davmail.properties"
  sqlite3 "$r/srv/helix/data/helix.db" "CREATE TABLE sources (id INTEGER PRIMARY KEY, config TEXT); \
    INSERT INTO sources(config) VALUES ('{\"path\":\"/srv/helix/vault/cours\"}'), ('{\"url\":\"https://x.example/y.ics\"}');"
  echo oldbin > "$r/usr/local/bin/helix"
  echo oldscript > "$r/usr/local/lib/helix/self-update.sh"
  for f in helix.db helix.failed.db helix.previous helix.service.previous helix.build; do echo "$f" > "$r/var/lib/helix-update/$f"; done
  echo oldconf > "$r/etc/systemd/system/helix-offsite.service.d/usb.conf"
  for u in helix.service helix-update.service helix-update.timer helix-backup.service helix-backup.timer \
    helix-offsite.service helix-alert@.service; do echo "old $u" > "$r/etc/systemd/system/$u"; done
  printf '[Service]\nUser=helix\nExecStart=/usr/bin/davmail /srv/helix/davmail/davmail.properties\n' \
    > "$r/etc/systemd/system/davmail.service"
}

scenario() { # fresh scenario dir $1 with syncthing config and a user list
  local sc=$1
  mkdir -p "$sc/root" "$sc/st"
  make_old "$sc/root"
  printf 'helix\nhelix-build\n' > "$sc/users"
  printf '<configuration><gui><apikey>SYNCKEY-777</apikey></gui></configuration>\n' > "$sc/st/config.xml"
}

run() { # scenario dir, then migrate arguments
  local sc=$1; shift
  set +e
  env MIGRATE_ROOT="$sc/root" T="$sc" SYNCTHING_CONFIG="$sc/st/config.xml" PATH="$t/stub:$PATH" \
    bash "$src" --repo "$t/repo" "$@" > "$sc/out" 2>&1
  RC=$?
  set -e
}

ok() { echo "ok  $1"; }
fail() { echo "FAIL $1"; cat "$sc/out" 2>/dev/null || true; exit 1; }
has() { grep -qF -- "$2" "$1" || fail "$3 (missing: $2)"; }
hasnot() { ! grep -qF -- "$2" "$1" || fail "$3 (unexpected: $2)"; }

# 1. Missing --binary: refused.
sc="$t/s0"; scenario "$sc"
run "$sc" --dry-run
[ "$RC" != 0 ] || fail "no --binary: must fail"
has "$sc/out" "--binary requis" "no --binary: reason"
ok "refuses to run without --binary"

# 2. Dry run: prints every action, changes nothing.
sc="$t/s1"; scenario "$sc"
run "$sc" --dry-run --binary "$t/helvyx-bin"
[ "$RC" = 0 ] || fail "dry-run: should exit 0"
for want in "systemctl disable --now helix-update.timer" "usermod -l helvyx" "[dry-run] mv" \
  "sources.config" "PATCH" "systemctl enable helvyx.service"; do
  has "$sc/out" "$want" "dry-run output"
done
[ -d "$sc/root/srv/helix" ] && [ ! -e "$sc/root/srv/helvyx" ] || fail "dry-run: moved something"
has "$sc/root/srv/helix/config.toml" "/srv/helix" "dry-run: config untouched"
ok "dry run prints every action and changes nothing"

# 3. Real run: everything moved, rewritten, installed, started.
sc="$t/s2"; scenario "$sc"
run "$sc" --binary "$t/helvyx-bin"
[ "$RC" = 0 ] || { fail "real run: should exit 0"; }
R="$sc/root"
[ ! -e "$R/srv/helix" ] && [ -d "$R/srv/helvyx" ] || fail "srv dirs"
[ -d "$R/root/helvyx" ] && [ ! -e "$R/root/helix" ] || fail "git checkout renamed"
[ -d "$R/etc/helvyx" ] && [ -d "$R/var/lib/helvyx-update" ] && [ -d "$R/var/lib/helvyx-build" ] \
  && [ -d "$R/var/lib/helvyx-backup" ] && [ -d "$R/var/cache/helvyx-offsite" ] && [ -d "$R/usr/local/lib/helvyx" ] \
  || fail "etc/var/usr dirs moved"
[ -f "$R/var/lib/helvyx-update/helvyx.build" ] && [ ! -e "$R/var/lib/helvyx-update/helix.build" ] || fail "update state renamed"
ok "directories and state files moved"

has "$R/srv/helvyx/config.toml" "/srv/helvyx/data/helvyx.db" "config: database path"
has "$R/srv/helvyx/config.toml" "/srv/helvyx/vault" "config: local path"
hasnot "$R/srv/helvyx/config.toml" "/srv/helix" "config: no old path left"
has "$R/srv/helvyx/secrets/ntfy.env" "HELVYX_NTFY_TOKEN=tok-secret-123" "secrets: variable renamed, value kept"
has "$R/srv/helvyx/davmail/davmail.properties" "/srv/helvyx/davmail/davmail.log" "davmail properties path"
has "$R/etc/systemd/system/davmail.service" "/srv/helvyx/davmail/davmail.properties" "davmail.service path"
has "$R/etc/systemd/system/davmail.service" "User=helvyx" "davmail.service user"
ok "config, secrets and davmail rewritten"

DB="$R/srv/helvyx/data/helvyx.db"
[ -f "$DB" ] && [ ! -e "$R/srv/helvyx/data/helix.db" ] || fail "database renamed"
sqlite3 "$DB" "SELECT config FROM sources" > "$sc/sources.txt"
has "$sc/sources.txt" "/srv/helvyx/vault/cours" "sqlite: local folder path rewritten"
hasnot "$sc/sources.txt" "/srv/helix" "sqlite: no old path left"
has "$sc/sources.txt" "https://x.example/y.ics" "sqlite: other sources untouched"
[ -f "$R/var/backups/"helix-to-helvyx-*/helix.db ] || fail "sqlite backup kept"
ok "database renamed, sources rewritten, backup kept"

has "$sc/patch.log" "/rest/config/folders/note-zoko" "syncthing: note-zoko folder patched"
has "$sc/patch.log" "/srv/helvyx/vault/note-zoko" "syncthing: new path sent"
hasnot "$sc/out" "SYNCKEY-777" "syncthing: API key never printed"
hasnot "$sc/calls" "SYNCKEY-777" "syncthing: API key never in a command line"
ok "syncthing folder moved, key never printed"

[ -f "$R/usr/local/bin/helvyx" ] && [ ! -e "$R/usr/local/bin/helix" ] || fail "binary swapped"
[ "$(cat "$R/usr/local/bin/helvyx")" = helvyx-binary ] || fail "binary content"
[ -f "$R/etc/systemd/system/helvyx.service" ] && [ ! -e "$R/etc/systemd/system/helix.service" ] || fail "units swapped"
[ -f "$R/etc/systemd/system/helvyx-offsite.service.d/usb-readwrite.conf" ] && [ ! -e "$R/etc/systemd/system/helix-offsite.service.d" ] \
  || fail "drop-in swapped"
[ -f "$R/usr/local/lib/helvyx/self-update.sh" ] || fail "helper scripts installed"
has "$sc/users" "helvyx" "users: helix renamed"
has "$sc/users" "helvyx-build" "users: helix-build renamed"
grep -q '^helix' "$sc/users" && fail "users: no old name left" || true
has "$sc/calls" "usermod -l helvyx -d /srv/helvyx helix" "usermod args"
has "$sc/calls" "systemctl enable helvyx.service" "helvyx enabled"
has "$sc/calls" "systemctl restart helvyx.service" "helvyx restarted"
ok "binary, units, users installed and started"

# 4. Second run: nothing to do.
run "$sc" --binary "$t/helvyx-bin"
[ "$RC" = 0 ] || fail "second run: should exit 0"
has "$sc/out" "Deja migre" "second run: idempotent"
ok "second run does nothing"

# 5. Health check fails: everything goes back.
sc="$t/s3"; scenario "$sc"; touch "$sc/unhealthy"
run "$sc" --binary "$t/helvyx-bin"
[ "$RC" != 0 ] || fail "rollback: should exit non-zero"
R="$sc/root"
[ -d "$R/srv/helix" ] && [ ! -e "$R/srv/helvyx" ] || fail "rollback: srv dirs back"
[ -d "$R/etc/helix" ] && [ -d "$R/var/lib/helix-update" ] || fail "rollback: etc and var back"
[ -f "$R/var/lib/helix-update/helix.build" ] || fail "rollback: state file names back"
has "$R/srv/helix/config.toml" "/srv/helix/data/helix.db" "rollback: config back"
hasnot "$R/srv/helix/config.toml" "/srv/helvyx" "rollback: no new path left"
sqlite3 "$R/srv/helix/data/helix.db" "SELECT config FROM sources" > "$sc/sources.txt"
has "$sc/sources.txt" "/srv/helix/vault/cours" "rollback: sqlite back"
[ -f "$R/etc/systemd/system/helix.service" ] && [ ! -e "$R/etc/systemd/system/helvyx.service" ] || fail "rollback: units back"
[ -f "$R/usr/local/bin/helix" ] && [ ! -e "$R/usr/local/bin/helvyx" ] || fail "rollback: binary"
grep -qx helix "$sc/users" || fail "rollback: user back"
has "$sc/calls" "systemctl enable --now helix.service" "rollback: old service restarted"
has "$sc/patch.log" "/srv/helix/vault/note-zoko" "rollback: syncthing path back"
ok "health failure rolls everything back"

echo "all migration checks passed"
