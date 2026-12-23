<p align="center">
  <img src="docs/brand/banner.svg" alt="Helvyx — Tes échéances, tes cours, tes notes" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence AGPL-3.0-or-later" src="https://img.shields.io/badge/licence-AGPL--3.0--or--later-ff5268"></a>
  <a href="https://github.com/helyx7/helvyx/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/helyx7/helvyx?label=version&color=ff5268"></a>
  <a href="https://github.com/helyx7/helvyx/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/helyx7/helvyx/actions/workflows/ci.yml/badge.svg"></a>
</p>

**Helvyx** réunit tes échéances, tes cours et tes notes dans un seul tableau de bord,
hébergé sur ton propre serveur.

## Pourquoi Helvyx ?

Les échéances d’un étudiant sont éparpillées : devoirs sur Moodle, événements dans Outlook,
réunions dans Teams, le reste dans des notes. Helvyx récupère tout et l’affiche sur un seul écran,
« Aujourd’hui ». Les rappels arrivent sur le téléphone, les notes sont reliées aux cours et aux documents. Les données restent sur ton serveur, sur ton réseau privé, et le code est publié sous licence AGPL : inspectable, modifiable, à faire tourner chez toi.

<p align="center"><img src="docs/screenshots/today-desktop.png" alt="L’écran Aujourd’hui en thème Noir : tâches à décider, grande date avec une gravure de montagnes et de soleil, tâches à faire" width="100%"></p>

<table><tr><td width="40%"><img src="docs/screenshots/today-desktop-blanc.png" alt="Le même écran Aujourd’hui en thème Blanc" width="100%"></td>
<td width="40%"><img src="docs/screenshots/agenda-desktop.png" alt="L’agenda de la semaine en thème Noir : un bloc par jour, une couleur et un point par agenda, les tâches sous les événements" width="100%"></td>
<td width="20%"><img src="docs/screenshots/today-phone.png" alt="L’écran Aujourd’hui sur téléphone, avec la barre de menu en bas" width="100%"></td></tr></table>

<p align="center"><img src="docs/screenshots/notes-desktop.png" alt="La page Notes en thème Noir : la liste des notes à gauche, le plan d’un exposé ouvert à droite" width="100%"></p>

## Fonctionnalités

**Organiser**
- **Aujourd’hui** : ce qui est à décider, à terminer et l’agenda du jour ; « Clore la journée » reporte le reste à demain
- **Tâches** : liste ou tableau, filtres, checklist, durée estimée, « Me rappeler » sans toucher à l’échéance, « Changer l’échéance », répétitions (chaque jour, chaque semaine, jours de semaine, le 1er du mois, toutes les N semaines)
- **Saisie rapide** : une ligne en français, par exemple `Exposé demain 16h30 #cours !2` ou `Payer le loyer urgent`, avec aperçu avant d’enregistrer
- **Agenda** : vues Jour, Semaine, Mois et Liste, une couleur par agenda ; événements importés (ICS, CalDAV) ou créés à la main, même après minuit, récurrence et rappel

**Lire et écrire**
- **Documents** : consulter et annoter PDF, images, texte et fichiers Office dans le navigateur
- **Notes** : Markdown, `[[liens]]` vers notes et documents, rétroliens, épingler, étiquettes
- **Texte gardé** : ce que tu tapes dans une note reste sur l’appareil si la page ou le serveur s’arrête, puis part dès que possible ; si la note a été modifiée ailleurs, Helvyx le dit et te laisse choisir
- **Boîte de réception** : trier ce que les sources ont importé — lire, créer une tâche, planifier, archiver

**Être prévenu**
- **ntfy** : rappels sur le téléphone avec les boutons « Terminer », « +1 h » et « Demain 8h »
- **Bureau** : notifications sur l’ordinateur
- **Résumé et heures calmes** : un résumé quotidien de la journée, sans notification pendant les heures choisies

**Partout**
- **PWA et APK Android** : installable sur Chrome, Android, Safari et iOS avec vue hors ligne ; APK TWA signée, mêmes données que la PWA
- **Widget pour PC** : les tâches et l’agenda du jour dans Noctalia (aperçu au survol, panneau au clic), Waybar ou SwiftBar (macOS), voir [docs/guides/WIDGET.md](docs/guides/WIDGET.md)
- **Téléphone** : barre de menu en bas, menu « Plus », bouton de recherche dédié
- **Palette `Ctrl K` et raccourcis** : chercher dans tâches, événements, notes et documents, ou créer une tâche ; `?` ouvre la liste, `g` puis une lettre change de page

**Garder le contrôle**
- **Sauvegardes et corbeille** : script local puis copie hors site chiffrée ; restaurer, supprimer définitivement, vidage automatique après un délai
- **Mises à jour signées** : seul un tag signé à quatre chiffres est installé
- **Statistiques** : tâches terminées, en retard, délai moyen, répartition par cours
- **Jetons agents** : jeton en lecture seule pour un agent IA

## État

**Fonctionne**
- Cœur et sources : config, base de données, auth, ICS, CalDAV, WebDAV, RSS, dossiers locaux, synchro manuelle ou automatique ; agenda exporté en ICS
- Serveur : login, tableau de bord, tâches, notes, documents, calendrier ; créer, filtrer, se rappeler, changer l’échéance, terminer, garder en retard
- Notifications ntfy et bureau : boutons, résumé quotidien, heures calmes
- Interface et Android : PWA responsive, thèmes Noir (défaut) et Blanc, ou Automatique selon l’appareil, vue hors ligne, APK TWA signé dès la v0.3.1.0

**Pas encore**
- Microsoft Graph (Outlook, Teams, SharePoint) — le plan B ICS est déjà là
- Lecture des mails (IMAP)
- Export Obsidian

