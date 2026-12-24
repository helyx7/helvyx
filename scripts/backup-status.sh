#!/usr/bin/env bash
# Records the result of a helvyx backup or restore-check unit for the health check.
#
#   backup-status.sh [local|offsite|restore]     (default: local)
#
# Runs as root through ExecStopPost=+ of helvyx-backup.service (local) and
# helvyx-offsite.service (offsite), so it writes whatever the outcome. Writes
# only in its own root-owned directory, never in the data directory. Installed
# outside the repo (/usr/local/lib/helvyx/).
set -euo pipefail
. "$(dirname "$0")/restic-env.sh"

kind="${1:-local}"
dir="${HELVYX_BACKUP_STATE:-/var/lib/helvyx-backup}"
env_file="${HELVYX_RESTIC_ENV:-/etc/helvyx/restic.env}"
case "$kind" in
  local) out=status.json ;;
  offsite) out=offsite.json ;;
  restore) out=restore.json ;;
  *) echo "!! type inconnu : $kind" >&2; exit 1 ;;
esac
offsite=false
# Same test as offsite.sh, in a subshell so the secrets never reach this script.
if ( restic_env_load "$env_file" && restic_env_complete ) 2>/dev/null; then offsite=true; fi

mkdir -p -m 711 "$dir"
tmp=$(mktemp "$dir/.$out.XXXXXX")
printf '{"at":"%s","result":"%s","exit_status":"%s","offsite_configured":%s,"covered":%s}\n' \
  "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "${SERVICE_RESULT:-unknown}" "${EXIT_STATUS:-}" "$offsite" \
  "${HELVYX_RESTORE_COVERED:-true}" > "$tmp"
chmod 644 "$tmp"
mv -f "$tmp" "$dir/$out"
