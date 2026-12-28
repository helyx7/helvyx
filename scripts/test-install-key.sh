#!/usr/bin/env bash
# Une première installation système écrit le jeton ICS dans secrets/, une installation existante garde le sien (#106).
#   bash scripts/test-install-key.sh          # sans root : install.sh tourne dans un dossier temporaire, commandes factices
#   HELVYX_BIN=target/debug/helvyx bash scripts/test-install-key.sh   # tout avec ce binaire, sans le compiler
# « helvyx token » est toujours le vrai programme ; sans HELVYX_BIN, le reste (doctor) est factice.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
real=${HELVYX_BIN:-}
if [ -z "$real" ]; then
  (cd "$repo" && cargo build -q -p helvyx-cli)
  real=${CARGO_TARGET_DIR:-$repo/target}/debug/helvyx
fi
[[ $real = /* ]] || real=$PWD/$real
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/repo"
cp -r "$repo/scripts" "$repo/deploy" "$T/repo/"
# Les chemins du système deviennent ceux du dossier temporaire.
sed -i -E "s#(/srv/helvyx|/usr/local|/etc/|/var/lib)#$T/fs\1#g" "$T/repo/scripts/install.sh" "$T/repo/scripts/"{calendar,ntfy}-token.sh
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
stub helvyx '[ "$1" != token ] || exec "'"$real"'" "$@"
d=$(dirname "$HELVYX_CONFIG"); grep -qs "^HELVYX_CALENDAR_TOKEN=." "$d/secrets/calendar.env" || grep -q "^token = \"." "$HELVYX_CONFIG" || printf "[calendar]\ntoken = \"generated\"\n" >> "$HELVYX_CONFIG"'
bin=$T/bin/helvyx; [ -z "${HELVYX_BIN:-}" ] || bin=$real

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

echo "== les scripts gardés pour une version"
# La dernière ligne de $T/wrapped est le code de sortie.
wrapper() { (set +e; PATH="$T/bin:$PATH" bash "$T/repo/scripts/$1-token.sh" "${@:2}"; echo "code $?") > "$T/wrapped" 2>&1; }
wrapper calendar
check "calendar-token.sh : status par défaut" 'grep -qx "code 0" "$T/wrapped" && grep -qF "token in $env_file" "$T/wrapped"'
wrapper ntfy status
check "ntfy-token.sh status" 'grep -qx "code 0" "$T/wrapped" && grep -qx "no token" "$T/wrapped"'
wrapper calendar nimporte
check "action inconnue : code 2" 'grep -qx "code 2" "$T/wrapped"'
installed=$T/fs/usr/local/bin/helvyx
# Un nouveau fichier : le programme qui vient de finir peut encore bloquer l'ancien (« Text file busy »).
rm "$installed"; printf '#!/bin/sh\nexit 2\n' > "$installed"; chmod +x "$installed"
wrapper calendar rotate
check "programme trop ancien : code 1, dit pourquoi" 'grep -qx "code 1" "$T/wrapped" && grep -q "trop ancien" "$T/wrapped" && [ "$(value)" = "$tok" ]'
rm "$installed"
wrapper ntfy revoke
check "programme absent : code 1, dit pourquoi" 'grep -qx "code 1" "$T/wrapped" && grep -q "manque" "$T/wrapped"'
fresh; bin=$T/old; printf '#!/bin/sh\n[ "$1" != token ]\n' > "$bin"; chmod +x "$bin"; run
check "install.sh va au bout avec un programme trop ancien, et le dit" '[ ! -e "$env_file" ] && grep -q "jeton ICS non créé" "$T/out"'
bin=$T/bin/helvyx; [ -z "${HELVYX_BIN:-}" ] || bin=$real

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
