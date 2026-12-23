#!/usr/bin/env bash
# Gère le jeton de l'URL ICS de Helvyx. À lancer sur le serveur, en root (dans le conteneur, s'il y en a un).
#   ./scripts/calendar-token.sh status    # où est le jeton (jamais sa valeur)
#   ./scripts/calendar-token.sh init      # installation neuve : écrit un jeton s'il n'y en a nulle part (install.sh)
#   ./scripts/calendar-token.sh migrate   # sort le jeton de config.toml vers secrets/calendar.env
#   ./scripts/calendar-token.sh rotate    # nouveau jeton : l'ancienne URL ICS cesse de marcher
# Le jeton n'est jamais affiché. Après rotate, relis la nouvelle URL avec « helvyx connect »
# et réabonne les calendriers (Google, Apple, Outlook) à la nouvelle adresse.
set -euo pipefail

dir=/srv/helvyx/secrets
file="$dir/calendar.env"
cfg=/srv/helvyx/config.toml

in_config() { grep -Eq '^[[:space:]]*token[[:space:]]*=[[:space:]]*"[^"]+"' "$cfg" 2>/dev/null; }

# Fichier temporaire en cours : supprimé à la sortie, même après une erreur.
TMP_FILE=""
cleanup_tmp() { if [ -n "$TMP_FILE" ]; then rm -f -- "$TMP_FILE"; fi; }
trap cleanup_tmp EXIT

# Écritures atomiques : le nouveau contenu est préparé dans un fichier temporaire
# du même dossier, puis renommé. Un arrêt en plein milieu ne laisse ni fichier
# à moitié écrit ni config.toml vide.
write_token() { # $1 = valeur ; écrit root:helvyx 640
  install -d -m 750 -o root -g helvyx "$dir"
  TMP_FILE=$(mktemp "$dir/.calendar.env.XXXXXX")
  printf 'HELVYX_CALENDAR_TOKEN=%s\n' "$1" > "$TMP_FILE"
  chown root:helvyx "$TMP_FILE"; chmod 640 "$TMP_FILE"
  mv -f "$TMP_FILE" "$file"; TMP_FILE=""
}

# Vide la valeur du jeton dans config.toml. Le temporaire est dans /srv/helvyx (même
# système de fichiers), garde le propriétaire et les droits de config.toml.
blank_config_token() {
  TMP_FILE=$(mktemp /srv/helvyx/.config.toml.XXXXXX)
  sed -E 's/^([[:space:]]*token[[:space:]]*=[[:space:]]*)"[^"]+"/\1""/' "$cfg" > "$TMP_FILE"
  chown --reference="$cfg" "$TMP_FILE"; chmod --reference="$cfg" "$TMP_FILE"
  mv -f "$TMP_FILE" "$cfg"; TMP_FILE=""
}

new_token() { head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n'; }

# Un réglage de systemd peut aussi porter le jeton (Environment= ou un autre EnvironmentFile=), ou envoyer Helvyx lire
# ailleurs (HELVYX_CONFIG, HELVYX_SECRETS_DIR). Les valeurs lues restent dans le shell : rien n'est affiché. Vrai aussi
# quand la lecture échoue : dans le doute, on n'écrit pas.
in_unit() {
  local shown line path f found
  shown=$(systemctl show helvyx -p Environment -p EnvironmentFiles 2>/dev/null) || return 0
  while IFS= read -r line; do
    case $line in
      Environment=*)
        line=" ${line#Environment=} "
        [[ $line =~ [[:space:]]\"?HELVYX_CALENDAR_TOKEN=[^[:space:]\"] ]] && return 0
        # Les réglages de l'unité livrée ne comptent pas ; tout autre dossier ou fichier met en doute.
        line=${line//" HELVYX_CONFIG=$cfg "/ }; line=${line//" HELVYX_SECRETS_DIR=$dir "/ }
        [[ $line != *HELVYX_CONFIG=* && $line != *HELVYX_SECRETS_DIR=* ]] || return 0 ;;
      EnvironmentFiles=*)
        path=${line#EnvironmentFiles=}; path=${path% (ignore_errors=*}
        while IFS= read -r f; do
          found=0
          grep -Eqs "^[^#;]*(HELVYX_CALENDAR_TOKEN[[:space:]]*=[[:space:]]*[\"']*[^\"'[:space:]]|HELVYX_CONFIG|HELVYX_SECRETS_DIR)" "$f" || found=$?
          [ "$found" = 1 ] || return 0
        done < <(compgen -G "$path") ;;
    esac
  done <<< "$shown"
  return 1
}

case "${1:-status}" in
  status)
    if [ -s "$file" ]; then echo "jeton dans $file"; else echo "pas de fichier $file"; fi
    if in_config; then echo "ATTENTION : un jeton est encore dans $cfg (lance : $0 migrate)"; else echo "rien dans config.toml"; fi
    ;;
  migrate)
    in_config || { echo "Aucun jeton dans $cfg : rien à migrer."; exit 0; }
    tok=$(sed -nE 's/^[[:space:]]*token[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$cfg" | head -n1)
    write_token "$tok"; unset tok
    blank_config_token
    systemctl restart helvyx
    echo "Jeton déplacé vers $file, config.toml nettoyé, helvyx redémarré."
    ;;
  init)
    # Une installation existante garde son jeton, et un calendar.env déjà rempli n'est jamais écrasé.
    [ ! -s "$file" ] || exit 0
    install -d -m 750 -o root -g helvyx "$dir"
    # config.toml : TOML a trop de formes pour être lu ici. Seule une installation sûrement neuve reçoit un jeton :
    # pas de config.toml, ou aucune ligne hors commentaire qui parle de « calendar ».
    # grep : 0 = trouvé, 1 = absent, autre = lecture impossible ; on n'écrit que sur « absent ».
    found=0
    if [ -e "$cfg" ]; then grep -Eiqs '^[[:space:]]*([^#[:space:]].*)?calendar' "$cfg" || found=$?; else found=1; fi
    [ "$found" = 1 ] || exit 0
    found=0
    grep -ERqs "HELVYX_CALENDAR_TOKEN[[:space:]]*=[[:space:]]*[\"']*[^\"'[:space:]]" "$dir" || found=$?
    [ "$found" = 1 ] || exit 0
    if in_unit; then exit 0; fi
    write_token "$(new_token)"
    echo "Jeton ICS écrit dans $file."
    ;;
  rotate)
    write_token "$(new_token)"
    # Une valeur restée dans config.toml serait ignorée (le fichier gagne), mais on la vide.
    if in_config; then blank_config_token; fi
    systemctl restart helvyx
    echo "Nouveau jeton en place. L'ancienne URL ICS ne fonctionne plus : lis la nouvelle avec « helvyx connect »."
    ;;
  *)
    echo "usage: $0 status|init|migrate|rotate"; exit 2 ;;
esac