## Installation

```bash
./scripts/install.sh          # poste de bureau : binaire + service utilisateur
./scripts/install.sh system   # serveur (Proxmox LXC, Pi) : service système (sudo)
```

La base PostgreSQL doit exister avant : voir « Base de données » dans [SERVER.md](docs/exploitation/SERVER.md). Le script compile en release, installe le binaire, crée la config, démarre le service et affiche l'état. Le même guide couvre l'installation sur un serveur. Avec Docker, la base est comprise : [DOCKER.md](docs/exploitation/DOCKER.md).

```bash
./scripts/first-run.sh                # compte + première synchro + état
./scripts/first-run.sh admin ~/vault  # idem, avec un dossier local (Obsidian)
# ou, étape par étape :
~/.local/bin/helvyx user add admin     # crée le compte (mot de passe ≥ 8 caractères)
~/.local/bin/helvyx doctor             # ce qui marche, ce qui manque, quoi faire
~/.local/bin/helvyx connect            # URL + sujet ntfy + QR code pour le téléphone
```

Mise à jour : `./scripts/update.sh`. Sauvegarde locale : `./scripts/backup.sh` (puis copie hors site).

<details>
<summary>npm (raccourcis locaux)</summary>

Le backend reste Rust : npm ne sert que de lanceur pratique. Aucune dépendance n'est installée (`npm install` est inutile).

```bash
cp .env.example .env.local     # une fois
npm run helvyx                  # dev  → http://helvyx.localhost:8790
npm start                      # service installé → URL de config.toml (HTTPS)
npm run open                   # ouvre l'URL dans le navigateur
npm run doctor                 # état / ce qui manque
npm run sync                   # synchro immédiate
npm run connect                # téléphone : URL, ntfy, QR code
npm run backup                 # snapshot base + blobs
./scripts/install-alias.sh     # alias shell : helvyx-run (une fois)
```

`helvyx-run` ouvre le serveur de développement, `helvyx` reste la CLI ; pour l'activer : `source ~/.zshrc`, puis `helvyx-run`. Si le port dev est déjà pris par Helvyx, l'alias ouvre l'instance existante.

`helvyx.localhost` est un alias : les navigateurs (Chrome, Firefox) résolvent tout `*.localhost` vers `127.0.0.1`, sans toucher `/etc/hosts`. Le port vient de `config.toml` pour le service, de `.env.local` pour le mode dev.

</details>

<details>
<summary>Démarrage manuel (développement)</summary>

```bash
cargo build --release
./target/release/helvyx user add admin        # mot de passe ≥ 8 caractères
./target/release/helvyx source add-local "Notes" ~/Notes --category Personnel
./target/release/helvyx sync
./target/release/helvyx serve                 # http://127.0.0.1:8787
```

Config : `~/.config/helvyx/config.toml` (créée au premier lancement, token calendrier généré automatiquement). Base : PostgreSQL 16 ou plus récent, à créer avant (étapes : [SERVER.md](docs/exploitation/SERVER.md), « Base de données ») ; son adresse est lue dans `HELVYX_DATABASE_URL`, sinon dans `~/.config/helvyx/secrets/database.env`. Fichiers : `~/.local/share/helvyx/` (`blobs/`). Variables utiles : `HELVYX_DATABASE_URL`, `HELVYX_CONFIG`, `HELVYX_DATA_DIR`, `HELVYX_BIND`, `HELVYX_PORT`, `HELVYX_BASE_URL`, `HELVYX_NTFY_URL`, `HELVYX_NTFY_TOPIC`, `HELVYX_SECURE_COOKIES=1`.

</details>

<details>
<summary>CLI</summary>

```bash
helvyx doctor                 # checklist : prêt / à vérifier / manquant + actions
helvyx doctor --json          # même rapport en JSON
helvyx connect                # connexion téléphone : URL, ntfy, QR code
helvyx user list
helvyx source list
helvyx source remove 2        # supprime la source et ses éléments importés
helvyx source kinds          # types de sources supportés
helvyx source add-ics "Moodle école" "https://…/calendar.ics" --category École
helvyx sync [--source ID] [--quiet]
helvyx notify test            # notification de test (ntfy + bureau)
helvyx notify digest          # envoie le résumé du jour maintenant
helvyx notify history         # 20 dernières notifications
```

</details>

<details>
<summary>Tests</summary>

```bash
cargo test --workspace            # code
node scripts/test-quick-add.mjs   # saisie rapide, sans navigateur
node scripts/test-ux.mjs          # pages dans Chromium, serveur jetable
```

</details>

## Documentation

- `MAP.md` : carte courte du dépôt, commandes, déploiement en cours
- `AGENTS.md` : façon de travailler, garde-fous, quel document lire (humains et agents IA)
- `docs/GLOSSARY.md` : le sens exact des mots de Helvyx
- `docs/comprendre/` et `docs/domain/` : architecture, flux de synchro, schéma, API, sécurité ; règles métier (tâches, événements, corbeille, synchro)
- `docs/guides/` et `docs/exploitation/` : ajouter une source, connecter le téléphone, Outlook, DavMail, versions ; serveur, ntfy, accès distant, matériel, migration
- `docs/decisions/` : journal des choix (ADR), études, suite du travail
- `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md` : versions, contribuer, signaler une faille en privé
- `deploy/` : unités systemd, Caddyfile, modèle WireGuard

## Licence

Code sous **GNU AGPL-3.0-or-later** (`LICENSE`) : si tu modifies Helvyx et le fais tourner
pour d'autres, même seulement sur un serveur, tu dois publier tes changements.
Le nom et le logo ne sont pas couverts par la licence : voir `TRADEMARKS.md`.
Polices et méthode de design : voir [docs/CREDITS.md](docs/CREDITS.md).