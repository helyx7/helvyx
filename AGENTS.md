# AGENTS.md — travailler sur Helvyx

Helvyx est un hub personnel auto-hébergé : un binaire Rust (axum, PostgreSQL) qui importe des
calendriers et des dossiers, et sert une PWA en HTML/CSS/JS. `cargo build` n'a besoin ni de Node, ni du
réseau : le CSS est compilé par `scripts/css.sh` et gardé dans Git, le JavaScript est servi tel quel.

Ce fichier dit comment travailler. Les fichiers du dépôt sont dans [`MAP.md`](MAP.md) ; les règles
métier sont dans [`docs/domain/`](docs/domain/).

## Tu touches à X, lis Y

| Tu touches à… | Lis d'abord |
|---|---|
| un mot métier, dans l'interface, le code ou la doc | [`docs/GLOSSARY.md`](docs/GLOSSARY.md) |
| tâches : statuts, report, échéance, répétition | [`docs/domain/tasks.md`](docs/domain/tasks.md) |
| événements, agenda, RRULE, flux ICS exporté | [`docs/domain/events.md`](docs/domain/events.md) |
| corbeille, archives, suppression, délais de nettoyage | [`docs/domain/trash.md`](docs/domain/trash.md) |
| synchro, dédup, flux ICS importé, dossiers locaux | [`docs/domain/sync.md`](docs/domain/sync.md) |
| statistiques : chiffres, périodes | [`docs/domain/statistics.md`](docs/domain/statistics.md) |
| nouvelle source | [`docs/guides/ADDING-A-SOURCE.md`](docs/guides/ADDING-A-SOURCE.md) |
| crates, schéma, routes API, sécurité | [`docs/comprendre/ARCHITECTURE.md`](docs/comprendre/ARCHITECTURE.md) |
| notifications | [`ARCHITECTURE.md`, « Notifications »](docs/comprendre/ARCHITECTURE.md#notifications), puis [`NTFY.md`](docs/exploitation/NTFY.md) |
| interface | [`DESIGN.md`](DESIGN.md), [`PRODUCT.md`](PRODUCT.md) |
| installation, secrets, mise à jour, sauvegarde | [`docs/exploitation/SERVER.md`](docs/exploitation/SERVER.md) |
| Docker | [`docs/exploitation/DOCKER.md`](docs/exploitation/DOCKER.md) |
| HTTPS, Tailscale, accès distant | [`docs/exploitation/REMOTE-ACCESS.md`](docs/exploitation/REMOTE-ACCESS.md) |
| téléphone, PWA, APK | [`docs/guides/ANDROID.md`](docs/guides/ANDROID.md) |
| Outlook, Microsoft Graph | [`docs/guides/OUTLOOK.md`](docs/guides/OUTLOOK.md) |
| version, publication | [`docs/guides/VERSIONS.md`](docs/guides/VERSIONS.md) |
| un choix structurant | [`docs/decisions/DECISIONS.md`](docs/decisions/DECISIONS.md) |

## Commandes

```bash
cargo check --workspace --all-targets     # doit rester silencieux
./scripts/test-db.sh start                # PostgreSQL jetable (docker) pour les tests ; stop à la fin
cargo test --workspace
bash scripts/js.sh --check   # si l'interface change
npm run helvyx                            # serveur de dev : http://helvyx.localhost:8790
cargo run -p helvyx-cli -- --help         # toutes les commandes de la CLI
cargo run -p helvyx-cli -- doctor         # prêt / à vérifier / manquant
```

Test manuel de bout en bout, sans toucher aux vraies données :

```bash
export HELVYX_CONFIG=/tmp/helvyx-test/config.toml
export HELVYX_DATA_DIR=/tmp/helvyx-test/data
export HELVYX_DATABASE_URL=postgres://postgres:test@127.0.0.1:55432/postgres   # scripts/test-db.sh start
mkdir -p /tmp/helvyx-test/notes
printf '%s\n' smoke-test-1234 | cargo run -p helvyx-cli -- user add admin --password-stdin
cargo run -p helvyx-cli -- source add-local "Notes" /tmp/helvyx-test/notes
cargo run -p helvyx-cli -- sync
cargo run -p helvyx-cli -- serve --port 8799
# puis : /healthz, POST /api/login, /api/dashboard
```

## Garde-fous

1. **Aucun secret ni donnée personnelle** dans Git, le chat ou un fichier non ignoré.
2. **Migrations en ajout seul** : créer `crates/core/migrations-pg/000N_*.sql`. Ne jamais modifier un
   fichier existant, même un commentaire : sqlx vérifie les sommes de contrôle.
3. **Une source ne touche jamais SQL** : elle produit des `IncomingItem`, seul `Engine` écrit en base.
4. **Tout ce qui vient d'Internet est non fiable** : délai maximal, taille bornée, aucune exécution.
5. **L'API reste derrière l'authentification.** Les seules routes publiques sont celles du routeur
   `public` (`crates/server/src/lib.rs`). Ne jamais exposer le port 8787 sur Internet.
6. **Tout texte du serveur et de la CLI en deux langues** : `tr("English", "Français")` ou `tr!(…)`
   (`crates/core/src/lang.rs` ; un test refuse le français seul) ; erreurs internes journalisées et renvoyées sans détail
   (`AppError::internal`). Code et identifiants en anglais.
7. **Le skill de design** `.claude/skills/impeccable/` reste local : ne pas le committer.
8. **`gh`** doit être connecté au compte `helyx7`.

## Terminé quand

- `cargo check` est silencieux et `cargo test` est vert.
- Le chemin touché (synchro, API ou interface) a été essayé à la main.
- Si le comportement change, la règle est corrigée à son seul endroit : le fichier de la table ci-dessus.
- `MAP.md` est à jour si un fichier important a bougé.
- Un commit par idée, au présent, au format décrit dans [`CONTRIBUTING.md`](CONTRIBUTING.md).
