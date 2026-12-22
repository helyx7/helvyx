# Contribuer à Helvyx

Merci de vouloir aider. Helvyx est un petit projet personnel : les issues et les pull
requests sont les bienvenues, même petites.

## Avant de commencer

- Pour un bug, ouvre une issue avec le modèle « Bug ». Pour une idée, le modèle « Idée ou demande ».
- Pour une faille de sécurité, **n'ouvre pas d'issue** : voir [SECURITY.md](SECURITY.md).
- Lis `AGENTS.md` (façon de travailler, garde-fous) et `docs/comprendre/ARCHITECTURE.md` (crates, flux, API).

## Construire et tester

```bash
cargo build --release
./scripts/test-db.sh start            # PostgreSQL jetable pour les tests (docker), stop à la fin
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/test-self-update.sh     # si tu touches à la mise à jour
bash scripts/test-backup.sh && bash scripts/test-restore.sh   # si tu touches aux sauvegardes
node --check crates/server/assets/dashboard.js   # si tu touches à l'interface
```

L'interface est en JavaScript et CSS simples, embarqués dans le binaire : pas de build,
pas de dépendance npm. Garde-le comme ça.

## Commits et pull requests

- Un sujet par pull request. Une PR petite est relue plus vite.
- Messages de commit au format `type(zone): résumé` : `feat`, `fix`, `docs`, `chore`,
  `style`, `test`, `perf`, `release`. Exemple : `fix(quick-add): répétition mensuelle au 31`.
- Le modèle de PR (`.github/PULL_REQUEST_TEMPLATE.md`) liste les vérifications à cocher.
- Pas de données réelles dans les tests, les captures ou les exemples : utilise des noms
  et des cours inventés.

## Versions

Les numéros suivent `X.Y.Z.W` (fichier `VERSION`). Les règles et le script de publication
sont dans [docs/guides/VERSIONS.md](docs/guides/VERSIONS.md). Ne modifie pas `VERSION` dans une PR :
c'est le mainteneur qui publie.

## Licence

En contribuant, tu acceptes que ton code soit publié sous **GNU AGPL-3.0-or-later**
([LICENSE](LICENSE)). Le nom et le logo Helvyx ne sont pas couverts par la licence
([TRADEMARKS.md](TRADEMARKS.md)).
