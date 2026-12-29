#!/usr/bin/env bash
# Le journal d'installation : install.sh tourne pour de vrai (dossier personnel temporaire, commandes
# système factices), installe la même chose avec ou sans journal, et le journal ne garde aucun secret.
#   bash scripts/test-install-log.sh
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
mkdir -p "$T/bin" "$T/repo" "$T/tmp"
cp -r "$repo/scripts" "$repo/deploy" "$repo/VERSION" "$T/repo/"
# Les chemins du système deviennent ceux du dossier temporaire.
sed -i -E "s#(/srv/helvyx|/usr/local|/etc/|/var/lib|/var/log)#$T/fs\1#g" "$T/repo/scripts/install.sh"

stub() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$T/bin/$1"; chmod +x "$T/bin/$1"; }
stub sudo '[ "$1" = -u ] && { export RUN_AS=$2; shift 2; }; exec "$@"'
stub runuser 'shift 3; exec "$@"'
stub install 'a=(); while [ $# -gt 0 ]; do case $1 in -o|-g) shift 2;; *) a+=("$1"); shift;; esac; done; exec /usr/bin/install "${a[@]}"'
for c in chown id useradd systemctl ss sleep; do stub $c 'exit 0'; done
# Comme le vrai : le premier lancement écrit config.toml. « helvyx token » : voir test-install-key.sh.
stub helvyx "[ \"\$1\" != token ] || exit 0; [ -s \"\$HELVYX_CONFIG\" ] || echo 'port = 8787' > \"\$HELVYX_CONFIG\"; cat '$T/says' 2>/dev/null; echo \"compte : \${RUN_AS:-celui du script}\"; echo 'une ligne sur stderr' >&2"

