#!/usr/bin/env bash
# Vérifie une branche avant une pull request ou une publication. Ne change rien, n'envoie rien.
#
#   bash scripts/verify-pr.sh                 # tout, comparé à main
#   bash scripts/verify-pr.sh --base v0.3.3.1 # comparé à une autre référence
#   bash scripts/verify-pr.sh --skip-cargo    # sans fmt ni clippy
#   bash scripts/verify-pr.sh --notes         # en plus, un brouillon de PR en Markdown sur la sortie standard
#
# Code 1 si une vérification échoue. Le résultat va sur la sortie d'erreur ; une donnée privée trouvée est
# signalée par son fichier et sa ligne, jamais affichée. Seuls les commits sont lus, pas le travail en cours.
# Faux positif : mettre « verify-pr: ignore » en commentaire à la fin de la ligne ; un commit suivant suffit.
#   bash scripts/verify-pr.sh --hygiene       # seulement les données privées : commits et fichiers suivis (rapide)
#   bash scripts/verify-pr.sh --with-db       # en plus, cargo test sur un PostgreSQL 17 jetable (docker)
#                                             # un seul à la fois : le premier fini arrête le PostgreSQL des deux
#   bash scripts/verify-pr.sh --with-browser  # en plus, les pages dans Chromium (même PostgreSQL)
#
# Noms propres à toi (école, employeur, machines) : un par ligne dans ~/.config/helvyx/private-words, jamais dans
# le dépôt. HELVYX_PRIVATE_WORDS choisit un autre fichier.
set -uo pipefail
cd "$(dirname "$0")/.." || exit 2

base=main cargo=1 notes=0 hygiene=0 db=0 browser=0
usage() { echo "usage: $0 [--base <ref>] [--skip-cargo] [--notes] [--hygiene] [--with-db] [--with-browser]" >&2; exit 2; }
while [ $# -gt 0 ]; do
  case "$1" in
    --base) [ -n "${2:-}" ] || usage; base=$2; shift 2 ;;
    --skip-cargo) cargo=0; shift ;;
    --notes) notes=1; shift ;;
    --hygiene) hygiene=1; shift ;;
    --with-db) db=1; shift ;;
    --with-browser) browser=1; shift ;;
    *) usage ;;
  esac
done
git rev-parse -q --verify "$base^{commit}" >/dev/null || { echo "!! référence inconnue : $base" >&2; exit 2; }
git merge-base "$base" HEAD >/dev/null || { echo "!! aucun ancêtre commun avec $base" >&2; exit 2; }

