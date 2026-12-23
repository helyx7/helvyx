#!/usr/bin/env bash
# Une première installation système écrit le jeton ICS dans secrets/, une installation existante garde le sien (#106).
#   bash scripts/test-install-key.sh          # sans root : install.sh tourne dans un dossier temporaire, commandes factices
#   HELVYX_BIN=target/debug/helvyx bash scripts/test-install-key.sh   # avec le vrai binaire
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/repo"
cp -r "$repo/scripts" "$repo/deploy" "$T/repo/"
# Les chemins du système deviennent ceux du dossier temporaire.
sed -i -E "s#(/srv/helvyx|/usr/local|/etc/|/var/lib)#$T/fs\1#g" "$T/repo/scripts/install.sh" "$T/repo/scripts/calendar-token.sh"
mkdir -p "$T/fs/etc/systemd/system"

stub() { # $1 = nom, $2 = corps ; chaque appel est noté, pour vérifier que le jeton n'est dans aucune ligne de commande
  printf '#!/usr/bin/env bash\necho "%s $*" >> "%s/calls"\n%s\n' "$1" "$T" "$2" > "$T/bin/$1"; chmod +x "$T/bin/$1"
}
stub sudo '[ "$1" = -u ] && shift 2; exec "$@"'
stub runuser 'shift 3; exec "$@"'
stub install 'a=(); while [ $# -gt 0 ]; do case $1 in -o|-g) shift 2;; *) a+=("$1"); shift;; esac; done; exec /usr/bin/install "${a[@]}"'
for c in chown id useradd; do stub $c 'exit 0'; done
# « systemctl show » répond ce que le test a mis dans $T/show (les variables de l'unité, dépôts compris).
stub systemctl "[ \"\$1\" != show ] || cat '$T/show' 2>/dev/null || true"
# Comme Config::load : sans jeton ailleurs, le premier lancement en écrit un dans config.toml.
stub helvyx 'd=$(dirname "$HELVYX_CONFIG"); grep -qs "^HELVYX_CALENDAR_TOKEN=." "$d/secrets/calendar.env" || grep -q "^token = \"." "$HELVYX_CONFIG" || printf "[calendar]\ntoken = \"generated\"\n" >> "$HELVYX_CONFIG"'
bin=${HELVYX_BIN:-$T/bin/helvyx}; [[ $bin = /* ]] || bin=$PWD/$bin

fails=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=1; fi; }
conf=$T/fs/srv/helvyx/config.toml
env_file=$T/fs/srv/helvyx/secrets/calendar.env
fresh() { rm -rf "$T/fs/srv" "$T/calls" "$T/out" "$T/show" "$T/dropin.env"; seed "$T/fs/srv/helvyx/secrets/database.env" 'HELVYX_DATABASE_URL=postgres://helvyx@127.0.0.1/helvyx'; }
seed() { mkdir -p "$(dirname "$1")"; printf '%s\n' "$2" > "$1"; }
run() { (cd "$T" && env -u HELVYX_CALENDAR_TOKEN -u HELVYX_SECRETS_DIR PATH="$T/bin:$PATH" HELVYX_PREBUILT_BIN="$bin" bash "$T/repo/scripts/install.sh" --no-log system) >> "$T/out" 2>&1 || { echo "FAIL install.sh"; cat "$T/out"; exit 1; }; }
value() { sed -n 's/^HELVYX_CALENDAR_TOKEN=//p' "$env_file" 2>/dev/null || true; }
config_token() { grep -Eq '^[[:space:]]*token[[:space:]]*=[[:space:]]*"[^"]+"' "$conf"; }

echo "== installation neuve"
fresh; run; tok=$(value)
check "jeton de 48 caractères dans secrets/calendar.env" '[[ $tok =~ ^[0-9a-f]{48}$ ]]'
check "droits 640" '[ "$(stat -c %a "$env_file" 2>/dev/null)" = 640 ]'
check "aucun jeton dans config.toml" '! config_token'
check "jeton jamais affiché ni passé en argument" '[ -z "$tok" ] || ! grep -q "$tok" "$T/out" "$T/calls"'
run
check "second passage : même jeton" '[ -n "$tok" ] && [ "$(value)" = "$tok" ]'

echo "== installations existantes"
for quote in '"' "'"; do
  fresh; seed "$conf" "[calendar]
token = ${quote}ancien${quote}"; run
  check "jeton $quote dans config.toml : gardé, rien dans secrets/" '[ ! -e "$env_file" ] && grep -q "ancien" "$conf"'
done
fresh; seed "$env_file" 'HELVYX_CALENDAR_TOKEN="ancien"'; run
check "calendar.env existant : inchangé" '[ "$(cat "$env_file")" = "HELVYX_CALENDAR_TOKEN=\"ancien\"" ]'
fresh; seed "$(dirname "$env_file")/ntfy.env" $'HELVYX_NTFY_TOKEN=n\nHELVYX_CALENDAR_TOKEN=ancien'; run
check "jeton dans un autre fichier de secrets/ : pas de second jeton" '[ ! -e "$env_file" ]'
fresh; seed "$env_file" '# à compléter'; run
check "calendar.env rempli d'autre chose : jamais écrasé" '[ "$(cat "$env_file")" = "# à compléter" ]'
echo "== au moindre doute, rien n'est écrit"
for c in 'calendar.token = "ancien"' 'calendar = { token = "ancien" }' $'[calendar]\n"token" = "ancien"' $'[Calendar]\ntoken = """ancien"""' $'["calendar"]\ntoken="ancien"'; do
  fresh; seed "$conf" "$c"; run; check "config.toml : ${c//$'\n'/ / }" '[ ! -e "$env_file" ]'
done
fresh; seed "$conf" $'# [calendar]\nport = 8787'; run; check "config.toml sans calendar : le jeton est écrit" '[[ $(value) =~ ^[0-9a-f]{48}$ ]]'
for name in HELVYX_SECRETS_DIR HELVYX_CONFIG; do
  fresh; echo "Environment=$name=$T/ailleurs RUST_LOG=info" > "$T/show"; run; check "$name ailleurs dans l'unité" '[ ! -e "$env_file" ]'
done
fresh; echo "Environment=HELVYX_CONFIG=$conf HELVYX_SECRETS_DIR=$(dirname "$env_file")" > "$T/show"; run; check "les mêmes dossiers que d'habitude : le jeton est écrit" '[[ $(value) =~ ^[0-9a-f]{48}$ ]]'

echo "== jeton mis par un réglage de systemd"
std="EnvironmentFiles=$T/fs/srv/helvyx/secrets/ntfy.env (ignore_errors=yes)
EnvironmentFiles=$T/fs/srv/helvyx/secrets/calendar.env (ignore_errors=yes)"
for line in 'Environment=RUST_LOG=info HELVYX_CALENDAR_TOKEN=secret-depose' 'Environment=A=1 "HELVYX_CALENDAR_TOKEN=secret-depose"'; do
  fresh; printf '%s\n%s\n' "$line" "$std" > "$T/show"; run
  check "Environment= : pas de second jeton" '[ ! -e "$env_file" ]'
  check "sa valeur n'apparaît nulle part" '! grep -q secret-depose "$T/out" "$T/calls"'
done
fresh; seed "$T/dropin.env" 'HELVYX_CALENDAR_TOKEN=secret-depose'; printf 'EnvironmentFiles=%s (ignore_errors=no)\n%s\n' "$T/dropin.env" "$std" > "$T/show"; run
check "autre EnvironmentFile= : pas de second jeton" '[ ! -e "$env_file" ]'
check "sa valeur n'apparaît nulle part" '! grep -q secret-depose "$T/out" "$T/calls"'
fresh; seed "$T/dropin.env" 'RUST_LOG=debug'; printf 'Environment=RUST_LOG=info HELVYX_CALENDAR_TOKEN=\nEnvironmentFiles=%s (ignore_errors=no)\n%s\n' "$T/dropin.env" "$std" > "$T/show"; run
check "réglages sans jeton : le jeton est écrit" '[[ $(value) =~ ^[0-9a-f]{48}$ ]]'
exit $fails