fails=0
check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fails=1; fi; }
H=$T/home
user_log=$H/.local/state/helvyx/install.log
sys_log=$T/fs/var/log/helvyx-install.log
fresh() {
  rm -rf "$H" "$T/fs" "$T/says" "$T/cwd"
  mkdir -p "$H/.config/helvyx/secrets" "$T/fs/srv/helvyx/secrets" "$T/fs/etc/systemd/system" "$T/cwd"
  echo 'HELVYX_DATABASE_URL=postgres:///helvyx' | tee "$H/.config/helvyx/secrets/database.env" > "$T/fs/srv/helvyx/secrets/database.env"
}
# rc = code de sortie, $T/out = ce que voit l'utilisateur.
run() {
  rc=0
  (cd "$T/cwd" && env -u XDG_STATE_HOME -u HELVYX_CALENDAR_TOKEN -u HELVYX_SECRETS_DIR HOME="$H" TMPDIR="$T/tmp" PATH="$T/bin:$PATH" \
    env ${no_home:+-u HOME} HELVYX_PREBUILT_BIN="${built:-$T/bin/helvyx}" timeout 30 "$T/repo/scripts/install.sh" "$@") > "$T/out" 2>&1 < /dev/null || rc=$?
}
installed() { [ "$rc" = 0 ] && [ -x "$H/.local/bin/helvyx" ] && [ -f "$H/.config/systemd/user/helvyx.service" ]; }
sys_installed() { [ "$rc" = 0 ] && [ -x "$T/fs/usr/local/bin/helvyx" ] && [ -f "$T/fs/etc/systemd/system/helvyx.service" ]; }
stamped() { [ -s "$1" ] && ! grep -Evq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z ' "$1"; }
framed() { sed -n 1p "$1" | grep -q ' === début : install.sh '"$2" && tail -n 1 "$1" | grep -q " === fin : code $3"; }

echo "== sans option"
fresh; run
check "installe" installed
check "journal dans le dossier personnel, droits 600" '[ "$(stat -c %a "$user_log")" = 600 ]'
check "chaque ligne est datée (UTC)" 'stamped "$user_log"'
check "lignes de début et de fin" 'framed "$user_log" user 0'
check "sortie normale et erreurs dans le journal" 'grep -q "install user service" "$user_log" && grep -q "ligne sur stderr" "$user_log"'
check "le chemin du journal est affiché" 'grep -qF "$user_log" "$T/out"'
grep -vF "$user_log" "$T/out" > "$T/with"; lines=$(wc -l < "$user_log"); run
check "second passage : installe, le journal s'allonge" 'installed && [ "$(wc -l < "$user_log")" = $((2 * lines)) ]'
check "aucun fichier temporaire oublié" '[ -z "$(ls -A "$T/tmp")" ]'

echo "== --no-log"
fresh; run --no-log
check "installe sans journal" 'installed && [ ! -e "$H/.local/state" ]'
check "même affichage qu'avec un journal" 'cmp -s "$T/out" "$T/with"'

echo "== --log"
fresh; run --log ici.log
check "chemin relatif au dossier courant" 'installed && framed "$T/cwd/ici.log" user 0 && [ ! -e "$H/.local/state" ]'
check "droits 600" '[ "$(stat -c %a "$T/cwd/ici.log")" = 600 ]'
fresh; run system --log "$T/cwd/s.log"
check "avec system" 'sys_installed && framed "$T/cwd/s.log" system 0 && [ ! -e "$sys_log" ]'
fresh; run --log
check "sans chemin : code 2, rien d'installé" '[ $rc = 2 ] && [ ! -e "$H/.local/bin/helvyx" ]'
fresh; run --log "$T/absent/x.log"
check "impossible à écrire : code 2, rien d'installé" '[ $rc = 2 ] && [ ! -e "$H/.local/bin/helvyx" ]'
fresh; run --log /dev/full
check "disque plein : installe quand même" installed

echo "== system"
fresh; mkdir -p "$T/fs/var/log"; run system
check "installe, journal dans /var/log" 'sys_installed && framed "$sys_log" system 0 && stamped "$sys_log"'
check "le bilan final tourne sous le compte helvyx" '[ "$(grep "^compte : " "$T/out")" = "compte : helvyx" ]'
check "droits 600" '[ "$(stat -c %a "$sys_log")" = 600 ]'
fresh; run system
check "/var/log impossible : journal dans le dossier personnel" 'sys_installed && framed "$user_log" system 0'
fresh; touch "$H/.local"; run system
check "aucun journal possible : installe quand même" 'sys_installed'
fresh; no_home=1 run system
check "sans HOME (mise à jour par systemd) : installe quand même" 'sys_installed'

echo "== erreurs"
fresh; rm "$H/.config/helvyx/secrets/database.env"; run
check "database.env absent : code 1, dans le journal aussi" '[ $rc = 1 ] && framed "$user_log" user 1 && grep -q "database.env manque" "$user_log"'
fresh; built=$T/absent run
check "échec au milieu : le code de sortie est gardé" '[ $rc = 1 ] && framed "$user_log" user 1'
for bad in --lgo sytem; do
  fresh; run $bad
  check "$bad : code 2, rien d'installé" '[ $rc = 2 ] && [ ! -e "$H/.local/bin/helvyx" ]'
done

echo "== aucun secret dans le journal"
V=Zq7VALEURzq7
fresh
# La marque pour verify-pr.sh est retirée avant le test : l'entrée reste la même.
sed 's/ # verify-pr: ignore$//' > "$T/says" <<FORMS
HELVYX_NTFY_TOKEN=$V
calendar_token=$V
HELVYX_DB_PASSWORD=$V
PGPASSWORD=$V
API_KEY=$V
PASS=$V
token=$V
token = "$V"
token="$V"
token = "un \"$V"
password: $V
password: deux mots $V
Mot de passe : $V
"password":"$V"
{"user": "a", "password" : "$V"}
passwd=$V
secret='$V'
secret = 'deux mots $V' # verify-pr: ignore
password=$V&user=a
Bearer $V
bearer "$V"
Authorization: Bearer $V
Authorization: Basic $V
Basic $V
--password $V
--password=$V
--token $V
https://hub.example.ch/cal/$V/helvyx.ics
https://ntfy.sh/$V
ntfy.sh/$V?x=1
ntfy_topic = "$V"
postgres://user:$V@localhost:5432/helvyx
https://user:a@$V@example.ch/
https://example.ch/x.ics?authtoken=$V
FORMS
printf 'password=\xff%s\n' "$V" >> "$T/says"
echo 'une ligne sans rien à cacher' >> "$T/says"
forms=$(grep -ac "$V" "$T/says")
run
check "affichés à l'écran comme avant ($forms formes)" '[ "$(grep -ac "$V" "$T/out")" = "$forms" ]'
check "les autres lignes restent" 'grep -q "Z une ligne sans rien à cacher" "$user_log"'
check "$forms formes cachées" '! grep -a "$V" "$user_log"'
exit $fails
