#!/usr/bin/env bash
# Checks the backup split in a sandbox: fake pg_dump and restic on PATH, no real
# repository, no real secrets.
#   - backup.sh: local copy only. It never runs restic and never reads restic.env.
#   - offsite.sh: run by helvyx-offsite.service (root). The env file is loaded the way
#     systemd loads it (EnvironmentFile), then offsite.sh runs.
#   - backup-status.sh: one result file per kind (local, offsite).
#   - unit files: the local unit never references restic.
# Owner and mode checks: the sandbox runs as a normal user, not root, so the test files
# cannot be root-owned. A stat stub on PATH reports root ownership (FAKESTAT, FAKEDIRSTAT
# override it per case). restic-env.sh itself is not changed for the tests.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)
repo_root=$(cd "$src/.." && pwd)
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
mkdir -p "$t/stub" "$t/data" "$t/extra/davmail" "$t/extra/vault" "$t/extra/documents" "$t/state"
echo 'model = 1' > "$t/config.toml"
mkdir -p "$t/secrets"
echo 'HELVYX_DATABASE_URL=postgres://hub:p%40ss%2Fw@db.example:5433/helvyx?sslmode=require' > "$t/secrets/database.env"
# pg_dump stub: records the PG* variables and its arguments, fails on demand.
cat > "$t/stub/pg_dump" <<'STUB'
#!/bin/sh
echo "$PGUSER|$PGPASSWORD|$PGHOST|$PGPORT|$PGDATABASE|$PGSSLMODE|$*" > "$HOME/pg_dump.log"
printf half
[ ! -e "$HOME/dump-fails" ] || exit 1
STUB
# stat stub: the test files belong to the test user, so report root ownership unless
# FAKESTAT says otherwise (the real check runs in restic-env.sh).
cat > "$t/stub/stat" <<'STUB'
#!/bin/sh
if [ "$1" = -c ] && [ "$2" = '%u %g %a' ]; then
  for last; do :; done
  if [ -d "$last" ]; then echo "${FAKEDIRSTAT:-0 0 755}"; else echo "${FAKESTAT:-0 0 600}"; fi
  exit 0
fi
exec /usr/bin/stat "$@"
STUB
cat > "$t/stub/mountpoint" <<'STUB'
#!/bin/sh
[ "${FAKEMOUNT:-0}" = 1 ]
STUB
cat > "$t/stub/restic" <<'STUB'
#!/bin/sh
echo "restic $*" >> "$LOG"
[ ! -e "$FAILMARK" ] || { echo "restic: erreur simulée" >&2; exit 1; }
exit 0
STUB
chmod +x "$t/stub/"*
secret='s3cret-test-value'; repo='/fake/repo-test'
# The env file touches a marker if it is ever sourced by a script that should not load it.
printf 'touch "%s/env-sourced"\nRESTIC_REPOSITORY=%s\nRESTIC_PASSWORD=%s\n' "$t" "$repo" "$secret" > "$t/restic.env"
chmod 600 "$t/restic.env"

