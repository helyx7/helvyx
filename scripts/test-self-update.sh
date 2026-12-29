#!/usr/bin/env bash
# Runs self-update.sh in a sandbox: stubbed systemctl/cargo/curl/pg_dump/pg_restore/psql, real git and ssh-keygen.
set -euo pipefail
src=$(cd "$(dirname "$0")" && pwd)/self-update.sh
t=$(mktemp -d); trap 'rm -rf "$t"' EXIT
mkdir -p "$t/stub" "$t/data" "$t/sys"
printf '#!/bin/sh\nexit 0\n' > "$t/stub/systemctl"
# runuser: checks the exact account switch the script builds, records it, then runs the command.
printf '#!/bin/sh\necho "$*" >> "%s/argv"\n[ "$1" = -u ] && [ "$3" = -- ] || exit 9\ncase "$2:$4" in helvyx-build:*|helvyx:pg_dump|helvyx:bash) ;; *) exit 9 ;; esac\nshift 3\nexec "$@"\n' "$t" > "$t/stub/runuser"
# cargo: writes the "binary" into the target dir it was given and records where it ran.
printf '#!/bin/sh\npwd > "$HOME/cwd"; mkdir -p "$CARGO_TARGET_DIR/release"\n[ -e "$HOME/evil" ] && { ln -sfn "$HOME/victim" "$CARGO_TARGET_DIR/release/helvyx"; exit 0; }\necho built > "$CARGO_TARGET_DIR/release/helvyx" && chmod +x "$CARGO_TARGET_DIR/release/helvyx"\n' > "$t/stub/cargo"
printf '#!/bin/sh\n[ ! -e "%s/unhealthy" ]\n' "$t" > "$t/stub/curl"
printf '#!/bin/sh\nexit 0\n' > "$t/stub/sleep"
# The "database" is a file: pg_dump prints it, pg_restore passes it on, psql stores its last line
# (a command given with -c, like the ANALYZE after a restore, changes nothing).
printf '#!/bin/sh\ncat "%s/data/db"\n' "$t" > "$t/stub/pg_dump"
printf '#!/bin/sh\ncat\n' > "$t/stub/pg_restore"
printf '#!/bin/sh\ncase " $* " in *" -c "*) exit 0 ;; esac\ntail -n 1 > "%s/data/db"\n' "$t" > "$t/stub/psql"
mkdir -p "$t/secrets"; echo 'HELVYX_DATABASE_URL=postgres:///helvyx?host=/run/postgresql' > "$t/secrets/database.env"
chmod +x "$t/stub/"*
ssh-keygen -q -t ed25519 -N '' -C t -f "$t/key"
ssh-keygen -q -t ed25519 -N '' -C t -f "$t/evil"
g() { git -C "$1" -c user.name=t -c user.email=t@t "${@:2}"; }
tag() { g "$t/origin" -c gpg.format=ssh -c user.signingkey="$t/$1" tag -s "$2" -m "$2"; }
untag() { git -C "$t/origin" tag -d "$1" >/dev/null; git -C "$t/repo" tag -d "$1" >/dev/null; }
git init -q -b main "$t/origin"; mkdir "$t/origin/scripts"
printf '#!/bin/sh\n[ -f "$HELVYX_PREBUILT_BIN" ] || exit 3\ncat "$HELVYX_PREBUILT_BIN" > %s/bin\necho newunit > %s/sys/helvyx.service\necho migrated > %s/data/db\n' "$t" "$t" "$t" > "$t/origin/scripts/install.sh"
chmod +x "$t/origin/scripts/install.sh"; g "$t/origin" add -A; g "$t/origin" commit -qm a
git clone -q "$t/origin" "$t/repo"
echo old > "$t/bin"; echo oldunit > "$t/sys/helvyx.service"; echo olddb > "$t/data/db"
sed -e "s|^repo=.*|repo=$t/repo|; s|^bin=.*|bin=$t/bin|; s|^secrets=.*|secrets=$t/secrets|; s|^lib=.*|lib=$(dirname "$src")|; s|^state=.*|state=$t/state|; s|^unit=.*|unit=$t/sys/helvyx.service|; s|^signers=.*|signers=$t/allowed_signers|" \
    -e "s|^build_home=.*|build_home=$t/builder|; s|^build_path=.*|build_path=$t/stub:/usr/bin:/bin|" \
    -e 's|install -o helvyx -g helvyx |install |' "$src" > "$t/run.sh"
