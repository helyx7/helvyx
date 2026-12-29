#!/usr/bin/env bash
# Pull, rebuild, reinstall and restart (desktop user service). Keeps data untouched.
# On a server it only starts the signed update.
#
#   ./scripts/update.sh
#
# Refuses to run with local changes (commit or stash them first).

set -euo pipefail

cd "$(dirname "$0")/.."

# On a server (system service) nothing unsigned may be built or run as root: the
# signed update does the whole job (scripts/self-update.sh, installed outside the repo).
if [ -f /etc/systemd/system/helvyx.service ]; then
  echo "==> serveur : installation du dernier tag signé (helvyx-update.service)"
  rc=0
  sudo systemctl start helvyx-update.service || rc=$?
  sudo journalctl -u helvyx-update.service -n 20 --no-pager || true
  exit "$rc"
fi

# Same check as install.sh, before anything is pulled or replaced: without a database
# address the new version cannot start, the running one keeps working.
secrets="$HOME/.config/helvyx/secrets"
if ! [ -s "$secrets/database.env" ]; then
  echo "!! $secrets/database.env manque : Helvyx a besoin d'une base PostgreSQL." >&2
  echo "   Étapes : docs/exploitation/SERVER.md, « Base de données »." >&2
  exit 1
fi

if [ -n "$(git status --porcelain)" ]; then
  echo "!! working tree is dirty — commit or stash before updating"
  git status --short
  exit 1
fi

echo "==> git pull"
git pull --ff-only

echo "==> build"
cargo build --release -p helvyx-cli

# The new version changes the database at its first start, and an older one can no longer open it.
if [ -z "${HELVYX_NO_BACKUP:-}" ]; then
  echo "==> backup"
  bash scripts/backup.sh || {
    echo "!! no backup, so nothing was installed: the running version stays." >&2
    echo "   pg_dump comes with the PostgreSQL client. HELVYX_NO_BACKUP=1 updates without a backup." >&2
    exit 1
  }
fi

echo "==> user install"
install -Dm755 target/release/helvyx "$HOME/.local/bin/helvyx"
# Reinstall the unit too (same @HOME@ substitution as install.sh).
mkdir -p "$HOME/.config/systemd/user"
# Escape sed replacement specials (& | \) in $HOME.
esc=$(printf '%s' "$HOME" | sed 's/[&|\\]/\\&/g')
sed "s|@HOME@|$esc|g" deploy/helvyx-user.service > "$HOME/.config/systemd/user/helvyx.service"
if ! systemctl --user daemon-reload; then
  echo "!! systemctl --user daemon-reload failed: the new unit file may not be active"
fi
systemctl --user restart helvyx 2>/dev/null || true
echo "==> done"
systemctl --user --no-pager --lines=5 status helvyx 2>/dev/null || true

echo
~/.local/bin/helvyx doctor | tail -20 || true
