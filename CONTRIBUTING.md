# Contribuer à Helvyx

Merci de vouloir aider. Helvyx est un petit projet personnel : les issues et les pull
requests sont les bienvenues, même petites.

## Avant de commencer

- Pour un bug, ouvre une issue avec le modèle « Bug ». Pour une idée, le modèle « Idée ou demande ».
- Pour une faille de sécurité, **n'ouvre pas d'issue** : voir [SECURITY.md](SECURITY.md).
- Lis `AGENTS.md` (façon de travailler, garde-fous) et `docs/comprendre/ARCHITECTURE.md` (crates, flux, API).

## Mots privés

1. Crée `~/.config/helvyx/private-words`, un nom par ligne (les lignes `#` sont ignorées). Exemple inventé : `EcoleExemple`, `ServeurTest`.
2. Garde ce fichier sur ton ordinateur : ne l'ajoute jamais au dépôt et ne le colle jamais dans une issue.
3. `HELVYX_PRIVATE_WORDS` permet de choisir un autre fichier.
4. `bash scripts/verify-pr.sh --hygiene` lance uniquement ce contrôle ; il affiche le fichier et la ligne, jamais le mot.
5. Pour un faux positif, termine la ligne par `verify-pr: ignore`.

## Construire et tester

```bash
cargo build --release
./scripts/test-db.sh start            # PostgreSQL jetable pour les tests (docker), stop à la fin
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/verify-pr.sh            # avant une pull request, après tes commits ; --notes écrit un brouillon
bash scripts/test-self-update.sh     # si tu touches à la mise à jour
bash scripts/test-backup.sh && bash scripts/test-restore.sh && bash scripts/test-restore-check.sh   # si tu touches aux sauvegardes
```

Si tu touches à l'interface :

```bash
bash scripts/js.sh --check
bash scripts/css.sh                  # après un changement de style : recompile dashboard.css
node scripts/test-filters.mjs        # recherches
node scripts/test-quick-add.mjs      # dates de l'ajout rapide
node scripts/test-spacing.mjs        # marges et écarts sur l'échelle de 4 px
node scripts/test-leave.mjs          # une tâche cochée survit au départ de la page
node scripts/test-notes.mjs          # le texte d'une note n'est jamais perdu
```

`test-leave` et `test-notes` ont besoin de Chromium et de Node 22 ou plus. La CI ne les lance pas :
lance-les toi-même.

L'interface est embarquée dans le binaire. `cargo build` n'a besoin ni de Node, ni du réseau. Le
JavaScript est servi tel quel, sans dépendance npm : garde-le comme ça. Le CSS est compilé par
`scripts/css.sh` et le résultat est dans Git : change les sources dans `crates/server/assets/css/`,
jamais `dashboard.css` (ADR-019).

## Commits et pull requests

- Un sujet par pull request. Une PR petite est relue plus vite.
- Messages de commit au format `type(zone): résumé` : `feat`, `fix`, `docs`, `chore`,
  `style`, `test`, `perf`, `release`. Exemple : `fix(quick-add): répétition mensuelle au 31`.
- Le modèle de PR (`.github/PULL_REQUEST_TEMPLATE.md`) liste les vérifications à cocher.
- Pas de données réelles dans les tests, les captures ou les exemples : utilise des noms
  et des cours inventés.

## Versions

Les numéros suivent `X.Y.Z.W` (fichier `VERSION`) et montent par petits pas. Les règles et le script de publication
sont dans [docs/guides/VERSIONS.md](docs/guides/VERSIONS.md). Ne modifie pas `VERSION` dans une PR :
c'est le mainteneur qui publie.

## Licence

En contribuant, tu acceptes que ton code soit publié sous **GNU AGPL-3.0-or-later**
([LICENSE](LICENSE)). Le nom et le logo Helvyx ne sont pas couverts par la licence
([TRADEMARKS.md](TRADEMARKS.md)).