run() { PATH="$t/stub:$PATH" bash "$t/run.sh" >"$t/log" 2>&1; }
check() { [ "$(cat "$2")" = "$3" ] || { echo "FAIL $1: $(cat "$2")"; cat "$t/log"; exit 1; }; echo "ok  $1"; }
refused() { if run; then echo "FAIL $1: should exit non-zero"; cat "$t/log"; exit 1; fi; check "$1" "$t/bin" old; }

tag key v0.0.0.1
refused "no allowed_signers: refused"
echo "t@t $(cat "$t/key.pub")" > "$t/allowed_signers"

g "$t/origin" commit -qm unsigned --allow-empty; g "$t/origin" tag v0.0.0.2
refused "unsigned tag: refused"; untag v0.0.0.2
tag evil v0.0.0.2
refused "unknown key: refused"; untag v0.0.0.2

run; check "signed tag installs the binary built from it" "$t/bin" built
check "built in a copy of the tag, not in the repo" <(cat "$t/builder/cwd") "$t/builder/src"
grep -q '^-u helvyx-build -- env -i HOME=.* PATH=.* CARGO_HOME=.* RUSTUP_HOME=.* CARGO_TARGET_DIR=.* sh -c cd .*cargo build --release --locked -p helvyx-cli' "$t/argv" \
  || { echo "FAIL build command line"; cat "$t/argv"; exit 1; }
echo "ok  build runs as helvyx-build with a clean environment, --locked"
[ "$(stat -c %a "$t/builder/src")" = 755 ] && echo "ok  build copy readable by the build account"
check "at the tag" <(git -C "$t/repo" rev-parse HEAD) "$(git -C "$t/origin" rev-parse 'v0.0.0.1^{commit}')"
echo marker > "$t/bin"; run; check "same tag: nothing" "$t/bin" marker

# A newer v* tag forged unsigned (force-created in origin) must not be installed.
g "$t/origin" commit -qm forged --allow-empty; g "$t/origin" tag -f v0.0.0.25
echo marker > "$t/bin"
if run; then echo "FAIL forged tag: should exit non-zero"; cat "$t/log"; exit 1; fi
check "forged newer tag: refused" "$t/bin" marker; untag v0.0.0.25

# An old tag, signed for real, published again under a newer name: refused (no downgrade).
git -C "$t/origin" update-ref refs/tags/v9.9.9.9 "$(git -C "$t/origin" rev-parse refs/tags/v0.0.0.1)"
rm -f "$t/state/deployed"; echo marker > "$t/bin"
if run; then echo "FAIL replayed tag: should exit non-zero"; cat "$t/log"; exit 1; fi
check "old signed tag under a newer name: refused" "$t/bin" marker; untag v9.9.9.9

