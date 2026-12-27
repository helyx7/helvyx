## Ce que ça change

<!-- Une ou deux phrases. Pourquoi, pas seulement quoi. -->

## Comment vérifier

<!-- Étapes concrètes, commande ou écran. -->

## Vérifications

- [ ] `cargo test --workspace` passe
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` passe
- [ ] `cargo fmt --all --check` passe
- [ ] `bash scripts/test-self-update.sh` passe (si la mise à jour ou le script a changé)
- [ ] Si l'interface a changé : `bash scripts/js.sh --check`, et captures avant/après
- [ ] Si le schéma SQL a changé : nouveau fichier dans `crates/core/migrations-pg/`, pas de réécriture d'un fichier existant
- [ ] Pas de données personnelles, de jetons ni d'adresses réelles dans le diff, les captures ou les tests

## Notes

<!-- Décisions, risques, ce qui reste à faire. -->