# Mots privés de cette machine, jamais affichés : le fichier, le nom du compte et celui de la machine.
words_file=${HELVYX_PRIVATE_WORDS:-$HOME/.config/helvyx/private-words}
listed_words() { grep -vE '^[[:space:]]*(#|$)' "$words_file" 2>/dev/null; }
private_words() {
  listed_words
  printf '%s\n' "$(id -un)" "$(uname -n)" | grep -vixE 'root|runner|user|helvyx|localhost|debian|ubuntu|.{0,3}' || true
}
WORDS=$(private_words) export WORDS
# $words : l'expression qui les trouve, avec ou sans accents et majuscules, avec espace, tiret ou souligné entre deux mots.
# plain() sépare les accents des lettres ; un octet qui n'est pas de l'UTF-8 est lu en Latin-1, jamais sauté.
find_words='use Encode (); use Unicode::Normalize qw(NFD NFC);
sub plain { my $bytes = shift; NFD(Encode::decode("UTF-8", $bytes, sub { join "", map { chr } @_ })) }
BEGIN {
  my @words = map { join "[\\s_-]+", map { join "", map { quotemeta($_) . "\\p{Mn}*" } split // } split /[\s_-]+/ }
    grep { /[[:alnum:]]/ } map { plain($_) =~ s/\p{Mn}|\x{FEFF}//gr =~ s/^[\s_-]+|[\s_-]+$//gr } split /\n/, $ENV{WORDS};
  $words = @words ? join("|", @words) : "(?!)";
  $words = qr/(?<![[:alnum:]\p{Mn}])(?:$words)(?![[:alnum:]\p{Mn}])/i;
}'
mask() { perl -pe "$find_words"' $_ = plain($_); s/$words/[***]/g; $_ = Encode::encode("UTF-8", NFC($_));'; }

fails=0 list=""
check() { # $1 = nom ; le reste = commande, dont la sortie n'est montrée qu'en cas d'échec
  local name=$1 out; shift
  if out=$("$@" 2>&1 | mask); then
    echo "ok    $name" >&2; list+="- [x] $name"$'\n'
    [ -z "$out" ] || grep '^attention' <<< "$out" >&2 || true
  else
    echo "ÉCHEC $name" >&2; printf '%s\n' "$out" | tail -n 200 | sed 's/^/      /' >&2
    local more=$(($(wc -l <<< "$out") - 200)); [ "$more" -le 0 ] || echo "      ($more lignes de plus au début, non affichées)" >&2
    list+="- [ ] $name (échec)"$'\n'; fails=1
  fi
}

# Lignes ajoutées par chaque commit (une donnée retirée ensuite reste dans l'historique), et leurs messages.
# D'une fusion : seulement ce qui a été écrit en la résolvant. Affiche « endroit : sorte », jamais la valeur.
private_data() { # $1 = commits (ce que la branche ajoute) ou tree (tous les fichiers suivis de HEAD)
  local empty; empty=$(git hash-object -t tree /dev/null)
  local git=(git --attr-source="$empty" -c core.quotePath=false) # un .gitattributes ne cache aucun fichier
  # Un commit passé ne se corrige pas : la ligne marquée dans HEAD excuse la même ligne d'un commit plus ancien.
  IGNORED=$("${git[@]}" grep -hI 'verify-pr: ignore' HEAD -- || true) export IGNORED
  local TREE=; [ "$1" = commits ] || TREE=1
  export TREE
  local diff=(-p -U0 --no-color --no-ext-diff --no-textconv --src-prefix=a/ --dst-prefix=b/)
  if [ -n "$TREE" ]; then # the diff with nothing: every line of every file
    echo "commit HEAD"; "${git[@]}" diff "${diff[@]}" "$empty" HEAD
  else
    "${git[@]}" log --remerge-diff "${diff[@]}" \
      --format='commit %h%n%w(0,4,4)%an <%ae>%n%cn <%ce>%n%B%w(0,0,0)' "$base..HEAD"
  fi |
  perl -ne "$find_words"'
    sub private { plain(shift) =~ $words }
    sub personal { # what also counts in the name of a file
      local $_ = shift; my %hit;
      $hit{"jeton"} = 1 if /\b(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|glpat-[\w-]{20,}|xox[abprs]-[\w-]{10,}|sk-[\w-]{20,}|AKIA[0-9A-Z]{16}|tskey-[\w-]{10,}|tk_[a-z0-9]{29}|eyJ[\w-]{10,}\.eyJ[\w-]{10,})/
        || /\bAuthorization["\x27]?\s*[:=,]\s*["\x27]?(?:Bearer|Basic|Token)\s+[\w.~+\/=-]{8,}/i
        || /\bBearer\s+(?=[\w.~+\/=-]*\d)[\w.~+\/=-]{12,}/i;
      while (/([\w.%+-]+)@([\w-]+(?:\.[\w-]+)*\.[a-z]{2,})\b/gi) {
        my ($user, $host) = (lc $1, lc $2);
        next if $host =~ /(^|\.)example(\.[a-z]+)?$|\.(test|invalid|localhost)$/ || $host eq "users.noreply.github.com";
        next if $user =~ /^(noreply|git|toi)$/ || $host =~ /\.(service|timer|js|css)$/;
        $hit{"adresse e-mail"} = 1;
      }
      return keys %hit;
    }
    sub named { # the name as it may be displayed
      my $name = shift; private($name) || personal($name) ? "(nom de fichier caché)" : $name;
    }
    BEGIN {
      @ignored = map { s/^\s+//r } split /\n/, $ENV{IGNORED};
      $key = qr/(?:passw(?:or)?d|passphrase|(?<![a-z])(?:pass|pwd)|mot[ _-]de[ _-]passe|secret(?:_?key)?|token|(?:api|access|private|signing|encryption|pre_?shared)_?key)/i;
      # Values that say nothing: words of a type or a guide, and the fixtures of the tests.
      $dull = qr/^(?:string|number|boolean|required|optional|password|secret|mot-de-passe|changeme|replace_with_\w+|write|read|(?:wrong|test|ux-check|smoke-test|first-run|correct-horse|current|new)[-_].*|[a-z]+ (?:password|token)|x+|\.+|\*+)$/i;
    }
    # Inside a hunk its header says how many lines follow: a content line may look like a file header.
    if ($old + $new <= 0) {
      if (/^commit (\w+)$/) { $commit = $1; $file = "message"; $line = 0; next }
      if (m{^\+\+\+ (?:b/)?(.*?)\t?$}) { $file = $1; $unit = $cfg = 0; next }
      # An image has no such line, nor a file only renamed: their names are read here.
      if (m{^diff --git .* "?b/(.*?)"?$}) { $name = $1; next }
      $name = $1 if m{^(?:rename|copy) to (.*)$};
      if (/^(?:new file mode|(?:rename|copy) to) /) { for (private($name) ? "mot privé" : (), personal($name)) { print "$commit : $_ dans un nom de fichier\n"; $bad = 1 } next }
      if (/^@@ -\d+(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/) { ($old, $new, $line) = ($1 // 1, $3 // 1, $2 - 1); next }
      next unless s/^ {4}//;
      $line++;
    } else {
      if (/^-/) { $old--; next }
      if (/^ /) { $old--; $new--; $line++; next }
      next unless s/^\+//;
      $new--; $line++;
    }
    next if /verify-pr: ignore/;
    (my $bare = $_) =~ s/^\s+|\s+$//g;
    next if length $bare && grep { index($_, $bare) == 0 } @ignored;
    $unit = 1 if $ENV{TREE} && $cfg && /^(?:pub(?:\(\w+\))? )?mod \w+ \{/; # the tests of a Rust file
    $cfg = /^#\[cfg\(test\)\]/;
    my $test = $unit || $file =~ m{(^|/)tests/|(^|/)test[-_][^/]*$};
    $unit = 0 if /^\}/ || /^(?:pub\b.*)?mod .*\}\s*$/; # after this line, code again
    my $code = $file =~ /\.(?:rs|m?js|lua|luau|py|css|html|sql)$/;
    my %hit;
    $hit{"clé privée"} = 1 if /BEGIN [A-Z ]*PRIVATE KEY/;
    $hit{"adresse du calendrier"} = 1 if m{/cal/[0-9a-f]{24,}\b|/private-[0-9a-f]{16,}/}i;
    while (m{(?<![\w.-])ntfy\.sh/([\w-]+)}gi) { $hit{"sujet ntfy"} = 1 unless $1 =~ /^(docs|account|app|v1)$/ }
    $hit{$_} = 1 for personal($_);
    while (m{/(?:home|Users)/([a-z0-9_][\w.-]*)}gi) { $hit{"dossier personnel"} = 1 unless $1 =~ /^(user|toi|you|me|helvyx|runner)$/i }
    $hit{"nom Tailscale"} = 1 if /\b(?!ton-tailnet\b)(?:tail[0-9a-f]{4,}|[a-z]+-[a-z]+)\.ts\.net/i;
    $hit{"mot privé"} = 1 if private($_);
    $hit{"numéro de conteneur ou de machine"} = 1 if /\b(?:CT|LXC|VM|VMID)[ _#-]?\d{3,}\b/ || /\b(?:pct|qm) [a-z]+ \d{3,}\b/;
    $hit{"port ouvert au réseau"} = 1 if $file =~ /\.ya?ml$/ && /^\s*-\s*["\x27]?(?:0\.0\.0\.0:)?\d+:\d+["\x27]?\s*(?:#.*)?$/;
    while (m{\bbase_url["\x27]?\s*[:=]\s*["\x27]https?://([^/"\x27:]+)}gi) {
      $hit{"adresse d\x27un vrai serveur"} = 1 unless $test || $1 =~ /^(?:localhost|127\.0\.0\.1)$|(?:^|\.)(?:example|exemple)(?:\.[a-z]+)*$|\.(?:localhost|test|invalid)$|[<\$]|\.ton-tailnet\.ts\.net$/i;
    }
    my @value;
    push @value, $1 while /--(?:password|passphrase|pass|token|secret)[ =]["\x27]?([^"\x27`\s\$<>(){}\[\],;&|\\-][^"\x27`\s\$<>(){}\[\],;&|\\]{5,})/g; # an argument
    push @value, $1 while /(?<![\w-])(?:-u|--user)[ =]["\x27]?[\w.@-]+:([^"\x27\s\$<>{}]{6,})/g; # curl -u name:value
    # Quoted, perhaps after a type (const TOKEN: &str = "…"). A shell variable is not a value.
    push @value, grep { !/^\$\w+$|\$\(/ } $1 while /$key["\x27]?\s*(?::\s*&?[\w\x27<> ]+?)?\s*[:=]\s*["\x27]([^"\x27<>{}]{8,})["\x27]/g;
    push @value, $1 while /$key=([^"\x27`\s\$<>(){}\[\],;&|\\]{6,})/g;                   # NAME=value, ?token=value
    push @value, $1 if !$code && /$key["\x27]?\s*[:=]\s*(?!--)([^"\x27`\s\$<>(){}\[\],;&|\\]{6,})\s*(?:#.*)?$/; # YAML, properties
    $hit{"mot de passe ou secret en clair"} = 1 if grep { !/$dull/ } @value;
    while (m{postgres(?:ql)?://[^\s:/@"]+:([^\s@"]+)@([^\s:/"?]+)}g) {
      $hit{"mot de passe de base de données"} = 1 unless $1 =~ /^(test|password|mot-de-passe|p%40ss%2Fw|\$.*|<.*)$/ || $2 =~ /\.example$/;
    }
    if (!$test) {
      while (/(?<![\d.])((?:10\.\d+|192\.168|172\.(?:1[6-9]|2\d|3[01])|100\.(?:6[4-9]|[7-9]\d|1[01]\d|12[0-7]))\.\d+\.\d+)(?![\d.])(\/\d+)?/g) {
        $hit{"adresse IP privée"} = 1 unless $2 && $1 =~ /\.0$/; # a whole network, not a machine
      }
    }
    # Invented values fill the tests: in the whole tree, only what is never invented counts there.
    %hit = map { $_ => 1 } grep { /^(?:mot privé|clé privée|numéro)/ } keys %hit if $ENV{TREE} && $test;
    for (sort keys %hit) { print "$commit ", named($file), ":$line : $_\n"; $bad = 1 }
    END { $? = 1 if $bad }'
}

# Le script de la page : en morceaux joints par scripts/js.sh, ou en un seul fichier.
page_script() { if [ -f scripts/js.sh ]; then bash scripts/js.sh; else cat crates/server/assets/dashboard.js; fi; }
page_syntax() { if [ -f scripts/js.sh ]; then bash scripts/js.sh --check; else node --check crates/server/assets/dashboard.js; fi; }

versions() {
  local version top page worker bad=0 steps="" x y z w
  version=$(tr -d '[:space:]' < VERSION)
  top=$(sed -n 's/^## \[\([0-9][0-9.]*\)\].*/\1/p' CHANGELOG.md | head -n 1) # « Non publié » is not a version
  worker=$(sed -n "s/^const CACHE = '\([^']*\)'.*/\1/p" crates/server/assets/sw.js)
  page=$(page_script | sed -n 's/.*const PWA_CACHE_VERSION = "\([^"]*\)".*/\1/p')
  # Before a release, the section of the next version is on main and VERSION is not raised yet (release.sh).
  if [[ "$version" =~ ^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){3}$ ]]; then
    IFS=. read -r x y z w <<< "$version"
    steps="$x.$y.$z.$((w + 1)) $x.$y.$((z + 1)).0 $x.$((y + 1)).0.0"
  fi
  [ -n "$version" ] && [ -n "$top" ] && [[ " $version $steps " = *" $top "* ]] || { echo "VERSION = $version, CHANGELOG.md = $top"; bad=1; }
  [ -n "$worker" ] && [ "$worker" = "$page" ] || { echo "cache : sw.js = $worker, page = $page"; bad=1; }
  return $bad
}

# sqlx garde la somme de contrôle de chaque migration déjà livrée.
migrations() {
  local changed
  changed=$(git diff --no-renames --name-status "$base...HEAD" -- crates/core/migrations-pg) || return 1
  changed=$(grep -v '^A' <<< "$changed" || true)
  [ -z "$changed" ] || { echo "migration existante modifiée :"; echo "$changed"; return 1; }
}

commits() {
  local hash subject bad=0 empty='^(wip|fixup!|squash!|tmp|todo)(\([^)]*\))?[[:space:]:.!]*$'
  while IFS=$'\t' read -r hash subject; do
    [ -n "$hash" ] || continue
    if [ -z "$subject" ]; then echo "$hash : message vide"; bad=1
    elif [[ ${subject,,} =~ $empty ]]; then echo "$hash : le message ne dit rien"; bad=1
    elif [[ ${subject,,} =~ ^(wip|fixup!|squash!) ]]; then echo "attention : $hash est un travail en cours"
    fi
  done < <(git log --format='%h%x09%s' "$base..HEAD")
  return $bad
}

hygiene_checks() {
  listed_words > /dev/null ||
    echo "attention : pas de liste de mots privés ($words_file absent, vide ou illisible) : école et employeur non cherchés" | mask >&2
  check "aucune donnée privée ni secret" private_data commits
  check "aucune donnée privée dans les fichiers suivis" private_data tree
}
if [ "$hygiene" = 1 ]; then hygiene_checks; exit "$fails"; fi

if [ "$cargo" = 1 ]; then
  check "cargo fmt" cargo fmt --all --check
  check "cargo clippy sans avertissement" cargo clippy --workspace --all-targets -- -D warnings
else
  echo "passé cargo fmt et clippy (--skip-cargo)" >&2
  list+="- [ ] cargo fmt et clippy (non lancés)"$'\n'
fi
check "CSS compilé à jour" bash scripts/css.sh --check
check "syntaxe du JavaScript de la page" page_syntax
check "espacements sur l'échelle de 4 px" node scripts/test-spacing.mjs
before=$fails; fails=0
hygiene_checks
private=$fails; [ "$before" = 0 ] || fails=1
check "versions et cache de la page" versions
# Une base plus ancienne n'a pas ces scripts. Une branche qui les retire échoue.
rules() { # $1 = nom, $2 = script
  if [ -f "$2" ] || git cat-file -e "$base:$2" 2>/dev/null; then check "$1" node "$2"; else echo "passé $1 ($2 absent)" >&2; fi
}
rules "règles i18n FR/EN" scripts/test-i18n.mjs
rules "règles PR et design" scripts/test-pr-rules.mjs
check "migrations existantes inchangées" migrations
check "messages de commit" commits
# PostgreSQL jetable : arrêté à la fin, sauf s'il tournait déjà ou si HELVYX_TEST_DATABASE_SERVER en choisit un autre.
tests="non lancé" pages="non lancés"
if [ "$db$browser" != 00 ]; then
  ready=1
  if [ -z "${HELVYX_TEST_DATABASE_SERVER:-}" ] && [ -z "$(docker ps -q -f name='^helvyx-pg-test$')" ]; then
    trap 'trap "" INT TERM HUP; bash scripts/test-db.sh stop >/dev/null 2>&1' EXIT
    trap 'exit 130' INT TERM HUP
    started=0; start_log=$(bash scripts/test-db.sh start 2>&1) || started=$?
    # 125: docker refused, as when someone took the name since the look above. Theirs then, so not ours to stop.
    [ "$started" != 125 ] || trap - EXIT INT TERM HUP
    answer() { printf '%s\n' "$start_log"; return "$started"; }
    check "PostgreSQL de test" answer
    [ "$started" = 0 ] || ready=0
  fi
  if [ "$ready" = 1 ] && [ "$db" = 1 ]; then check "cargo test" cargo test --workspace; tests=lancé; fi
  if [ "$ready" = 1 ] && [ "$browser" = 1 ]; then
    check "helvyx compilé" cargo build -p helvyx-cli
    for page in ${VERIFY_PAGES:-base history phone theme look shell sources month day agenda-cards agenda-look event-form create-panel actions}; do
      check "Chromium : $page" env UX_ONLY="$page" node scripts/test-ux.mjs
    done
    for page in tabs notes leave; do check "Chromium : test-$page" node "scripts/test-$page.mjs"; done
    pages=lancés
  fi
fi
[ -z "$(git status --porcelain)" ] || echo "attention : des changements ne sont pas dans un commit, donc pas tous vérifiés" >&2

if [ "$notes" = 1 ]; then
  if [ "$private" != 0 ]; then
    echo "!! pas de brouillon : une donnée privée pourrait s'y trouver" >&2
  else
    log=$(git log --no-merges --reverse --format=%s "$base..HEAD")
    section() { # $1 = titre, $2 = types
      local found
      found=$(grep -E "^($2)(\([^)]*\))?!?: " <<< "$log" | sed -E 's/^[a-z]+(\(([^)]*)\))?!?: /\2 : /; s/^ : //; s/^/- /') || true
      [ -z "$found" ] || printf '### %s\n\n%s\n\n' "$1" "$found"
    }
    known='feat|fix|security|refactor|perf|docs|test|chore|ci|build|style|release'
    printf '## Résumé\n\n'
    section "Nouveautés (feat)" feat
    section "Sécurité (security)" security
    section "Corrections (fix)" fix
    section "Code (refactor)" 'refactor|perf'
    section "Documentation (docs)" docs
    section "Entretien (chore)" 'test|chore|ci|build|style|release'
    other=$(grep -vE "^($known)(\([^)]*\))?!?: " <<< "$log" | sed '/^$/d; s/^/- /') || true
    [ -z "$other" ] || printf '### Autres\n\n%s\n\n' "$other"
    printf '## Vérifications\n\n%s' "$list"
    [ "$tests" = lancé ] || echo "- [ ] cargo test avec PostgreSQL ($tests)"
    [ "$pages" = lancés ] || echo "- [ ] tests Chromium ($pages)"
  fi
fi
exit "$fails"
