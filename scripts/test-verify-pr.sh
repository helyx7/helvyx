#!/usr/bin/env bash
# verify-pr.sh voit chaque erreur, sans afficher la donnée trouvée. Dépôt Git temporaire, sans cargo ni réseau.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d); trap 'rm -rf "$T"' EXIT
export HELVYX_PRIVATE_WORDS="$T/.git/words" # not a tracked file
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@example.com GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@example.com
cd "$T"; git init -q -b main
mkdir -p scripts crates/server/assets crates/core/migrations-pg
cp "$repo/scripts/verify-pr.sh" scripts/
echo 'exit 0' > scripts/css.sh
: > scripts/test-spacing.mjs
echo 1.0.0.0 > VERSION
printf '## [Non publié]\n\n## [1.0.0.0] - 2026-01-01\n' > CHANGELOG.md
echo "const CACHE = 'shell-v1';" > crates/server/assets/sw.js
echo 'const PWA_CACHE_VERSION = "shell-v1";' > crates/server/assets/dashboard.js
echo 'SELECT 1;' > crates/core/migrations-pg/0001_a.sql
git add -A; git commit -qm 'feat: base'
echo 'Lycée Inventé' > "$HELVYX_PRIVATE_WORDS"

fails=0
flags=(--skip-cargo --notes)
expect() { # $1 = nom, $2 = code attendu, $3 = texte attendu, $4 = texte interdit ; part d'un commit déjà fait
  local code=0; bash scripts/verify-pr.sh "${flags[@]}" > out 2>&1 || code=$?
  if [ "$code" = "$2" ] && grep -qF -- "$3" out && { [ -z "${4:-}" ] || ! grep -qF -- "$4" out; }; then echo "ok   $1"
  else echo "FAIL $1 (code $code)"; cat out; fails=1; fi
  rm -f out; git checkout -q main; git branch -qD t
}
change() { # $1 = fichier, $2 = ligne, $3 = message
  git checkout -qb t; mkdir -p "$(dirname "$1")"; echo "$2" >> "$1"; git add -A; git commit -q --allow-empty-message -m "${3-fix(x): y}"
}
# Built in two parts: this file must pass the check too.
at=@ ip=192.168
change a.md 'texte' 'feat(agenda): vue Mois'; expect "branche propre, notes par type" 0 '- agenda : vue Mois'
change a.md "écrire à prenom.nom${at}ecole.ch"; expect "e-mail" 1 'a.md:1 : adresse e-mail' prenom.nom
change a.md "écrire à x${at}example.org"; expect "e-mail d'exemple" 0 'ok    aucune'
change a.md "écrire à toi${at}exemple.net"; expect "e-mail inventé d'un guide" 0 'ok    aucune'
change a.md "serveur $ip.1.20"; expect "adresse IP" 1 'a.md:1 : adresse IP' "$ip.1.20"
change a.md "réseau $ip.0.0/16"; expect "réseau entier" 0 'ok    aucune'
change a.md "serveur $ip.1.20 # verify-pr: ignore"; expect "ligne ignorée" 0 'ok    aucune'
change a.md "/home/""prenom/x"; expect "dossier personnel" 1 'dossier personnel' prenom
change a.md "machine.tail""12ab34.ts.net"; expect "nom Tailscale" 1 'nom Tailscale' 12ab34
change a.md "machine.chat""-lune.ts.net"; expect "nom Tailscale en mots" 1 'nom Tailscale' lune
change a.md 'https://helvyx.ton-tailnet.ts.net'; expect "nom Tailscale d'un guide" 0 'ok    aucune'
change a.md "gh""p_$(printf 'a%.0s' {1..36})"; expect "jeton" 1 'a.md:1 : jeton' aaaa
change a.md "-----BEGIN RSA PRIVATE"" KEY-----"; expect "clé privée" 1 'clé privée'
change a.rs 'let password'' = "hunter2hunter2";'; expect "mot de passe" 1 'mot de passe' hunter2
change a.md x "fix: demandé par prenom.nom${at}ecole.ch"; expect "e-mail dans un message" 1 'adresse e-mail' prenom.nom
# One case per way of writing a secret without quotes.
v=k3Zq9 v+=Lw7Tn2; hex=$(printf '0a1b%.0s' {1..12})
hidden() { change "$2" "$3"; expect "$1" 1 "$2:1 : $4" "${5:-$v}"; }
hidden "fichier .env" ntfy.env "HELVYX_NTFY_TOKEN""=$v" 'mot de passe ou secret'
hidden "paramètre d'adresse" a.md "https://x.example/?token""=$v" 'mot de passe ou secret'
hidden "YAML" a.yml "  password"": $v" 'mot de passe ou secret'
hidden "properties, avec espaces" a.properties "imap.password"" = $v" 'mot de passe ou secret'
hidden "en-tête Authorization" a.sh "curl -H Authorization"": Bearer $v" 'jeton'
hidden "adresse du calendrier" a.md "http://x.example/cal"/"$hex/helvyx.ics" 'adresse du calendrier' "$hex"
hidden "mot de passe dans un test" crates/server/tests/a.rs "let password"" = \"$v\";" 'mot de passe ou secret'
hidden "constante Rust typée" a.rs "const API_TOKEN"": &str = \"$v\";" 'mot de passe ou secret'
hidden "variable Rust typée" a.rs "let password"": String = \"$v\".into();" 'mot de passe ou secret'
hidden "constante TypeScript typée" a.ts "const token"": string = \"$v\";" 'mot de passe ou secret'
hidden "phrase de passe avec espaces" a.toml "password"" = \"cheval agrafe $v\"" 'mot de passe ou secret'
hidden "mot de passe avec un dollar" a.sh "RESTIC_PASSWORD""='k3\$$v'" 'mot de passe ou secret'
hidden "clé partagée WireGuard" wg.conf "PresharedKey"" = $v=" 'mot de passe ou secret'
hidden "adresse privée Google Agenda" a.md "https://calendar.google.com/calendar/ical/x/private""-${hex:0:32}/basic.ics" 'adresse du calendrier' "${hex:0:32}"
change a.sh 'PASSWORD''="${DB_PASSWORD}"; TOKEN''="$(cat token.txt)"; SECRET''="$MY_SECRET"'; expect "variables, pas des valeurs" 0 'ok    aucune'
change a.js '"Nouveau mot de passe": "New password",'; expect "traduction, pas un secret" 0 'ok    aucune'
hidden "ligne qui commence par ++" a.md "++ b/x token""=$v" 'mot de passe ou secret'
hidden "sujet ntfy" a.md "https://ntfy.sh"/"$v" 'sujet ntfy'
change a.md "x${at}ecole.ch"; echo propre > a.md; git commit -qam 'fix: retirer'
expect "retiré dans un commit suivant" 1 'a.md:1 : adresse e-mail' "x${at}ecole"
change a.md "x${at}ecole.ch"; echo "x${at}ecole.ch verify-pr: ignore" > a.md; git commit -qam 'fix: marquer'
expect "faux positif marqué dans un commit suivant" 0 'ok    aucune'
git checkout -qb side; echo un > a.md; git add a.md; git commit -qm 'fix: un'; git checkout -q main
change a.md deux; git merge -q side >/dev/null 2>&1 || true
echo "x${at}ecole.ch" > a.md; git commit -qam 'merge: side'; echo propre > a.md; git commit -qam 'fix: retirer'
expect "écrit en résolvant une fusion" 1 'a.md:1 : adresse e-mail' "x${at}ecole"
git branch -qD side
hidden "SECRET_KEY" a.env "SECRET""_KEY=$v" 'mot de passe ou secret'
hidden "PASS" a.env "DB""_PASS=$v" 'mot de passe ou secret'
hidden "--password" a.sh "outil --pass""word $v" 'mot de passe ou secret'
hidden "curl -u" a.sh "curl -u"" moi:$v https://x.example" 'mot de passe ou secret'
hidden "numéro de conteneur" a.md "le CT"" 987 du serveur" 'numéro de conteneur' 987
hidden "commande de conteneur" a.md "pct"" enter 987" 'numéro de conteneur' 987
hidden "mot privé" a.md "cours au lycée"" inventé" 'mot privé' inventé
hidden "port ouvert au réseau" compose.yaml '      - "8787'':8787"' 'port ouvert au réseau' 8787:
hidden "vrai serveur" a.toml "base_url = \"https://hub.""inconnu.ch\"" "adresse d'un vrai serveur" inconnu
change a.toml 'base_url = "http://localhost:8787"'; expect "localhost" 0 'ok    aucune'
change compose.yaml '      - "127.0.0.1:8787:8787"'; expect "port local" 0 'ok    aucune'
change a.md 'le CT `<CT>`, mot de passe : --password-stdin'; expect "guide avec repères" 0 'ok    aucune'
change "lycée inventé.md" x; expect "mot privé dans un nom de fichier" 1 'dans un nom de fichier' "inventé"
# A file name follows the rules of a line, and a bad one is never displayed, even for another problem in the file.
change "prenom.nom${at}ecole.ch.md" x; expect "e-mail dans un nom de fichier" 1 'dans un nom de fichier' prenom.nom
change "gh""p_$(printf 'a%.0s' {1..36}).md" "x${at}ecole.ch"; expect "jeton dans un nom de fichier" 1 'dans un nom de fichier' aaaa
change a.md x "wip: essai gh""p_$(printf 'a%.0s' {1..36})"; expect "jeton dans un message wip" 1 'est un travail en cours' aaaa
change a.md x "wip: demandé par prenom.nom${at}ecole.ch"; expect "e-mail dans un message wip" 1 'est un travail en cours' prenom.nom
rm "$HELVYX_PRIVATE_WORDS"; change a.md x; expect "pas de liste de mots : signalé" 0 'attention : pas de liste'
echo 'Lycée Inventé' > "$HELVYX_PRIVATE_WORDS"
# A private word is never displayed, wherever it stands.
change "lycée inventé.md" "x${at}ecole.ch"; expect "mot privé dans le nom d'un fichier signalé" 1 '(nom de fichier caché):1 : adresse e-mail' "inventé"
change a.md x 'wip: cours au lycée inventé'; expect "mot privé dans un message wip" 1 'message:3 : mot privé' "inventé"
echo 'École Fictive' > "$HELVYX_PRIVATE_WORDS"
hidden "mot privé, accent en minuscule" a.md "stage à l'école"" fictive" 'mot privé' fictive
hidden "mot privé, avec tirets" a.md "dossier école""-fictive" 'mot privé' fictive
hidden "mot privé, sans accent" a.md "cours : ecole"" fictive" 'mot privé' fictive
hidden "mot privé, nom de machine" a.md "https://mail.ecole""-fictive.ch/x" 'mot privé' fictive
hidden "mot privé, accent séparé" a.md "$(printf 'e\xcc\x81cole')"" fictive" 'mot privé' fictive
git checkout -qb t; echo "x${at}ecole.ch" > "$(printf 'École Fictive-\xe9.md')"; git add -A; git commit -qm 'docs: a'
expect "mot privé dans un nom qui n'est pas en UTF-8" 1 'adresse e-mail' Fictive
printf '\xef\xbb\xbfÉcole Fictive\n' > "$HELVYX_PRIVATE_WORDS"
hidden "liste de mots avec BOM" a.md "stage à l'école"" fictive" 'mot privé' fictive
echo 'École Fictive' > "$HELVYX_PRIVATE_WORDS"
git checkout -qb t; echo '*.md -diff' > .gitattributes; echo "école"" fictive, x${at}ecole.ch" > a.md; git add -A; git commit -qm 'docs: a'
expect "fichier caché par .gitattributes" 1 'a.md:1 : mot privé' fictive
hidden "mot de passe dans un guide" a.md "Mot de passe"" : $v" 'mot de passe ou secret'
hidden "mot de passe=, dans un guide" a.md "mot de passe""=$v" 'mot de passe ou secret'
git checkout -qb t; printf 'a\0b' > "école-fictive.png"; git add -A; git commit -qm 'docs: image'
expect "mot privé dans le nom d'une image" 1 'dans un nom de fichier' fictive
git checkout -qb t; git mv VERSION "école-fictive"; git commit -qm 'docs: renommer'
expect "mot privé dans un nouveau nom" 1 'dans un nom de fichier' fictive
echo '# rien' > "$HELVYX_PRIVATE_WORDS"; change a.md x; expect "liste de mots vide : signalé" 0 'attention : pas de liste'
echo 'Lycée Inventé' > "$HELVYX_PRIVATE_WORDS"
git checkout -qb t; for ((n = 0; n < 250; n++)); do echo "x${at}ecole.ch"; done > a.md; git add a.md; git commit -qm 'docs: a'
expect "plus de lignes que l'affichage" 1 '50 lignes de plus'
# A leak older than the branch: only the check of the tracked files sees it.
echo "serveur $ip.1.20" > old.md; git add old.md; git commit -qm 'docs: ancien'
flags=(--hygiene); change a.md x; expect "ancienne fuite, --hygiene" 1 'HEAD old.md:1 : adresse IP' "$ip.1.20"
git rm -q old.md; git commit -qm 'docs: retirer'
printf 'fn a() {}\n#[cfg(test)]\nmod tests { const A: &str = "%s.1.20"; }\n' "$ip" > b.rs; git add b.rs; git commit -qm 'test: b'
change a.md x; expect "adresse dans les tests d'un fichier Rust" 0 'ok    aucune donnée privée dans'
printf '#[cfg(test)]\nmod testdb;\nconst A: &str = "%s.1.20";\n' "$ip" > c.rs; git add c.rs; git commit -qm 'feat: c'
change a.md x; expect "adresse après un module de test" 1 'HEAD c.rs:3 : adresse IP' "$ip.1.20"
git rm -q c.rs; git commit -qm 'fix: retirer'
printf '#[cfg(test)]\nmod tests {\n    const A: &str = "%s.1.20";\n}\nconst B: &str = "%s.1.21";\n' "$ip" "$ip" > c.rs; git add c.rs; git commit -qm 'feat: c'
change a.md x; expect "adresse après les tests d'un fichier Rust" 1 'HEAD c.rs:5 : adresse IP' 'c.rs:3'
git rm -q c.rs; git commit -qm 'fix: retirer'