# A build that leaves a symlink where the binary goes: refused before the service stops.
g "$t/origin" commit -qm c --allow-empty; tag key v0.0.0.4
echo marker > "$t/bin"; touch "$t/builder/evil" "$t/victim"; echo planted > "$t/victim"
if run; then echo "FAIL symlink output: should exit non-zero"; cat "$t/log"; exit 1; fi
check "symlink output: refused, binary kept" "$t/bin" marker
rm -f "$t/builder/evil" "$t/victim" "$t/builder/target/release/helvyx"; untag v0.0.0.4
# An archive with a symlink in it is refused before anything is built.
ln -s /etc/passwd "$t/origin/evil-link"; g "$t/origin" add -A; g "$t/origin" commit -qm link; tag key v0.0.0.5
echo marker > "$t/bin"
if run; then echo "FAIL symlink in archive: should exit non-zero"; cat "$t/log"; exit 1; fi
check "symlink in archive: refused" "$t/bin" marker
rm -f "$t/origin/evil-link"; g "$t/origin" add -A; g "$t/origin" commit -qm unlink; untag v0.0.0.5
g "$t/origin" commit -qm b --allow-empty; tag key v0.0.0.3; touch "$t/unhealthy"
echo old > "$t/bin"; echo oldunit > "$t/sys/helvyx.service"; echo olddb > "$t/data/db"
if run; then echo "FAIL: should exit non-zero"; exit 1; fi
check "rollback binary" "$t/bin" old; check "rollback unit" "$t/sys/helvyx.service" oldunit
check "rollback db" "$t/data/db" olddb; check "failed db kept" "$t/state/helvyx.failed.dump" migrated
echo marker > "$t/bin"; run; check "bad tag not retried" "$t/bin" marker
# Status file for the hub: the last run's outcome, JSON on one line, in the root state dir.
grep -q '"result":"failed"' "$t/state/status.json" && grep -q '"version":"v0.0.0.3"' "$t/state/status.json"
echo "ok  status file records the last outcome"
[ "$(stat -c %a "$t/state/status.json")" = 644 ] && [ "$(stat -c %a "$t/state")" = 711 ]
echo "ok  state dir 711, status file 644"
# The data dir is never written: a symlink planted there under the old name is not followed.
ln -s "$t/victim" "$t/data/update-status.json.tmp"; echo marker > "$t/bin"; run
[ ! -e "$t/victim" ] && [ "$(cat "$t/bin")" = marker ] && [ -L "$t/data/update-status.json.tmp" ]
echo "ok  data dir never written (planted symlink not followed)"

# The timer of the weekly restore check, through the real install.sh of a tag: on after an update when it was
# wanted, off when the user turned it off. This systemctl remembers what is enabled and active.
unset XDG_STATE_HOME # install.sh would write its log there
rm -f "$t/unhealthy"; T="$t/timer"; root=$(cd "$(dirname "$src")/.." && pwd); mkdir -p "$T/stub"
stub() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$T/stub/$1"; chmod +x "$T/stub/$1"; }
stub systemctl "units='$T/fs/etc/systemd/system' state='$T/state'"'
do=$1; shift; now=0; names=()
[ "$do" != daemon-reload ] || [ ! -e "$state/no-reload" ] || exit 1
for a in "$@"; do case "$a" in --now) now=1 ;; -*) ;; *.*) names+=("$a") ;; *) names+=("$a.service") ;; esac; done
for u in "${names[@]}"; do
  case "$do" in
    is-enabled)
      [ ! -e "$state/$u.masked" ] || { echo masked; exit 1; }
      [ -e "$units/$u" ] || { echo not-found; exit 4; }
      [ -e "$state/$u.enabled" ] || { echo disabled; exit 1; }
      echo enabled ;;
    is-active) [ -e "$state/$u.active" ] || exit 3 ;;
    enable)
      [ ! -e "$state/$u.masked" ] && [ -e "$units/$u" ] || exit 1
      touch "$state/$u.enabled"; [ "$now" = 0 ] || [ -e "$state/broken" ] || touch "$state/$u.active" ;;
    disable) rm -f "$state/$u.enabled"; [ "$now" = 0 ] || rm -f "$state/$u.active" ;;
    stop) rm -f "$state/$u.active" ;;
  esac
