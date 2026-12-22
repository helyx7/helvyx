#!/usr/bin/env bash
# Local backup of the database, blobs, config, DavMail folder and source passwords.
#
#   ./scripts/backup.sh [destination]
#
# Default destination: <data_dir>/backups. That protects against a bad write,
# NOT against disk loss: scripts/offsite.sh copies it off-site, as root, with
# credentials this script never sees (#38). See docs/exploitation/SERVER.md.

set -euo pipefail

DATA="${HELVYX_DATA_DIR:-$HOME/.local/share/helvyx}"
CONF="${HELVYX_CONFIG:-$HOME/.config/helvyx/config.toml}"
DAVMAIL="${HELVYX_DAVMAIL_DIR:-$(dirname "$CONF")/davmail}"
DEST="${1:-$DATA/backups}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"

# Tokens and personal data: the copies are for this user only.
umask 077
mkdir -p "$DEST"

if [ ! -f "$DATA/helvyx.db" ]; then
  echo "!! no database at $DATA/helvyx.db"
  exit 1
fi

echo "==> sqlite backup"
sqlite3 "$DATA/helvyx.db" ".backup '$DEST/helvyx-$STAMP.db'"

if [ -d "$DATA/blobs" ]; then
  echo "==> blobs archive"
  tar -C "$DATA" -czf "$DEST/blobs-$STAMP.tar.gz" blobs
fi

# config.toml holds source URLs and tokens: needed for a full restore.
if [ -f "$CONF" ]; then
  echo "==> config"
  install -m600 "$CONF" "$DEST/config-$STAMP.toml"
fi

# DavMail (config and Microsoft token) and the CalDAV/WebDAV passwords.
for dir in "$DAVMAIL" "$DATA/source-secrets"; do
  [ -d "$dir" ] || continue
  name=$(basename "$dir")
  echo "==> $name"
  # tar returns 1 when a file changed while it was read (DavMail is running): still a copy.
  tar -C "$(dirname "$dir")" --exclude='*.log*' -czf "$DEST/$name-$STAMP.tar.gz" "$name" || [ $? = 1 ]
  ls -1t "$DEST/$name"-*.tar.gz | tail -n +8 | xargs -r rm -f || true
done

# Keep the last 7 database snapshots and 3 blob archives.
ls -1t "$DEST"/helvyx-*.db 2>/dev/null | tail -n +8 | xargs -r rm -f || true
ls -1t "$DEST"/blobs-*.tar.gz 2>/dev/null | tail -n +4 | xargs -r rm -f || true
ls -1t "$DEST"/config-*.toml 2>/dev/null | tail -n +8 | xargs -r rm -f || true

echo "==> done: $DEST"
du -sh "$DEST" 2>/dev/null || true
