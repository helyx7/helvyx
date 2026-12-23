#!/usr/bin/env bash
# Migration Helix -> Helvyx : une fois, en root, sur le serveur (voir docs/exploitation/MIGRATION-HELVYX.md).
#
#   migrate-to-helvyx.sh --binary /chemin/vers/helvyx [--repo /root/helvyx] [--dry-run]
#
# Arrete les services helix, deplace dossiers et comptes, reecrit les chemins, installe
# le binaire et les unites helvyx, verifie /healthz. Si quelque chose echoue apres l'arret,
# tout revient a l'etat d'avant (sauvegarde dans /var/backups/helix-to-helvyx-<date>).
# Relancer apres reussite ne fait rien. --dry-run affiche chaque action sans rien toucher.
set -euo pipefail

# Tests uniquement : prefixe des chemins systeme (faux root).
ROOT="${MIGRATE_ROOT:-}"
DRY=0
BIN=""
REPO=/root/helvyx
ARMED=0
bk=""

# Chaque entree : "ancien:nouveau". Dossiers (apres mv) puis fichiers (dans les nouveaux dossiers).
MOVES=(
  "/srv/helix:/srv/helvyx"
  "/etc/helix:/etc/helvyx"
  "/var/lib/helix-update:/var/lib/helvyx-update"
  "/var/lib/helix-build:/var/lib/helvyx-build"
  "/var/lib/helix-backup:/var/lib/helvyx-backup"
  "/var/cache/helix-offsite:/var/cache/helvyx-offsite"
  "/usr/local/lib/helix:/usr/local/lib/helvyx"
)
FILES=(
  "/srv/helvyx/data/helix.db:/srv/helvyx/data/helvyx.db"
  "/srv/helvyx/data/helix.db-wal:/srv/helvyx/data/helvyx.db-wal"
  "/srv/helvyx/data/helix.db-shm:/srv/helvyx/data/helvyx.db-shm"
  "/var/lib/helvyx-update/helix.db:/var/lib/helvyx-update/helvyx.db"
  "/var/lib/helvyx-update/helix.failed.db:/var/lib/helvyx-update/helvyx.failed.db"
  "/var/lib/helvyx-update/helix.failed.db-wal:/var/lib/helvyx-update/helvyx.failed.db-wal"
  "/var/lib/helvyx-update/helix.previous:/var/lib/helvyx-update/helvyx.previous"
  "/var/lib/helvyx-update/helix.service.previous:/var/lib/helvyx-update/helvyx.service.previous"
  "/var/lib/helvyx-update/helix.build:/var/lib/helvyx-update/helvyx.build"
)
# Reecriture des chemins dans les fichiers de config (sens avant), et son inverse (retour arriere).
PATHS_SED='s|/srv/helix/data/helix.db|/srv/helvyx/data/helvyx.db|g; s|/srv/helix|/srv/helvyx|g; s|/etc/helix|/etc/helvyx|g; s|/var/lib/helix-|/var/lib/helvyx-|g; s|/var/cache/helix-offsite|/var/cache/helvyx-offsite|g; s|/usr/local/lib/helix/|/usr/local/lib/helvyx/|g; s|/root/helix|/root/helvyx|g'
REV_SED='s|/srv/helvyx/data/helvyx.db|/srv/helix/data/helix.db|g; s|/srv/helvyx|/srv/helix|g; s|/etc/helvyx|/etc/helix|g; s|/var/lib/helvyx-|/var/lib/helix-|g; s|/var/cache/helvyx-offsite|/var/cache/helix-offsite|g; s|/usr/local/lib/helvyx/|/usr/local/lib/helix/|g; s|/root/helvyx|/root/helix|g'