done'
stub sudo '[ "$1" != -u ] || shift 2; exec "$@"'
stub runuser '[ "$1" = -u ] && [ "$3" = -- ] || exit 9; shift 3; exec "$@"'
stub install 'a=(); while [ $# -gt 0 ]; do case $1 in -o|-g) shift 2 ;; *) a+=("$1"); shift ;; esac; done; exec /usr/bin/install "${a[@]}"'
for c in chown id useradd; do stub "$c" 'exit 0'; done
stub cargo 'mkdir -p "$CARGO_TARGET_DIR/release"; printf "#!/bin/sh\nexit 0\n" > "$CARGO_TARGET_DIR/release/helvyx"; chmod +x "$CARGO_TARGET_DIR/release/helvyx"'
cp -R "$root/deploy" "$root/VERSION" "$t/origin/"; cp "$root/scripts/"*.sh "$t/origin/scripts/"
sed -i -E "s#(/srv/helvyx|/usr/local|/etc/|/var/lib|/var/log)#$T/fs\1#g" "$t/origin/scripts/install.sh" "$t/origin/scripts/calendar-token.sh"
sed "s|^build_path=.*|build_path=$T/stub:$t/stub:/usr/bin:/bin|" "$t/run.sh" > "$T/run.sh"
g "$t/origin" add -A; g "$t/origin" commit -qm "real install.sh"
timer=helvyx-restore-check.timer; n=100
ctl() { "$T/stub/systemctl" "$@"; }
fresh() { rm -rf "$T/fs" "$T/state"; mkdir -p "$T/state" "$T/home" "$T/fs/etc/systemd/system" "$T/fs/srv/helvyx/secrets"; echo HELVYX_DATABASE_URL=x > "$T/fs/srv/helvyx/secrets/database.env"; }
direct() { HOME="$T/home" HELVYX_PREBUILT_BIN=/bin/true PATH="$T/stub:$t/stub:$PATH" bash "$t/origin/scripts/install.sh" system > "$t/log" 2>&1; }
update() {
  n=$((n + 1)); g "$t/origin" commit -qm "$n" --allow-empty; tag key "v0.0.0.$n"
  HOME="$T/home" PATH="$T/stub:$t/stub:$PATH" bash "$T/run.sh" > "$t/log" 2>&1 && grep -q "helvyx mis à jour : v0.0.0.$n" "$t/log"
}
timer_is() { # label, enabled or disabled or masked, on or off
  local enabled active=off
  enabled=$(ctl is-enabled "$timer" || true); if ctl is-active "$timer"; then active=on; fi
  [ "$enabled $active" = "$2 $3" ] || { echo "FAIL $1: $enabled $active"; cat "$t/log"; exit 1; }
  echo "ok  $1"
}
must() { "$@" || { echo "FAIL $*"; cat "$t/log"; exit 1; }; }
fresh; must direct; timer_is "restore timer: a new install turns it on" enabled on
must direct; timer_is "restore timer: still on after a second install.sh" enabled on
must update; timer_is "restore timer: still on after an update" enabled on
ctl stop "$timer"; must update; timer_is "restore timer: enabled but stopped, on again after an update" enabled on
fresh; must update; timer_is "restore timer: the first update that brings it turns it on" enabled on
ctl disable --now "$timer"; must update; timer_is "restore timer: turned off by the user, off after an update" disabled off
must update; timer_is "restore timer: turned off by the user, off after a second update" disabled off
must direct; timer_is "restore timer: turned off by the user, off after install.sh" disabled off
must grep -q "$timer reste arrêté" "$t/log"; echo "ok  restore timer: install.sh says that it stays off"
touch "$T/state/$timer.masked"; must update; timer_is "restore timer: masked, the update succeeds and leaves it" masked off
fresh; touch "$T/state/no-reload"
if direct; then echo "FAIL a first install without daemon-reload: should exit non-zero"; exit 1; fi
rm "$T/state/no-reload"; timer_is "restore timer: a first install that stops before enable leaves it disabled" disabled off
must update; timer_is "restore timer: the next update turns it on" enabled on
must grep -q "$timer était arrêté" "$t/log"; echo "ok  restore timer: install.sh says that it was off"
# A hub that an older version installed: the timer and the hub are enabled, install.sh left no file of its own.
old_hub() { fresh; cp "$root/deploy/"*.service "$root/deploy/"*.timer "$T/fs/etc/systemd/system/"; ctl enable --now "$timer"; ctl enable --now helvyx; }
old_hub; must update; timer_is "restore timer: older installation, still on after an update" enabled on
old_hub; ctl disable --now "$timer"; must update; timer_is "restore timer: older installation, turned off by the user, off after an update" disabled off
must grep -q "$timer reste arrêté" "$t/log"; echo "ok  restore timer: older installation, install.sh says that it stays off"
# A hub from before the timer existed, and an update that stops before it turns the timer on.
old_hub; ctl disable --now "$timer"; rm "$T/fs/etc/systemd/system/$timer"; touch "$T/state/no-reload"
if direct; then echo "FAIL an update without daemon-reload: should exit non-zero"; exit 1; fi
rm "$T/state/no-reload"; timer_is "restore timer: an update that stops before enable leaves it disabled" disabled off
must update; timer_is "restore timer: the update after it turns it on" enabled on
fresh; touch "$T/state/broken"; must direct
must grep -q "!! $timer ne tourne pas" "$t/log"; echo "ok  restore timer: a timer that does not start is said"