ok() { echo "ok  $1"; }
fail() { echo "FAIL $1"; [ -f "$t/out" ] && cat "$t/out"; exit 1; }
nothing_secret() {
  ! grep -q "$secret\|$repo" "$t/out" 2>/dev/null && ! grep -q "$secret" "$t/state"/*.json 2>/dev/null
}
clean() { rm -f "$t/restic.log" "$t/env-sourced" "$t/out"; }

# Runs backup.sh with an empty environment: no RESTIC_* variables, no env file loaded.
local_backup() {
  env -i PATH="$t/stub:/usr/bin:/bin" HOME="$t" LOG="$t/restic.log" FAILMARK="$t/fail" \
    HELVYX_DATA_DIR="$t/data" HELVYX_CONFIG="$t/config.toml" \
    bash "$src/backup.sh" >"$t/out" 2>&1
}

# Runs offsite.sh as the root unit does; offsite.sh loads the credentials file itself.
# $1 = credentials file (may be absent), extra variables (VAR=value) follow.
offsite() {
  local envfile="$1"; shift
  env -i PATH="$t/stub:/usr/bin:/bin" HOME="$t" LOG="$t/restic.log" FAILMARK="$t/fail" \
    HELVYX_DATA_DIR="$t/data" HELVYX_CONFIG="$t/config.toml" HELVYX_OFFSITE_EXTRA="$t/extra/davmail" \
    HELVYX_OFFSITE_VAULT="$t/extra/vault" HELVYX_OFFSITE_DOCUMENTS="$t/extra/documents" \
    HELVYX_RESTIC_ENV="$envfile" "$@" bash "$src/offsite.sh" >"$t/out" 2>&1
}

# --- backup.sh: local only -------------------------------------------------------
# 1. Local copy is made; restic is never run.
clean
local_backup || fail "local: should exit 0"
ls "$t/data/backups"/helvyx-*.dump >/dev/null || fail "local: local copy missing"
[ ! -e "$t/restic.log" ] || fail "local: restic must not run from backup.sh"
grep -q 'restic' "$src/backup.sh" && fail "local: backup.sh must not mention restic"
ok "backup.sh: local copy only, no restic"

# 2. restic.env present next to the data: backup.sh must not source it or print it.
clean
env -i PATH="$t/stub:/usr/bin:/bin" HOME="$t" LOG="$t/restic.log" FAILMARK="$t/fail" \
  HELVYX_DATA_DIR="$t/data" HELVYX_CONFIG="$t/config.toml" HELVYX_RESTIC_ENV="$t/restic.env" \
  bash "$src/backup.sh" >"$t/out" 2>&1 || fail "local+env: should exit 0"
[ ! -e "$t/env-sourced" ] || fail "local+env: backup.sh sourced restic.env"
[ ! -e "$t/restic.log" ] || fail "local+env: restic must not run"
nothing_secret || fail "local+env: secret printed"
ok "backup.sh: never loads restic.env, even when it exists"

# 2b. The DavMail folder and the source passwords are copied too, and nothing is readable
# by others, even when the caller's umask is open. DavMail's log is left out.
clean; rm -rf "$t/data/backups"
mkdir -p "$t/davmail" "$t/data/source-secrets" "$t/data/blobs"
echo token > "$t/davmail/.env.oauth"; echo log > "$t/davmail/davmail.log"; echo pw > "$t/data/source-secrets/3"
(umask 022; local_backup) || fail "local davmail: should exit 0"
tar -xOzf "$t"/data/backups/davmail-*.tar.gz davmail/.env.oauth 2>/dev/null | grep -qx token || fail "local davmail: token file missing"
tar -tzf "$t"/data/backups/davmail-*.tar.gz | grep -q 'davmail\.log' && fail "local davmail: the log must be left out"
tar -xOzf "$t"/data/backups/source-secrets-*.tar.gz source-secrets/3 | grep -qx pw || fail "local: source passwords missing"
open=$(find "$t/data/backups" -perm /077); [ -z "$open" ] || fail "local: readable by others: $open"
rm -rf "$t/davmail" "$t/data/source-secrets" "$t/data/blobs" "$t/data/backups"
clean; local_backup || fail "local without davmail: should exit 0"
[ -z "$(find "$t/data/backups" -name 'davmail-*' -o -name 'source-secrets-*')" ] || fail "local: empty archive made"
ok "backup.sh: davmail and source passwords included when present, copies private"

# 2c. The address is decoded into PG* variables; the password is never an argument.
[ "$(cat "$t/pg_dump.log")" = 'hub|p@ss/w|db.example|5433|helvyx|require|--format=custom --compress=zstd --no-password' ] \
  || fail "local: wrong pg_dump call: $(cat "$t/pg_dump.log")"
grep -q 'p@ss' "$t/out" && fail "local: password printed"
clean; rm -rf "$t/data/backups"; touch "$t/dump-fails"
if local_backup; then fail "local: a failed dump must fail the backup"; fi
[ -z "$(ls -A "$t/data/backups")" ] || fail "local: a failed dump leaves a file"
rm -f "$t/dump-fails"
mv "$t/secrets/database.env" "$t/secrets/off"
if local_backup; then fail "local: no address must fail"; fi
mv "$t/secrets/off" "$t/secrets/database.env"
clean; local_backup || fail "local: should exit 0 again"
ok "backup.sh: address read from secrets, failed dump leaves nothing"

# --- offsite.sh: root unit, restic credentials ---------------------------------------
# 3. No env file: notice, exit 0, restic not called.
clean
offsite "$t/absent.env" || fail "offsite absent: should exit 0"
grep -q "copie hors site non configurée" "$t/out" || fail "offsite absent: notice missing"
[ ! -e "$t/restic.log" ] || fail "offsite absent: restic must not run"
nothing_secret || fail "offsite absent: secret printed"
ok "offsite.sh: no restic.env, notice, exit 0, nothing sent"

# 4. Env file present: backup of the right paths, then forget with the retention.
clean
offsite "$t/restic.env" || fail "offsite env: should exit 0"
[ -e "$t/env-sourced" ] || fail "offsite env: env file not loaded by the unit"
[ "$(sed -n 1p "$t/restic.log")" = "restic backup $t/data/backups $t/config.toml $t/extra/davmail $t/extra/vault $t/extra/documents" ] \
  || fail "offsite env: wrong backup paths: $(cat "$t/restic.log")"
[ "$(sed -n 2p "$t/restic.log")" = "restic forget --keep-daily 7 --keep-weekly 4 --prune" ] \
  || fail "offsite env: wrong forget line"
grep -q "==> done: hors site" "$t/out" || fail "offsite env: done line missing"
nothing_secret || fail "offsite env: secret or repository printed"
ok "offsite.sh: backup of dir + config + davmail + vault + documents, then forget 7d/4w with prune"

# 5. Optional folders (davmail, vault, documents) absent: not in the backup paths.
clean; rmdir "$t/extra/davmail" "$t/extra/vault" "$t/extra/documents"
offsite "$t/restic.env" || fail "offsite no optional: should exit 0"
grep -q "^restic backup $t/data/backups $t/config.toml$" "$t/restic.log" || fail "offsite no optional: path list wrong"
mkdir "$t/extra/davmail" "$t/extra/vault" "$t/extra/documents"
ok "offsite.sh: davmail, vault and documents included only when present"

# 6. Append-only target: HELVYX_OFFSITE_PRUNE=no skips forget entirely.
clean
offsite "$t/restic.env" HELVYX_OFFSITE_PRUNE=no || fail "offsite no-prune: should exit 0"
grep -q "^restic backup " "$t/restic.log" || fail "offsite no-prune: backup missing"
grep -q "restic forget" "$t/restic.log" && fail "offsite no-prune: forget must not run"
ok "offsite.sh: HELVYX_OFFSITE_PRUNE=no keeps the append-only writer from deleting"

# 6b. Credentials file refused: wrong owner, group/other-writable, symlink. restic never runs.
clean
if offsite "$t/restic.env" FAKESTAT="1000 0 600"; then fail "offsite owner: non-root owner must be refused"; fi
grep -q "appartenir à root" "$t/out" || fail "offsite owner: reason missing"
[ ! -e "$t/restic.log" ] && [ ! -e "$t/env-sourced" ] || fail "offsite owner: must not load or run"
if offsite "$t/restic.env" FAKESTAT="0 0 620"; then fail "offsite mode: group-writable must be refused"; fi
[ ! -e "$t/restic.log" ] || fail "offsite mode: restic must not run"
for bad in "0 0 644" "0 0 640" "0 1 600"; do
  if offsite "$t/restic.env" FAKESTAT="$bad"; then fail "offsite mode: '$bad' must be refused"; fi
done
[ ! -e "$t/restic.log" ] || fail "offsite mode: restic must not run for 644/640/group"
offsite "$t/restic.env" FAKESTAT="0 0 400" || fail "offsite mode: 400 owned by root must be accepted"
clean
# Directory of the file (/etc/helvyx in production): root-owned, not group/other-writable.
if offsite "$t/restic.env" FAKEDIRSTAT="0 0 777"; then fail "offsite dir: world-writable dir must be refused"; fi
if offsite "$t/restic.env" FAKEDIRSTAT="0 0 775"; then fail "offsite dir: group-writable dir must be refused"; fi
if offsite "$t/restic.env" FAKEDIRSTAT="1000 0 755"; then fail "offsite dir: non-root dir must be refused"; fi
[ ! -e "$t/restic.log" ] || fail "offsite dir: restic must not run"
offsite "$t/restic.env" FAKEDIRSTAT="0 0 755" || fail "offsite dir: root 755 dir must be accepted"
[ -e "$t/env-sourced" ] || fail "offsite mode: 400 file must load"
clean
ln -sfn "$t/restic.env" "$t/link.env"
if offsite "$t/link.env"; then fail "offsite symlink: must be refused"; fi
grep -q "lien symbolique" "$t/out" || fail "offsite symlink: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite symlink: restic must not run"
rm -f "$t/link.env"
ok "offsite.sh: credentials file refused when not root-owned, group/other-writable, or a symlink"

# 6c. Incomplete credentials file (no password): exit non-zero so OnFailure alerts; no restic.
clean
printf 'RESTIC_REPOSITORY=%s\n' "$repo" > "$t/partial.env"
if offsite "$t/partial.env"; then fail "offsite partial: incomplete file must exit non-zero"; fi
grep -q "incomplet" "$t/out" || fail "offsite partial: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite partial: restic must not run"
ok "offsite.sh: incomplete credentials file fails the unit"

# 6c2. USB target not mounted: refused before restic, so the copy never lands on the server disk.
clean
printf 'touch "%s/env-sourced"\nRESTIC_REPOSITORY=/mnt/usb/restic\nRESTIC_PASSWORD=%s\n' "$t" "$secret" > "$t/usb.env"
chmod 600 "$t/usb.env"
if offsite "$t/usb.env" FAKEMOUNT=0; then fail "offsite usb: unmounted key must be refused"; fi
grep -q "clé USB non montée" "$t/out" || fail "offsite usb: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite usb: restic must not run"
nothing_secret || fail "offsite usb: secret printed"
clean
offsite "$t/usb.env" FAKEMOUNT=1 || fail "offsite usb: mounted key should run"
[ -e "$t/restic.log" ] || fail "offsite usb: restic should run when mounted"
ok "offsite.sh: USB target refused when /mnt/usb is not mounted"

# 6e. Symlinked DATA dir: refused before restic runs (realpath must equal the path).
clean
ln -sfn "$t/data" "$t/data-link"
if offsite "$t/restic.env" HELVYX_DATA_DIR="$t/data-link"; then fail "offsite symlink data: must be refused"; fi
grep -q "lien symbolique" "$t/out" || fail "offsite symlink data: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite symlink data: restic must not run"
rm -f "$t/data-link"
ok "offsite.sh: symlinked data dir refused"

# 6d. Symlinked config (or data, or davmail folder): refused, never followed.
clean
ln -sfn "$t/config.toml" "$t/conf-link.toml"
if offsite "$t/restic.env" HELVYX_CONFIG="$t/conf-link.toml"; then fail "offsite symlink config: must be refused"; fi
grep -q "lien symbolique" "$t/out" || fail "offsite symlink config: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite symlink config: restic must not run"
rm -f "$t/conf-link.toml"
ok "offsite.sh: symlinked config refused, not followed"

# 6d2. Symlinked davmail folder: refused, never followed.
clean
rmdir "$t/extra/davmail"; ln -sfn "$t/data" "$t/extra/davmail"
if offsite "$t/restic.env"; then fail "offsite symlink davmail: must be refused"; fi
grep -q "lien symbolique" "$t/out" || fail "offsite symlink davmail: reason missing"
[ ! -e "$t/restic.log" ] || fail "offsite symlink davmail: restic must not run"
rm -f "$t/extra/davmail"; mkdir "$t/extra/davmail"
ok "offsite.sh: symlinked davmail folder refused, not followed"

# 7. restic fails: non-zero exit, no "done" line, so the unit fails and the alert fires.
clean; touch "$t/fail"
if offsite "$t/restic.env"; then fail "offsite restic failure: should exit non-zero"; fi
grep -q "==> done" "$t/out" && fail "offsite restic failure: must not report done"
rm -f "$t/fail"; ok "offsite.sh: restic failure, non-zero exit"

# --- backup-status.sh: one file per kind ----------------------------------------------
# 8. Local and offsite results go to separate files and do not overwrite each other.
rm -f "$t/state"/*.json
PATH="$t/stub:$PATH" HELVYX_BACKUP_STATE="$t/state" HELVYX_RESTIC_ENV="$t/restic.env" SERVICE_RESULT=success EXIT_STATUS=0 \
  bash "$src/backup-status.sh" local
PATH="$t/stub:$PATH" HELVYX_BACKUP_STATE="$t/state" HELVYX_RESTIC_ENV="$t/absent.env" SERVICE_RESULT=exit-code EXIT_STATUS=1 \
  bash "$src/backup-status.sh" offsite
[ -f "$t/state/status.json" ] || fail "status: local file missing"
[ -f "$t/state/offsite.json" ] || fail "status: offsite file missing"
grep -q '"result":"success"' "$t/state/status.json" || fail "status: local result overwritten"
grep -q '"result":"exit-code"' "$t/state/offsite.json" || fail "status: offsite failure not recorded"
grep -q '"offsite_configured":true' "$t/state/status.json" || fail "status: local offsite flag wrong"
grep -q '"offsite_configured":false' "$t/state/offsite.json" || fail "status: offsite flag wrong"
[ "$(stat -c %a "$t/state/status.json")" = 644 ] || fail "status: mode must be 644"
[ -z "$(ls -A "$t/state" | grep '^\.' || true)" ] || fail "status: temp file left behind"
nothing_secret || fail "status: secret written"
# offsite_configured must use the same test: an incomplete file counts as not configured.
rm -f "$t/state"/*.json
PATH="$t/stub:$PATH" HELVYX_BACKUP_STATE="$t/state" HELVYX_RESTIC_ENV="$t/partial.env" SERVICE_RESULT=success EXIT_STATUS=0 \
  bash "$src/backup-status.sh" offsite
grep -q '"offsite_configured":false' "$t/state/offsite.json" || fail "status: incomplete file must say offsite false"
ok "backup-status.sh: local and offsite results kept apart, no secret, no temp file"

# 9. Unknown kind is refused and writes nothing.
rm -f "$t/state"/*.json
if HELVYX_BACKUP_STATE="$t/state" bash "$src/backup-status.sh" both 2>/dev/null; then
  fail "status: unknown kind must fail"
fi
[ -z "$(ls -A "$t/state")" ] || fail "status: unknown kind wrote a file"
ok "backup-status.sh: unknown kind refused"

# --- units: only the root unit may see the restic credentials -------------------------
d="$repo_root/deploy"
grep -q '^OnSuccess=helvyx-offsite.service$' "$d/helvyx-backup.service" || fail "units: local unit must start offsite on success"
# %N (name without suffix) gives helvyx-alert@helvyx-backup.service; %n would give a double ".service".
for u in helvyx-backup helvyx-offsite helvyx-update; do
  grep -q "^OnFailure=helvyx-alert@%N.service$" "$d/$u.service" || fail "units: $u needs OnFailure=helvyx-alert@%N.service"
done
grep -q 'journalctl -u %i.service' "$d/helvyx-alert@.service" || fail "units: alert template must point at %i.service"
grep -q '^User=root$' "$d/helvyx-offsite.service" || fail "units: offsite unit must run as root"
grep -q '/etc/helvyx/restic.env' "$repo_root/scripts/offsite.sh" || fail "units: offsite.sh must read /etc/helvyx/restic.env"
grep -q '^ExecStart=/bin/bash /usr/local/lib/helvyx/offsite.sh$' "$d/helvyx-offsite.service" || fail "units: offsite ExecStart wrong"
grep -q '^User=helvyx$' "$d/helvyx-backup.service" || fail "units: local unit must run as helvyx"
grep -q 'restic' "$d/helvyx-backup.service" && fail "units: local unit must not mention restic"
! grep -q 'restic' "$d"/helvyx-backup.service || fail "units: local unit must not reference restic at all"
! grep -q 'EnvironmentFile' "$d"/helvyx-offsite.service || fail "units: offsite unit must not load an env file (offsite.sh checks it)"
grep -q 'install -d -o root -g root -m 755 "$DATA"' "$repo_root/scripts/install.sh" || fail "install: /srv/helvyx must be root-owned 755"
grep -q 'install -d -o helvyx -g helvyx -m 750 "$DATA/data"' "$repo_root/scripts/install.sh" || fail "install: only data/ is helvyx-owned"
grep -q 'helvyx-offsite.service' "$repo_root/scripts/install.sh" || fail "install: offsite unit not installed"
dropin="$d/helvyx-offsite.service.d/usb-readwrite.conf"
[ -f "$dropin" ] || fail "units: USB drop-in missing"
grep -q '^ReadWritePaths=-/mnt/usb$' "$dropin" || fail "units: drop-in must use ReadWritePaths=-/mnt/usb (optional path)"
grep -q 'helvyx-offsite.service.d' "$repo_root/scripts/install.sh" || fail "install: drop-in directory not installed"
grep -q 'offsite.sh' "$repo_root/scripts/install.sh" || fail "install: offsite script not installed"
ok "units: local unit runs as helvyx, starts offsite on success; credentials read by offsite.sh only"

# systemd-analyze verify on the units, when systemd is here. The helvyx binary is
# installed by install.sh, not in this sandbox: that one message is expected, anything else fails.
if command -v systemd-analyze >/dev/null 2>&1; then
  ud="$t/units"; mkdir "$ud"
  cp "$d"/helvyx-backup.service "$d"/helvyx-backup.timer "$d"/helvyx-offsite.service \
    "$d"/helvyx-update.service "$d"/helvyx-update.timer "$d"/helvyx-restore-check.service \
    "$d"/helvyx-restore-check.timer "$d/helvyx-alert@.service" "$ud/"
  out=$(cd "$ud" && systemd-analyze verify helvyx-backup.service helvyx-backup.timer helvyx-offsite.service \
    helvyx-update.service helvyx-update.timer helvyx-restore-check.service helvyx-restore-check.timer \
    'helvyx-alert@.service' 2>&1 || true)
  bad=$(printf '%s\n' "$out" | grep -v '^$' | grep -vE '^(/usr)?/lib/systemd/' | grep -v '/usr/local/bin/helvyx is not executable: No such file or directory' || true)
  [ -z "$bad" ] || fail "systemd-analyze verify: $bad"
  ok "systemd-analyze verify: units parse (helvyx binary not in sandbox)"
else
  ok "systemd-analyze not installed: unit verify skipped"
fi

bash -n "$src/pg-env.sh" "$src/restore-db.sh" "$src/backup.sh" "$src/offsite.sh" "$src/backup-status.sh" "$src/test-backup.sh"
ok "bash -n: syntax ok"
echo "all backup checks passed"