usage() { sed -n '2,8p' "$0" | sed 's/^# \{0,1\}//'; }
die() { echo "!! $*" >&2; exit 1; }
say() { printf '%s\n' "$*"; }
# Chemin reel d'un chemin systeme logique (ROOT vide en production).
p() { printf '%s%s' "$ROOT" "$1"; }
# Execute une action, ou l'affiche en --dry-run.
act() { if [ "$DRY" = 1 ]; then printf '[dry-run] %s\n' "$*"; else "$@"; fi; }

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) DRY=1 ;;
    --binary) BIN=${2:?--binary attend un chemin}; shift ;;
    --repo) REPO=${2:?--repo attend un chemin}; shift ;;
    -h|--help) usage; exit 0 ;;
    *) die "argument inconnu : $1" ;;
  esac
  shift
done

# mv_pair ANCIEN NOUVEAU : deplace si la source existe, sinon constate l'etat.
mv_pair() {
  local from to
  from=$(p "$1"); to=$(p "$2")
  if [ "$DRY" = 1 ]; then say "[dry-run] mv $from $to (si present)"; return 0; fi
  if [ -e "$from" ]; then
    act mv "$from" "$to"; say "  $1 -> $2"
  elif [ -e "$to" ]; then
    say "  deja fait : $2"
  else
    say "  absent, ignore : $1"
  fi
}

# rename_user ANCIEN NOUVEAU DOSSIER : compte puis groupe.
rename_user() {
  if id -u "$1" >/dev/null 2>&1; then
    act usermod -l "$2" -d "$3" "$1"
    act groupmod -n "$2" "$1" 2>/dev/null || say "  groupe $1 absent : rien a renommer"
    say "  compte $1 -> $2"
  elif id -u "$2" >/dev/null 2>&1; then
    say "  deja fait : compte $2"
  else
    say "  compte absent : $1"
  fi
}

# Reecrit un fichier de config avec la sed donnee ($2), sur le chemin logique $1.
rewrite() {
  local f
  f=$(p "$1")
  if [ "$DRY" = 1 ]; then say "[dry-run] reecrit : $1"; return 0; fi
  if [ ! -f "$f" ]; then say "  absent : $1"; return 0; fi
  say "  reecrit : $1"
  if [ "$DRY" = 0 ]; then sed -i -e "$2" "$f"; fi
}

