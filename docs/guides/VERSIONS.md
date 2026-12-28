# Versions

Une version s'écrit en quatre chiffres : `X.Y.Z.W`, lue dans le fichier `VERSION`.
Elle est affichée dans le hub (État, À propos), dans `helvyx --version` et envoyée dans le
user-agent. Le `Cargo.toml` reste en `0.0.1` : Cargo n'accepte que trois chiffres.

| Chiffre | Quand le monter | Exemple |
|---|---|---|
| 1er (`X`) | Réservé : `1.0.0.0` n'est pas défini pour l'instant | — |
| 2e (`Y`) | Gros changement : refonte, migration de données | `0.1.0.0` |
| 3e (`Z`) | Fonctionnalité ou écran nouveau | `0.0.1.0` |
| 4e (`W`) | Correctif ou petit changement | `0.0.0.1` |

Un chiffre monté remet à zéro tous les chiffres de droite (`0.0.3.2` + feature = `0.0.4.0`).

## Publier

```sh
scripts/release.sh fix        # ou feature, ou big
```

Avant : fusionne les PR de la version, écris sa section dans `CHANGELOG.md`, pousse `main` et attends
la fin des contrôles. Le script lit GitHub avec `gh`, n'y écrit jamais, et s'arrête avec une phrase quand :

- la branche n'est pas `main`, ou `main` n'est pas au même commit que sur GitHub (en retard ou en avance) ;
- `CHANGELOG.md` n'a pas de section remplie pour la nouvelle version ;
- les contrôles du commit sur GitHub ne sont pas tous finis et verts ;
- une PR encore ouverte est citée (`#123` ou son adresse) dans cette section, ou dans le texte du jalon
  GitHub dont le titre porte la version ;
- GitHub ne répond pas, l'arbre de travail n'est pas propre, la clé de signature manque ou le tag existe déjà.

Aucune option ne saute ces contrôles. Test : `bash scripts/test-release.sh`.

Quand tout est prêt, il met à jour `VERSION`, crée le
commit `release: vX.Y.Z.W` et un tag annoté **signé** `vX.Y.Z.W` (`git tag -s`). Il ne
pousse rien : il affiche la commande `git push origin HEAD vX.Y.Z.W` à lancer soi-même.

Le serveur (`scripts/self-update.sh`) ne prend que les tags à quatre chiffres : les anciens
tags `v0.x.y` ne sont jamais installés.
