#!/usr/bin/env bash
# Install or reinstall Helvyx. Idempotent.
#
#   ./scripts/install.sh          # user install (desktop, no sudo)
#   ./scripts/install.sh system   # system install (Pi, needs sudo)
#   --log <file>                  # where to write the log; --no-log: no log
#
# Default log: ~/.local/state/helvyx/install.log, or /var/log/helvyx-install.log for a system
# install that may write there. Secrets are removed from it, never from the screen.
#
# What it does: build --release, install the binary, create config/data dirs,
# install and start a systemd unit, then print the readiness checklist.

set -euo pipefail

MODE="" LOG="" USE_LOG=1
while [ $# -gt 0 ]; do
  case "$1" in
    --log)
      LOG="${2:-}"
      [ -n "$LOG" ] || { echo "!! --log demande un fichier" >&2; exit 2; }
      case "$LOG" in /*) ;; *) LOG="$PWD/$LOG" ;; esac
      shift ;;
    --no-log) USE_LOG=0 ;;
    user|system|"") MODE="$1" ;;
    *) echo "!! option inconnue : $1 (user, system, --log <fichier>, --no-log)" >&2; exit 2 ;;
  esac
  shift
done
MODE="${MODE:-user}"
cd "$(dirname "$0")/.."

# Can this log be written? A new file is private: it describes the machine.
log_ready() { (umask 077; : >> "$1") 2>/dev/null; }

if [ "$USE_LOG" = 1 ]; then
  if [ -n "$LOG" ]; then
    log_ready "$LOG" || { echo "!! journal impossible à écrire : $LOG" >&2; exit 2; }
  else
    LOG=/var/log/helvyx-install.log
    if [ "$MODE" != system ] || ! log_ready "$LOG"; then
      # systemd starts the automatic update without HOME.
      LOG="${XDG_STATE_HOME:-${HOME:-/root}/.local/state}/helvyx/install.log"
      (umask 077; mkdir -p "$(dirname "$LOG")") 2>/dev/null || true
      log_ready "$LOG" || { echo "!! pas de journal : $LOG impossible à écrire" >&2; USE_LOG=0; }
    fi
  fi
fi

# Hide secrets. Each rule hides too much rather than too little: after a secret's name, the rest
# of the line goes. In the C locale "." matches any byte, even broken UTF-8.
redact() {
  LC_ALL=C sed -u -E \
    -e 's#://[^[:space:]"'\'']*@#://***@#g' \
    -e 's#/cal/[^/[:space:]"'\''?]+#/cal/***#gI' \
    -e 's#(ntfy\.sh/)[^[:space:]"'\'']+#\1***#gI' \
    -e 's#(bearer|basic)[[:space:]]+.*#\1 ***#I' \
    -e 's#((pass|pwd|token|jeton|secret|topic|cookie|authorization|credential|api[_-]?key|[_-]key)[A-Za-z0-9_.-]*[^A-Za-z0-9=:]*[=:]).*#\1 ***#I' \
    -e 's#(--?[a-z0-9_-]*(pass|token|secret|key)[a-z0-9_-]*)[[:space:]].*#\1 ***#I'
}
stamp() { while IFS= read -r line || [ -n "$line" ]; do TZ=UTC printf '%(%Y-%m-%dT%H:%M:%SZ)T %s\n' -1 "$line"; done; }

# Run the installation itself (below, --no-log) and copy what it prints to the log. No temporary
# file. A log that fails (full disk) never stops the installation: `cat` keeps reading.
if [ "$USE_LOG" = 1 ]; then
  echo "=== début : install.sh $MODE, version $(cat VERSION 2>/dev/null)" | stamp >> "$LOG" || true
  set +e
  {
    bash scripts/install.sh --no-log "$MODE" 2>&1 | tee /dev/fd/3 3>&1 >&4 \
      | { redact | stamp >> "$LOG"; cat >/dev/null; } 2>/dev/null
    code=${PIPESTATUS[0]}
  } 4>&1
  echo "=== fin : code $code" | stamp 2>/dev/null >> "$LOG"
  echo "==> journal : $LOG"
  exit "$code"
fi

# No database address: stop before anything is replaced, the running version keeps working.
if [ "$MODE" = system ]; then secrets=/srv/helvyx/secrets; else secrets="$HOME/.config/helvyx/secrets"; fi
if ! { [ "$MODE" = system ] && sudo test -s "$secrets/database.env"; } && ! [ -s "$secrets/database.env" ]; then
  echo "!! $secrets/database.env manque : Helvyx a besoin d'une base PostgreSQL." >&2
  echo "   Étapes : docs/exploitation/SERVER.md, « Base de données »." >&2
  exit 1
fi

# Binaire déjà compilé (self-update.sh, sans droits) ou compilation ici.
if [ -n "${HELVYX_PREBUILT_BIN:-}" ]; then
  built="$HELVYX_PREBUILT_BIN"
else
  echo "==> build (release)"
  cargo build --release -p helvyx-cli
  built=target/release/helvyx
fi

if [ "$MODE" = "system" ]; then
  BIN=/usr/local/bin/helvyx
  DATA=/srv/helvyx
  CONF=/srv/helvyx/config.toml
  echo "==> install $BIN (sudo)"
  sudo install -Dm755 "$built" "$BIN"
  if ! id helvyx >/dev/null 2>&1; then
    sudo useradd --system --home "$DATA" --shell /usr/sbin/nologin helvyx
  fi
  # Compte de compilation de la mise à jour automatique : aucun droit, son dossier
  # porte la toolchain, le cache cargo et le dossier de build (voir docs/exploitation/SERVER.md).
  if ! id helvyx-build >/dev/null 2>&1; then
    sudo useradd --system --home /var/lib/helvyx-build --shell /usr/sbin/nologin helvyx-build
  fi
  sudo install -d -o helvyx-build -g helvyx-build -m 755 /var/lib/helvyx-build
  # /srv/helvyx belongs to root: the hub may write data/ and config.toml, not replace
  # the directory's contents (secrets, restic). Safe on an existing install: the
  # owner and mode of the parent are fixed, its contents are left alone.
  sudo install -d -o root -g root -m 755 "$DATA"
  sudo install -d -o helvyx -g helvyx -m 750 "$DATA/data"
  # The hub writes config.toml on first run; create it helvyx-owned so that works.
  [ -e "$CONF" ] || sudo install -m600 -o helvyx -g helvyx /dev/null "$CONF"
  # Secrets: config.toml 640 helvyx, data/ 750, secrets/ root:helvyx 750 with root:helvyx 640 files.
  # The hub reads them, it never writes there. Values are never printed.
  sudo install -d -o root -g helvyx -m 750 "$DATA/secrets"
  sudo chown helvyx:helvyx "$CONF" && sudo chmod 640 "$CONF"
  sudo chmod 750 "$DATA/data"
  # Installation neuve (#106) : le jeton ICS naît dans secrets/, avant que le premier lancement n'en écrive un dans config.toml.
  # $BIN vient d'être installé. Un échec ici n'arrête pas l'installation : le premier lancement crée alors le jeton.
  sudo env HELVYX_CONFIG="$CONF" HELVYX_SECRETS_DIR="$DATA/secrets" "$BIN" token calendar init \
    || echo "!! jeton ICS non créé dans $DATA/secrets : voir docs/exploitation/SERVER.md, « Déplacer les jetons »" >&2
  for f in ntfy.env calendar.env database.env; do
    [ -e "$DATA/secrets/$f" ] && sudo chown root:helvyx "$DATA/secrets/$f" && sudo chmod 640 "$DATA/secrets/$f"
  done
  # Fail loudly if the hub user cannot read what it needs: a silent failure here
  # would only show up as a broken calendar feed or missing notifications later.
  sudo runuser -u helvyx -- test -r "$CONF" || { echo "!! helvyx ne peut pas lire $CONF (droits à corriger)" >&2; exit 1; }
  for f in ntfy.env calendar.env database.env; do
    [ -e "$DATA/secrets/$f" ] || continue
    sudo runuser -u helvyx -- test -r "$DATA/secrets/$f" || { echo "!! helvyx ne peut pas lire $DATA/secrets/$f (droits à corriger)" >&2; exit 1; }
  done
  # This also migrates the database, however long it takes. Keep it before the restart: self-update.sh then waits
  # only 60 s for the service.
  sudo -u helvyx env HELVYX_CONFIG="$CONF" HELVYX_DATA_DIR="$DATA/data" "$BIN" doctor >/dev/null || true
  sudo install -m644 deploy/helvyx.service /etc/systemd/system/helvyx.service
  sudo install -Dm755 scripts/calendar-token.sh /usr/local/lib/helvyx/calendar-token.sh
  sudo install -Dm755 scripts/backup.sh /usr/local/lib/helvyx/backup.sh
  sudo install -Dm755 scripts/restore-db.sh /usr/local/lib/helvyx/restore-db.sh
  sudo install -Dm644 scripts/pg-env.sh /usr/local/lib/helvyx/pg-env.sh
  sudo install -Dm755 scripts/self-update.sh /usr/local/lib/helvyx/self-update.sh
  sudo install -Dm755 scripts/backup-status.sh /usr/local/lib/helvyx/backup-status.sh
  sudo install -Dm755 scripts/offsite.sh /usr/local/lib/helvyx/offsite.sh
  sudo install -Dm755 scripts/restore-check.sh /usr/local/lib/helvyx/restore-check.sh
  sudo install -Dm644 scripts/restic-env.sh /usr/local/lib/helvyx/restic-env.sh
  sudo install -d -o root -g root -m 755 /etc/helvyx
  sudo install -d -o root -g root -m 711 /var/lib/helvyx-backup
  # Root-owned state of the automatic update; the hub only reads status.json in it.
  sudo install -d -o root -g root -m 711 /var/lib/helvyx-update
  # "disabled" is a choice of the user only after a finished installation: one that stopped between the copy of the
  # units and "enable" looks the same. Every version enables helvyx.service after the timers, so that is the sign
  # of a finished one. The "pending" file says that this script was stopped before it turned the timer on.
  restore_timer=$(sudo systemctl is-enabled helvyx-restore-check.timer 2>/dev/null || true)
  restore_pending=/var/lib/helvyx-update/restore-timer-pending
  if [ "$restore_timer" = disabled ] \
    && { sudo test -e "$restore_pending" || ! sudo systemctl is-enabled helvyx.service >/dev/null 2>&1; }; then
    echo "==> helvyx-restore-check.timer était arrêté et aucune installation terminée ne l'explique : il est remis en marche"
    restore_timer=""
  fi
  case "$restore_timer" in disabled|masked*) ;; *) sudo install -o root -g root -m 644 /dev/null "$restore_pending" ;; esac
  sudo install -m644 deploy/helvyx-backup.service deploy/helvyx-offsite.service deploy/helvyx-backup.timer \
    deploy/helvyx-update.service deploy/helvyx-update.timer deploy/helvyx-alert@.service \
    deploy/helvyx-restore-check.service deploy/helvyx-restore-check.timer \
    /etc/systemd/system/
  # Drop-in for the off-site unit: ProtectSystem=strict makes the USB key
  # (mp0 bind) read-only in the unit namespace; restic needs to write there.
  if [ -d deploy/helvyx-offsite.service.d ]; then
    sudo install -d -m 755 /etc/systemd/system/helvyx-offsite.service.d
    sudo install -m644 deploy/helvyx-offsite.service.d/*.conf /etc/systemd/system/helvyx-offsite.service.d/
  fi
  sudo systemctl daemon-reload
  sudo systemctl enable --now helvyx-backup.timer helvyx-update.timer
  case "$restore_timer" in
    disabled|masked*) echo "==> helvyx-restore-check.timer reste arrêté, comme choisi (le remettre : systemctl enable --now helvyx-restore-check.timer)" ;;
    *)
      sudo systemctl enable --now helvyx-restore-check.timer
      sudo rm -f "$restore_pending"
      sudo systemctl is-active --quiet helvyx-restore-check.timer \
        || echo "!! helvyx-restore-check.timer ne tourne pas : systemctl status helvyx-restore-check.timer" >&2 ;;
  esac
  # enable --now does not restart a running service: after an update the old
  # binary would keep running. restart starts it, or replaces the old process.
  sudo systemctl enable helvyx
  sudo systemctl restart helvyx
  echo "==> installed as a system service (helvyx.service)"
  # As helvyx, the database role: PostgreSQL refuses root (« role "root" does not exist »).
  sudo -u helvyx env HELVYX_CONFIG="$CONF" HELVYX_DATA_DIR="$DATA/data" "$BIN" doctor || true
  exit 0
fi

BIN="$HOME/.local/bin/helvyx"
DATA="$HOME/.local/share/helvyx"
CONF="$HOME/.config/helvyx/config.toml"

echo "==> install $BIN"
install -Dm755 "$built" "$BIN"
mkdir -p "$HOME/.config/helvyx" "$DATA"

# First run writes config.toml (and its calendar token) and creates the database.
HELVYX_CONFIG="$CONF" HELVYX_DATA_DIR="$DATA" "$BIN" doctor >/dev/null 2>&1 || true

# Stop a previous instance so the port preflight does not see ourselves.
systemctl --user stop helvyx 2>/dev/null || true

PORT=$(grep -E '^port *= *[0-9]+' "$CONF" 2>/dev/null | head -1 | tr -dc '0-9')
PORT=${PORT:-8787}
if command -v ss >/dev/null 2>&1 && ss -ltn 2>/dev/null | grep -qE "[:.]$PORT "; then
  echo "!! le port $PORT est déjà utilisé par un autre programme"
  echo "   choix d'un autre port :"
  echo "     sed -i 's/^port = .*/port = 8788/' \"$CONF\""
  echo "     sed -i 's|^base_url = .*|base_url = \"http://127.0.0.1:8788\"|' \"$CONF\""
  echo "   puis relancer ./scripts/install.sh"
  ss -ltnp 2>/dev/null | grep -E "[:.]$PORT " | head -3
  exit 1
fi

echo "==> install user service"
mkdir -p "$HOME/.config/systemd/user"
# Escape sed replacement specials (& | \) in $HOME.
esc=$(printf '%s' "$HOME" | sed 's/[&|\\]/\\&/g')
sed "s|@HOME@|$esc|g" deploy/helvyx-user.service > "$HOME/.config/systemd/user/helvyx.service"
systemctl --user daemon-reload
# enable + restart (not enable --now), so a running old binary is replaced.
systemctl --user enable helvyx
systemctl --user restart helvyx

sleep 1
if systemctl --user is-active --quiet helvyx; then
  echo "==> helvyx is running on http://127.0.0.1:$PORT"
else
  echo "!! service did not start, check: systemctl --user status helvyx"
fi

HELVYX_CONFIG="$CONF" HELVYX_DATA_DIR="$DATA" "$BIN" doctor || true

cat <<'EOF'

Next steps
  1. create the account:   ./scripts/first-run.sh [nom] [dossier]
     ou seulement :        ~/.local/bin/helvyx user add <nom>
  2. add a source:         ~/.local/bin/helvyx source kinds
  3. connect a phone:      ~/.local/bin/helvyx connect
  4. update later:         ./scripts/update.sh
EOF