# update.sh on the server: hands over to the signed update, never pulls or builds itself.
upd=$(dirname "$src")/update.sh
printf '#!/bin/sh\necho "$*" >> "%s/sudo"\n' "$t" > "$t/stub/sudo"; chmod +x "$t/stub/sudo"
mkdir -p "$t/manual/scripts"; git init -q "$t/manual"; : > "$t/helvyx.service"
sed "s|/etc/systemd/system/helvyx.service|$t/helvyx.service|g" "$upd" > "$t/manual/scripts/update.sh"
g "$t/manual" add -A; g "$t/manual" commit -qm a
rm -f "$t/builder/cwd"
HOME="$t/builder" PATH="$t/stub:$PATH" bash "$t/manual/scripts/update.sh" > "$t/log" 2>&1 \
  || { echo "FAIL update.sh on the server"; cat "$t/log"; exit 1; }
[ ! -e "$t/builder/cwd" ] || { echo "FAIL update.sh built unsigned code"; exit 1; }
grep -qx 'systemctl start helvyx-update.service' "$t/sudo" || { echo "FAIL update.sh must start the signed update"; cat "$t/sudo"; exit 1; }
echo "ok  update.sh on the server only starts the signed update"

# Desktop update (scripts/update.sh): without a database address nothing is pulled or replaced.
d="$t/desktop"; mkdir -p "$d/repo/scripts" "$d/home/.local/bin" "$d/stubs"
sed "s|/etc/systemd/system/helvyx.service|$d/no-server|g" "$upd" > "$d/repo/scripts/update.sh"
for c in git cargo systemctl sudo; do printf '#!/bin/sh\necho "%s $*" >> "%s/calls"\n' "$c" "$d" > "$d/stubs/$c"; chmod +x "$d/stubs/$c"; done
echo old > "$d/home/.local/bin/helvyx"
mkdir -p "$d/repo/target/release" "$d/repo/deploy"; echo new > "$d/repo/target/release/helvyx"; echo unit > "$d/repo/deploy/helvyx-user.service"
desktop() { HOME="$d/home" PATH="$d/stubs:$PATH" bash "$d/repo/scripts/update.sh" > "$t/log" 2>&1; }
if desktop; then echo "FAIL desktop update without database.env: should exit non-zero"; exit 1; fi
check "desktop update without database.env: old binary kept" "$d/home/.local/bin/helvyx" old
[ ! -e "$d/calls" ] && echo "ok  desktop update without database.env: nothing pulled or restarted" || { echo "FAIL calls:"; cat "$d/calls"; exit 1; }
mkdir -p "$d/home/.config/helvyx/secrets"; echo HELVYX_DATABASE_URL=x > "$d/home/.config/helvyx/secrets/database.env"
# The backup comes before the new program: without one the running version stays.
backup_ends() { printf '#!/bin/sh\necho backup >> "%s/calls"\nexit %s\n' "$d" "$1" > "$d/repo/scripts/backup.sh"; rm -f "$d/calls"; }
backup_ends 1
if desktop; then echo "FAIL desktop update with a failed backup: should exit non-zero"; exit 1; fi
check "desktop update with a failed backup: old binary kept" "$d/home/.local/bin/helvyx" old
if grep -q restart "$d/calls"; then echo "FAIL desktop update with a failed backup: restarted"; cat "$d/calls"; exit 1; fi
backup_ends 0
desktop || true
check "desktop update with database.env: new binary" "$d/home/.local/bin/helvyx" new
must grep -qx backup "$d/calls"; echo "ok  desktop update: a backup first"
echo old > "$d/home/.local/bin/helvyx"; backup_ends 1
HELVYX_NO_BACKUP=1 desktop || true
check "desktop update with HELVYX_NO_BACKUP=1: new binary" "$d/home/.local/bin/helvyx" new
if grep -qx backup "$d/calls"; then echo "FAIL HELVYX_NO_BACKUP=1 made a backup"; exit 1; fi