# --with-db and --with-browser, with stand-ins for docker, cargo and node.
mkdir .git/bin; echo '[ ! -f .git/up ] || echo id' > .git/bin/docker
printf 'echo "$*" >> .git/calls; [ ! -f .git/wait ] || { touch .git/waiting; sleep 20; }; [ "$1" != test ] || exit "$(cat .git/cargo-code)"\n' > .git/bin/cargo
echo 'echo "node $UX_ONLY $*" >> .git/calls' > .git/bin/node
sed -i '1i #!/usr/bin/env bash' .git/bin/*; chmod +x .git/bin/*; PATH="$T/.git/bin:$PATH"; unset HELVYX_TEST_DATABASE_SERVER
echo 'echo "db $1" >> .git/calls; case $1 in start) touch .git/up; exit "$(cat .git/db-code)" ;; stop) rm -f .git/up ;; esac' > scripts/test-db.sh
git add -A; git commit -qm 'test: base'
called() { if [ "$(grep -cE "$2" .git/calls)" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1"; cat .git/calls; fails=1; fi; }
echo 0 > .git/db-code; echo 0 > .git/cargo-code; flags=(--skip-cargo --with-db); change a.md x; expect "--with-db" 0 'ok    cargo test'
called "PostgreSQL démarré puis arrêté" '^db (start|stop)$' 2
echo 1 > .git/cargo-code; : > .git/calls; change a.md x; expect "--with-db, test en échec" 1 'ÉCHEC cargo test'
called "PostgreSQL arrêté après un échec" '^db stop$' 1
echo 0 > .git/cargo-code; : > .git/calls; touch .git/up; change a.md x; expect "PostgreSQL déjà lancé" 0 'ok    cargo test'
called "PostgreSQL d'un autre laissé en marche" '^db ' 0; rm .git/up
# Someone starts it between our look and our start: docker refuses the name (125), and it is not ours to stop.
echo 125 > .git/db-code; : > .git/calls; change a.md x; expect "PostgreSQL lancé entre-temps par un autre" 1 'ÉCHEC PostgreSQL de test'
called "celui-là reste en marche" '^db stop$' 0; rm -f .git/up
echo 1 > .git/db-code; : > .git/calls; change a.md x; expect "PostgreSQL qui ne répond pas" 1 'ÉCHEC PostgreSQL de test'
called "le nôtre est arrêté, sans cargo test" '^(db stop|test .*)$' 1; echo 0 > .git/db-code
# Ctrl+C reaches the whole group, and only that group: job control gives one to the script.
# Started with « & », this test ignores Ctrl+C and would pass that on: perl puts the normal answer back.
touch .git/wait
for signal in INT HUP; do
  : > .git/calls; rm -f .git/waiting; set -m; perl -e '$SIG{INT} = "DEFAULT"; exec @ARGV' bash scripts/verify-pr.sh "${flags[@]}" > /dev/null 2>&1 & pid=$!; set +m
  for ((n = 0; n < 100; n++)); do [ ! -f .git/waiting ] || break; sleep 0.1; done
  kill -"$signal" -- "-$pid"; code=0; wait "$pid" 2>/dev/null || code=$?
  if [ "$code" = 130 ]; then echo "ok   $signal pendant cargo test"; else echo "FAIL $signal (code $code)"; fails=1; fi
  called "PostgreSQL arrêté après $signal" '^db stop$' 1; rm -f .git/up
done
rm .git/wait
# The account name is a private word too: the path of the word list would show it.
printf '#!/usr/bin/env bash\necho comptefictif\n' > .git/bin/id; chmod +x .git/bin/id
export HELVYX_PRIVATE_WORDS=/srv/comptefictif/mots
change a.md x; expect "nom du compte dans un chemin" 0 'attention : pas de liste' comptefictif
export HELVYX_PRIVATE_WORDS="$T/.git/words"; rm .git/bin/id
: > .git/calls; flags=(--skip-cargo --with-browser); change a.md x; expect "--with-browser" 0 'ok    Chromium : phone'
called "chaque partie de Chromium" '^node .*scripts/test-' 18
flags=(--skip-cargo --notes)
for f in 'password: String,' 'let token = auth::new_token();' 'token=$(new_token)'; do change a.rs "$f"; expect "code ordinaire : $f" 0 'ok    aucune'; done
change a.md x 'wip(db):'; expect "wip(db) seul" 1 'ne dit rien'

change a.md x ''; expect "message vide" 1 'message vide'
change a.md x wip; expect "message wip seul" 1 'ne dit rien'
change a.md x 'wip(db): verrous'; expect "travail en cours : signalé" 0 'attention :'
change VERSION 2; expect "version" 1 'CHANGELOG.md = 1.0.0.0'
# The section of the next version comes before VERSION: one step of release.sh (build, patch, minor), nothing else.
section() { # $1 = VERSION, $2 = version en haut de CHANGELOG.md, $3 = code attendu, $4 = texte attendu
  git checkout -qb t; echo "$1" > VERSION; printf '## [Non publié]\n\n## [%s] - 2026-01-02\n\n- x\n' "$2" > CHANGELOG.md
  git commit -qam 'docs: changelog'; expect "VERSION $1, section $2" "$3" "$4"
}
for next in 1.2.3.5 1.2.4.0 1.3.0.0; do section 1.2.3.4 "$next" 0 'ok    versions'; done
for wrong in 1.2.3.6 1.2.3.3 1.2.4.4 1.2.4.1 1.2.5.0 1.3.3.4 1.3.0 2.0.0.0 11.2.3.5; do section 1.2.3.4 "$wrong" 1 "CHANGELOG.md = $wrong"; done
change crates/server/assets/sw.js "const CACHE = 'shell-v2';"; expect "cache" 1 'cache : sw.js'
change crates/core/migrations-pg/0001_a.sql '-- note'; expect "migration modifiée" 1 'migration existante modifiée'
change crates/core/migrations-pg/0002_b.sql 'SELECT 2;'; expect "migration ajoutée" 0 'ok    migrations'

# The page script in slices: scripts/js.sh replaces dashboard.js.
git rm -q crates/server/assets/dashboard.js
echo '[ "${1:-}" != --check ] || exit "$(cat js-code)"; cat page.js' > scripts/js.sh
echo 0 > js-code; echo 'const PWA_CACHE_VERSION = "shell-v1";' > page.js
git add -A; git commit -qm 'refactor: page en morceaux'
change a.md x; expect "js.sh : page en morceaux" 0 'ok    versions'
change page.js 'const PWA_CACHE_VERSION = "shell-v2";'; expect "js.sh : cache" 1 'cache : sw.js'
git checkout -qb t; echo 1 > js-code; git commit -qam 'fix: x'; expect "js.sh : JavaScript refusé" 1 'ÉCHEC syntaxe'

# The rule scripts: run when present, passed over on an older base, missed when the branch removes them.
change a.md x; expect "règles absentes d'une ancienne base" 0 'passé règles PR et design'
echo 'process.exit(0)' > scripts/test-pr-rules.mjs; git add -A; git commit -qm 'test: règles'
rm .git/bin/node
change a.md x; expect "règles PR et design" 0 'ok    règles PR et design'
change scripts/test-pr-rules.mjs 'x'; echo 'process.exit(1)' > scripts/test-pr-rules.mjs; git commit -qam 'fix: x'
expect "règle non suivie" 1 'ÉCHEC règles PR et design'
git checkout -qb t; git rm -q scripts/test-pr-rules.mjs; git commit -qm 'fix: x'; expect "règles retirées par la branche" 1 'ÉCHEC règles PR et design'

# test-pr-rules.mjs on a small page that follows every rule, then with one fault at a time.
A=$T/.git/page/crates/server/assets
page() {
  rm -rf "$T/.git/page"; mkdir -p "$A/js" "$A/css" "$T/.git/page/docs"
  cat > "$A/js/core.js" <<'JS'
  const PWA_CACHE_VERSION = "shell-v1"; // vous
  const icon = (body) => `<svg viewBox="0 0 24 24" stroke-width="1.75">${body}</svg>`;
  const icons = {
    helvyx: '<svg viewBox="0 0 40 40"><path d="M0 0h40"/></svg>',
    more: '<svg viewBox="0 0 24 24"><circle cx="5" cy="12" r="1.2" fill="currentColor"/></svg>',
    add: icon('<path d="M12 5v14"/>'),
  };
  const vos = value.replace(/["'`]/g, ""), text = `${vos ? `Tes rendez-vous` : ""}`;
JS
  echo "const CACHE = 'shell-v1';" > "$A/sw.js"
  echo '"Tes tâches": "Your tasks, vous",' > "$A/js/i18n.js"
  echo '<!-- vous --><p>Choisis ton mot de passe.</p><script>// vous</script>' > "$A/setup.html"
  echo ':root { --t-in: 240ms; --t-ink: 320ms; --e-in: ease-in; --t-sun: 1100ms; --slow: var(--t-sun); }' > "$A/css/base.css"
  cat > "$A/css/w6-motion.css" <<'CSS'
/* infinite */
.a { animation: leave var(--t-ink) var(--e-in) 2s both, leave .2s cubic-bezier(.2, 0, 0, 1); }
@keyframes leave { from { opacity: 0; } to { transform: none; clip-path: inset(0); } }
CSS
  echo 'Réseau 10.0.0.0/8, https://helvyx.ton-tailnet.ts.net' > "$T/.git/page/docs/a.md"
}
rule() { # $1 = nom, $2 = code attendu, $3 = texte attendu, $4 = texte interdit
  local code=0 out; out=$(node "$repo/scripts/test-pr-rules.mjs" --root "$T/.git/page" 2>&1) || code=$?
  if [ "$code" = "$2" ] && grep -qF -- "$3" <<< "$out" && { [ -z "${4:-}" ] || ! grep -qF -- "$4" <<< "$out"; }; then echo "ok   $1"
  else echo "FAIL $1 (code $code)"; echo "$out"; fails=1; fi
}
broken() { page; echo "$3" >> "$A/$2"; rule "$1" 1 "$4" "${5:-}"; } # $2 = fichier, $3 = ligne ajoutée, $4 = attendu, $5 = interdit
page; rule "page dans les règles" 0 'ok    icons: 24 grid, 1.75 stroke' FAIL
page; sed -i 's/ add: icon(.*/ add: '"'<svg viewBox=\"0 0 24 24\" stroke-width=\"1.7\"><path\/><\/svg>'"',/' "$A/js/core.js"; rule "icône au trait différent" 1 'icons.add: stroke-width is 1.7'
page; sed -i "s/ add: icon(.*/ add: '<svg viewBox=\"0 0 20 20\" stroke-width=\"1.75\"><path\/><\/svg>',/" "$A/js/core.js"; rule "icône sur une autre grille" 1 'icons.add: viewBox'
page; sed -i '/const icon = /d; s/icon(\(.*\)),/\1,/' "$A/js/core.js"; rule "page d'avant icon()" 0 'not checked: no icon()'
page; rm "$A/css/w6-motion.css"; rule "page sans w6-motion.css" 0 'not checked: no w6-motion.css'
broken "animation sans fin" css/w6-motion.css '.b { animation: leave 200ms infinite; }' 'w6-motion.css:4: an animation never ends'
broken "animation trop longue" css/w6-motion.css '.b { animation: leave var(--slow); }' 'lasts 1100 ms'
broken "durée inconnue" css/w6-motion.css '.b { animation: leave var(--t-none); }' 'no duration can be read'
broken "animation d'une largeur" css/w6-motion.css '@keyframes grow { from { opacity: 0; width: 0; } }' '@keyframes grow animates width'
broken "« vous » dans un script" js/today.js 't("Ouvrez votre agenda");' 'js/today.js:1: « votre »'
broken "« vous » dans un modèle imbriqué" js/today.js '`${a ? `${{ b: 1 }.b} pour vous` : ""}`;' 'js/today.js:1: « vous »'
broken "« vous » dans setup.html" setup.html '<p>Avez-vous un compte ?</p>' 'setup.html:2: « vous »'
page; echo "const CACHE = 'shell-v2';" > "$A/sw.js"; rule "cache différent" 1 'sw.js has shell-v2, core.js has shell-v1'
broken "adresse IP dans la page" js/today.js "// $ip.1.20" 'today.js:1: private IP' "$ip.1.20"
broken "nom Tailscale dans un guide" ../../../docs/a.md "https://hub.tail""12ab34.ts.net" 'docs/a.md:2: name of a real tailnet' 12ab34
exit $fails