# Secrets : chemins et noms de variables HELIX_ -> HELVYX_ (sens inverse au retour arriere).
rewrite_env() {
  local f
  for f in "$(p /srv/helvyx/secrets)"/*.env; do
    [ -f "$f" ] || continue
    local logical="${f#"$ROOT"}"
    if [ "$DRY" = 1 ]; then say "  reecrit : $logical (chemins et HELIX_ -> HELVYX_)"; continue; fi
    say "  reecrit : $logical"
    sed -i -e "$PATHS_SED" -e 's/^HELIX_/HELVYX_/' "$f"
  done
}

# Base SQLite : chemins des dossiers locaux dans sources.config.
db_rewrite() {
  local db from to
  db=$(p /srv/helvyx/data/helvyx.db); from=$1; to=$2
  if [ "$DRY" = 0 ] && [ ! -f "$db" ]; then say "  base absente : rien a reecrire"; return 0; fi
  say "  sources.config : $from -> $to"
  act sqlite3 "$db" "UPDATE sources SET config = replace(config, '$from', '$to') WHERE config LIKE '%$from%';"
}

# Syncthing (API locale) : les dossiers sous $1 passent sous $2. La cle API n'est jamais affichee.
syncthing_rewrite() {
  local from=$1 to=$2 cfg key work ids id newpath c
  cfg=""
  for c in "${SYNCTHING_CONFIG:-}" "$(p /var/lib/syncthing/.local/state/syncthing/config.xml)" "$(p /root/.local/state/syncthing/config.xml)" "$(p /root/.config/syncthing/config.xml)"; do
    if [ -n "$c" ] && [ -r "$c" ]; then cfg=$c; break; fi
  done
  if [ -z "$cfg" ]; then say "  Syncthing : config.xml introuvable, dossiers non modifies"; return 0; fi
  key=$(sed -n 's:.*<apikey>\([^<]*\)</apikey>.*:\1:p' "$cfg" | head -1)
  if [ -z "$key" ]; then say "  Syncthing : cle API absente, dossiers non modifies"; return 0; fi
  if ! command -v jq >/dev/null 2>&1; then say "  Syncthing : jq absent, dossiers a changer a la main"; return 0; fi
  work=$(mktemp -d)
  if ! curl -fsS -m 5 -K <(printf 'header = "X-API-Key: %s"\n' "$key") \
      "http://127.0.0.1:8384/rest/config/folders" > "$work/folders.json" 2>/dev/null; then
    say "  Syncthing injoignable : dossiers non modifies (a faire a la main)"
    rm -rf "$work"; return 0
  fi
  ids=$(jq -r --arg from "$from" '.[] | select(.path | startswith($from)) | .id' "$work/folders.json")
  if [ -z "$ids" ]; then say "  Syncthing : aucun dossier sous $from"; rm -rf "$work"; return 0; fi
  while IFS= read -r id; do
    newpath=$(jq -r --arg id "$id" --arg from "$from" --arg to "$to" \
      '.[] | select(.id == $id) | .path | sub("^" + $from; $to)' "$work/folders.json")
    say "  Syncthing : dossier $id -> $newpath"
    if [ "$DRY" = 1 ]; then say "[dry-run] curl PATCH /rest/config/folders/$id (cle API lue, jamais affichee)"; fi
    if [ "$DRY" = 0 ]; then
      curl -fsS -m 10 -K <(printf 'header = "X-API-Key: %s"\n' "$key") -X PATCH \
        -H 'Content-Type: application/json' -d "$(jq -cn --arg p "$newpath" '{path:$p}')" \
        "http://127.0.0.1:8384/rest/config/folders/$id" >/dev/null
    fi
  done <<< "$ids"
  rm -rf "$work"
}

# Retour arriere : remet l'ancien etat. Appele seulement apres l'arret, si la migration echoue.
rollback() {
  say "!! echec : retour a l'ancien etat"
  act systemctl stop helvyx.service helvyx-backup.timer helvyx-update.timer davmail.service 2>/dev/null || true
  act systemctl disable helvyx.service helvyx-backup.timer helvyx-update.timer 2>/dev/null || true
  # Dans l'ordre inverse : d'abord les textes et la base (chemins encore au nouvel emplacement).
  rewrite /srv/helvyx/config.toml "$REV_SED"
  for f in "$(p /srv/helvyx/secrets)"/*.env; do
    [ -f "$f" ] && { act sed -i -e "$REV_SED" -e 's/^HELVYX_/HELIX_/' "$f"; } || true
  done
  rewrite /srv/helvyx/davmail/davmail.properties "$REV_SED"
  if [ -e "$(p /usr/local/bin/davmail-check)" ]; then rewrite /usr/local/bin/davmail-check "$REV_SED"; fi
  db_rewrite /srv/helvyx /srv/helix
  syncthing_rewrite /srv/helvyx /srv/helix
  local i f m
  for ((i = ${#FILES[@]} - 1; i >= 0; i--)); do f=${FILES[i]}; mv_pair "${f#*:}" "${f%%:*}"; done
  for ((i = ${#MOVES[@]} - 1; i >= 0; i--)); do m=${MOVES[i]}; mv_pair "${m#*:}" "${m%%:*}"; done
  rename_user helvyx helix /srv/helix
  rename_user helvyx-build helix-build /var/lib/helix-build
  act pkill -KILL -u helvyx-build 2>/dev/null || true
  if [ -d "$bk/units" ]; then act cp -a "$bk/units/." "$(p /etc/systemd/system)/"; fi
  if [ -d "$bk/lib" ]; then act cp -a "$bk/lib/." "$(p /usr/local/lib/helix)/"; fi
  act rm -f "$(p /usr/local/bin/helvyx)"
  for u in helvyx.service helvyx-update.service helvyx-update.timer helvyx-backup.service helvyx-backup.timer helvyx-offsite.service helvyx-alert@.service; do
    act rm -f "$(p "/etc/systemd/system/$u")"
  done
  act rm -rf "$(p /etc/systemd/system/helvyx-offsite.service.d)"
  act systemctl daemon-reload
  act systemctl enable --now helix.service helix-backup.timer helix-update.timer 2>/dev/null || true
  act systemctl start davmail.service 2>/dev/null || true
  say "!! ancien service relance. Sauvegarde conservee : $bk"
}

on_exit() {
  local rc=$?
  if [ "$ARMED" = 1 ] && [ "$rc" -ne 0 ]; then
    ARMED=0
    set +e
    rollback
  fi
  exit "$rc"
}
trap on_exit EXIT

# ---------- verifications ----------
[ -n "$ROOT" ] || [ "$EUID" = 0 ] || die "a lancer en root"
for c in sqlite3 curl install; do command -v "$c" >/dev/null 2>&1 || die "$c manquant"; done
[ -n "$BIN" ] || die "--binary requis (le binaire helvyx compile, par exemple depuis le tag signe)"
if [ "$DRY" = 0 ] && { [ ! -f "$BIN" ] || [ -L "$BIN" ]; }; then die "$BIN : fichier attendu (pas un lien)"; fi
for f in deploy/helvyx.service deploy/helvyx-update.service deploy/helvyx-update.timer deploy/helvyx-backup.service \
  deploy/helvyx-backup.timer deploy/helvyx-offsite.service deploy/helvyx-alert@.service \
  deploy/helvyx-offsite.service.d/usb-readwrite.conf scripts/restic-env.sh; do
  [ -f "$REPO/$f" ] || die "$REPO/$f absent : --repo doit pointer vers le depot Helvyx"
done
if [ -e "$(p /srv/helvyx)" ] && [ ! -e "$(p /srv/helix)" ]; then
  say "Deja migre : /srv/helvyx existe, /srv/helix absent. Rien a faire."
  exit 0
fi
for m in "${MOVES[@]}"; do
  old=${m%%:*}; new=${m#*:}
  if [ -e "$(p "$old")" ] && [ -e "$(p "$new")" ]; then die "conflit : $old et $new existent tous les deux"; fi
done

say "== arret des services helix"
act systemctl disable --now helix-update.timer helix-backup.timer 2>/dev/null || true
act systemctl stop helix-update.service helix-backup.service helix-offsite.service helix.service 2>/dev/null || true
# DavMail tourne sous le compte helix : sans cet arret, usermod refuse de le renommer.
act systemctl stop davmail.service 2>/dev/null || true
act systemctl disable helix.service 2>/dev/null || true
if [ "$DRY" = 0 ]; then
  for _ in $(seq 30); do systemctl is-active --quiet helix.service || break; sleep 1; done
  systemctl is-active --quiet helix.service && die "helix ne s'arrete pas"
fi
[ "$DRY" = 1 ] || ARMED=1

say "== sauvegarde"
bk="$(p "/var/backups/helix-to-helvyx-$(date -u +%Y%m%dT%H%M%SZ)")"
act install -d -m 700 "$bk" "$bk/units" "$bk/lib"
if [ -f "$(p /srv/helix/data/helix.db)" ]; then
  act sqlite3 "$(p /srv/helix/data/helix.db)" ".backup '$bk/helix.db'"
fi
keep() { if [ -e "$(p "$1")" ]; then act cp -a "$(p "$1")" "$bk/$2"; fi; }
keep /srv/helix/config.toml config.toml
keep /srv/helix/secrets secrets
keep /srv/helix/davmail davmail
keep /etc/helix etc-helix
keep /usr/local/bin/helix helix-binary
for u in "$(p /etc/systemd/system)"/helix*; do [ -e "$u" ] && act cp -a "$u" "$bk/units/"; done || true
if [ -e "$(p /etc/systemd/system/davmail.service)" ]; then act cp -a "$(p /etc/systemd/system/davmail.service)" "$bk/units/"; fi
if [ -d "$(p /usr/local/lib/helix)" ]; then act cp -a "$(p /usr/local/lib/helix)/." "$bk/lib/"; fi

say "== dossiers"
for m in "${MOVES[@]}"; do mv_pair "${m%%:*}" "${m#*:}"; done
say "== fichiers"
for f in "${FILES[@]}"; do mv_pair "${f%%:*}" "${f#*:}"; done

say "== comptes"
act pkill -KILL -u helix-build 2>/dev/null || true
rename_user helix helvyx /srv/helvyx
rename_user helix-build helvyx-build /var/lib/helvyx-build

say "== chemins dans la configuration"
rewrite /srv/helvyx/config.toml "$PATHS_SED"
rewrite_env
rewrite /srv/helvyx/davmail/davmail.properties "$PATHS_SED"
if [ -e "$(p /usr/local/bin/davmail-check)" ]; then rewrite /usr/local/bin/davmail-check "$PATHS_SED"; fi
if [ -e "$(p /etc/systemd/system/davmail.service)" ]; then
  rewrite /etc/systemd/system/davmail.service "$PATHS_SED; s/^User=helix\$/User=helvyx/; s/^Group=helix\$/Group=helvyx/"
fi
db_rewrite /srv/helix /srv/helvyx
syncthing_rewrite /srv/helix /srv/helvyx

say "== binaire et unites helvyx"
act install -Dm755 "$BIN" "$(p /usr/local/bin/helvyx)"
for s in backup.sh self-update.sh offsite.sh backup-status.sh calendar-token.sh; do
  act install -Dm755 "$REPO/scripts/$s" "$(p "/usr/local/lib/helvyx/$s")"
done
act install -Dm644 "$REPO/scripts/restic-env.sh" "$(p /usr/local/lib/helvyx/restic-env.sh)"
for u in helvyx.service helvyx-update.service helvyx-update.timer helvyx-backup.service helvyx-backup.timer \
  helvyx-offsite.service helvyx-alert@.service; do
  act install -Dm644 "$REPO/deploy/$u" "$(p "/etc/systemd/system/$u")"
done
act install -d -m 755 "$(p /etc/systemd/system/helvyx-offsite.service.d)"
act install -m644 "$REPO/deploy/helvyx-offsite.service.d/usb-readwrite.conf" \
  "$(p /etc/systemd/system/helvyx-offsite.service.d/usb-readwrite.conf)"
act systemctl daemon-reload

say "== demarrage"
PORT=$(sed -n 's/^port *= *\([0-9][0-9]*\).*/\1/p' "$(p /srv/helvyx/config.toml)" 2>/dev/null | head -1 || true)
PORT=${PORT:-8787}
act systemctl enable helvyx.service helvyx-backup.timer helvyx-update.timer
act systemctl restart helvyx.service
act systemctl start helvyx-backup.timer helvyx-update.timer
act systemctl start davmail.service 2>/dev/null || true
if [ "$DRY" = 0 ]; then
  healthy=0
  for _ in $(seq 30); do
    if curl -fsS -m 3 "http://127.0.0.1:$PORT/healthz" >/dev/null 2>&1; then healthy=1; break; fi
    sleep 2
  done
  [ "$healthy" = 1 ] || die "/healthz ne repond pas sur le port $PORT"
fi

say "== nettoyage de l'ancien systeme"
ARMED=0
for u in helix.service helix-update.service helix-update.timer helix-backup.service helix-backup.timer \
  helix-offsite.service helix-alert@.service; do
  act rm -f "$(p "/etc/systemd/system/$u")"
done
act rm -rf "$(p /etc/systemd/system/helix-offsite.service.d)"
act rm -f "$(p /usr/local/bin/helix)"
act systemctl daemon-reload
if [ -d "$(p /root/helix)" ] && [ ! -e "$(p /root/helvyx)" ]; then act mv "$(p /root/helix)" "$(p /root/helvyx)"; fi
if [ "$DRY" = 1 ]; then say "Simulation terminee : rien n'a ete modifie."; else say "Migration terminee. Sauvegarde : $bk"; fi
