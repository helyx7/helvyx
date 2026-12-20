<p align="center">
  <img src="docs/brand/banner.svg" alt="Helvyx — Tes échéances, tes cours, tes notes" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="Licence AGPL-3.0-or-later" src="https://img.shields.io/badge/licence-AGPL--3.0--or--later-ff5268"></a>
  <img alt="Version 0.3.1.2" src="https://img.shields.io/badge/version-0.3.1.2-ff5268">
  <a href="https://github.com/helyx7/helvyx/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/helyx7/helvyx/actions/workflows/ci.yml/badge.svg"></a>
</p>

**Helvyx** réunit tes échéances, tes cours et tes notes dans un seul tableau de bord,
hébergé sur ton propre serveur.

## Pourquoi Helvyx ?

Les échéances d’un étudiant sont éparpillées : des devoirs sur Moodle, des événements dans
Outlook, des réunions dans Teams, et le reste dans des notes. Helvyx récupère tout cela
et l’affiche sur un seul écran, « Aujourd’hui », avec ce qui est à faire et ce qui est en retard.
Les rappels arrivent sur le téléphone, et les notes de cours sont reliées aux cours et aux documents.
Tout tourne sur ton propre serveur, accessible seulement depuis ton réseau privé, et le code
est publié sous licence AGPL : tu peux l’inspecter, le modifier, et le faire tourner chez toi.

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/today-desktop.png" alt="Aujourd’hui sur ordinateur"></td>
    <td width="50%"><img src="docs/screenshots/tasks-desktop.png" alt="Tâches en liste"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/quick-add-desktop.png" alt="Saisie rapide avec aperçu"></td>
    <td width="50%"><img src="docs/screenshots/agenda-desktop.png" alt="Agenda de la semaine"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/note-desktop.png" alt="Note Markdown avec encadrés et liens"></td>
    <td width="50%"><img src="docs/screenshots/stats-desktop.png" alt="Statistiques"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/palette-desktop.png" alt="Palette Ctrl K"></td>
    <td width="50%"><img src="docs/screenshots/shortcuts-desktop.png" alt="Raccourcis clavier"></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/settings-sources-desktop.png" alt="Réglages : synchronisation et sources"></td>
    <td width="50%"><img src="docs/screenshots/settings-notifications-desktop.png" alt="Réglages : notifications"></td>
  </tr>
  <tr>
    <td width="50%" align="center"><img src="docs/screenshots/today-phone.png" alt="Aujourd’hui sur téléphone" width="260"></td>
    <td width="50%" align="center"><img src="docs/screenshots/phone-menu.png" alt="Menu Plus sur téléphone" width="260"></td>
  </tr>
</table>

## Fonctionnalités

| Écran ou option | Ce que tu peux faire | Capture |
|---|---|---|
| **Aujourd’hui** | Voir ce qui est à décider, à terminer et l’agenda du jour ; progression de la journée ; « Clore la journée » reporte ce qui reste à demain | [voir](docs/screenshots/today-desktop.png) |
| **Tâches** | Liste ou tableau ; filtres (statut, priorité, catégorie, étiquette) ; checklist ; estimation de durée ; « Me rappeler » (le rappel bouge, l’échéance reste), « Changer l’échéance », terminer, garder en retard, retirer ; une date changée par la source est suivie tant que tu ne l’as pas changée toi-même | [voir](docs/screenshots/tasks-desktop.png) |
| **Saisie rapide** | Une ligne en français : `demain 16h30 #cours !2`, « tous les lundis », « toutes les 2 semaines », « du lundi au vendredi » ; aperçu avant d’enregistrer | [voir](docs/screenshots/quick-add-desktop.png) |
| **Répétitions** | Chaque jour, chaque semaine, jours de semaine, le 1er du mois, toutes les N semaines |  |
| **Agenda** | Vue semaine et jour ; événements importés (ICS Outlook, Moodle) ou créés à la main ; récurrence, rappel, lieu | [voir](docs/screenshots/agenda-desktop.png) |
| **Boîte de réception** | Ce que les sources ont importé et qui reste à trier : lire, créer une tâche, planifier, archiver |  |
| **Documents** | Consulter et annoter PDF, images, texte et fichiers Office dans le navigateur |  |
| **Notes** | Markdown : titres, listes, cases à cocher, encadrés, tableaux, `[[liens]]` vers notes et documents, rétroliens « Mentionné dans », épingler, étiquettes, tri | [voir](docs/screenshots/note-desktop.png) |
| **Statistiques** | Tâches terminées par semaine, ouvertes et en retard, délai moyen, répartition par cours, état des imports | [voir](docs/screenshots/stats-desktop.png) |
| **Corbeille** | Restaurer une tâche ou un événement ; supprimer définitivement ; vidage automatique après un délai |  |
| **Réglages → Général** | Fuseau horaire (résumé et heures calmes) |  |
| **Réglages → Notifications** | ntfy (priorité selon l’urgence, boutons « Terminer », « +1 h » et « Demain 8h »), notifications de bureau, résumé quotidien, heures calmes, historique | [voir](docs/screenshots/settings-notifications-desktop.png) |
| **Réglages → Synchronisation et sources** | Sources ICS, dossiers locaux, kit DavMail ; synchro manuelle ou automatique | [voir](docs/screenshots/settings-sources-desktop.png) |
| **Réglages → Agenda et tâches** | Délais de nettoyage (événements passés, tâches terminées, corbeille) |  |
| **Réglages → Apparence, Compte, État du hub, À propos** | Apparence, compte, diagnostic des connexions, badge de version en direct dans la barre latérale et les réglages |  |
| **Palette `Ctrl K` — recherche universelle** | Aller à une page, chercher dans tâches, événements, notes et documents ou créer une tâche ; 5 onglets de filtre ; `?` affiche les raccourcis, `g` puis une lettre change de page ; bouton de recherche dédié sur téléphone | [voir](docs/screenshots/palette-desktop.png) |
| **Raccourcis clavier** | `?` ouvre la liste ; `g` puis une lettre change de page (`g t` Tâches, `g a` Agenda…) | [voir](docs/screenshots/shortcuts-desktop.png) |
| **Menu « Plus » (téléphone)** | Documents, notes, statistiques, corbeille, réglages et « Clore la journée » depuis la barre du bas ; menu groupé en grille, menus `···` givrés anti-débordement | [voir](docs/screenshots/phone-menu.png) |
| **Application installable** | PWA sur Chrome, Android, Safari et iOS, shell fixe, vue hors ligne | [voir](docs/screenshots/today-phone.png) |
| **Application Android (APK)** | Emballée TWA signée dès la v0.3.1.0 : installation hors Play Store, mêmes données que la PWA ; guide `docs/guides/ANDROID.md` |  |
| **Barre latérale repliable (PC)** | Le bouton de bascule masque la barre latérale ; accès rapide à l’assistant de sources |  |
| **Réglages à onglets** | Onglets avec icônes ; pastille glissante sur mobile |  |
| **Dock flottant (téléphone)** | Dock en verre dépoli ; bouton « Nouveau » (`#mobileAddBtn`) pour l’ajout rapide |  |
| **Thème Signal Red** | Rouge signal pur sur noir obsidienne, sans orange ni jaune ; contraste AA |  |
| **Jetons agents** | `helvyx agent` crée un jeton en lecture seule pour un agent IA |  |
| **Sauvegardes** | `scripts/backup.sh` et copie hors site chiffrée (`scripts/offsite.sh`, restic) |  |
| **Mise à jour** | `scripts/self-update.sh` n’installe que les tags signés à quatre chiffres |  |

Démarrage rapide : voir [Installation](#installation).

Rust (axum + SQLite) côté serveur, interface web sans dépendances npm, embarquée dans le binaire.

**Licence** : code sous [GNU AGPL-3.0-or-later](LICENSE). Le nom et le logo Helvyx ne sont pas
couverts par la licence : voir [TRADEMARKS.md](TRADEMARKS.md).

## État

| Brique | État |
|---|---|
| Cœur (config, DB, modèles, auth, ICS) | fonctionnel |
| Ingestion dossier local + flux ICS | fonctionnel |
| Registre de sources (`crates/ingest/src/sources/`) | fonctionnel, un fichier par source |
| Serveur HTTP (login, dashboard, items, notes, docs, calendrier, SSE) | fonctionnel |
| Notifications ntfy + bureau | ntfy JSON avec priorité selon l'urgence (3→5), appui = ouvre l'élément, boutons « Terminer » / « +1 h » / « Demain 8h », résumé quotidien, aucun doublon (même après redémarrage), heures calmes dans le fuseau `calendar.timezone`, réglages et historique dans Réglages |
| Tâches | créer, filtrer, « Me rappeler », « Changer l’échéance », terminer, garder en retard ou retirer de Helvyx |
| Interface PWA responsive | Today-first, thème Signal Red (rouge pur sur obsidienne, contraste AA), shell fixe, vue hors ligne ; interface UHD (jetons de design, icônes SVG nettes, contraste WCAG AA, mises en page larges jusqu'à 4K) |
| Rappel d’échéance dépassée | notification ntfy verrouillage Android (serveur allumé requis) |
| Ingestion Microsoft Graph (Outlook/Teams/SharePoint) | à faire (plan B ICS déjà là) |
| Ingestion Moodle (token/ICS) | ICS prêt, à brancher |
| Export Obsidian | à faire |
| APK Android natif | emballée TWA signée depuis la v0.3.1.0 ; PWA installable disponible en complément |

## Installation

```bash
./scripts/install.sh          # poste de bureau : binaire + service utilisateur
./scripts/install.sh system   # serveur (Proxmox LXC, Pi) : service système (sudo)
```

Déploiement actuel : conteneur LXC Debian 13 (CT `<CT>`) sur un hôte Proxmox VE,
installé avec `./scripts/install.sh system` (binaire `/usr/local/bin/helvyx`,
service `helvyx.service`, données + config dans `/srv/helvyx`). HTTPS par
`tailscale serve` sur l'hôte Proxmox : `https://<machine>.<tailnet>.ts.net`
(tailnet uniquement). Détails : `docs/exploitation/HARDWARE.md`, `docs/exploitation/REMOTE-ACCESS.md`
et `MAP.md` (section « Live deployment »).

Le script compile en release, installe le binaire, crée la config et la base,
démarre le service et affiche l'état. Ensuite :

```bash
./scripts/first-run.sh                # compte + première synchro + état
./scripts/first-run.sh admin ~/vault  # idem, avec un dossier local (Obsidian)
# ou, étape par étape :
~/.local/bin/helvyx user add admin     # crée le compte (mot de passe ≥ 8 caractères)
~/.local/bin/helvyx doctor             # ce qui marche, ce qui manque, quoi faire
~/.local/bin/helvyx connect            # URL + sujet ntfy + QR code pour le téléphone
```

Mise à jour : `./scripts/update.sh` (refuse un arbre Git sale, reconstruit,
réinstalle, redémarre).
Sauvegarde locale : `./scripts/backup.sh` (puis copie hors site).

## npm (raccourcis locaux)

Le backend reste Rust : npm ne sert que de lanceur pratique. Aucune dépendance
n'est installée (`npm install` est inutile).

```bash
cp .env.example .env.local     # une fois (déjà fait sur cette machine)
npm run helvyx                  # dev  → http://helvyx.localhost:8790
npm start                      # service installé → URL de config.toml (HTTPS)
npm run open                   # ouvre l'URL dans le navigateur
npm run doctor                 # état / ce qui manque
npm run sync                   # synchro immédiate
npm run connect                # téléphone : URL, ntfy, QR code
npm run backup                 # snapshot base + blobs
./scripts/install-alias.sh     # alias shell : helvyx-run (une fois)
```

`helvyx-run` ouvre le serveur de développement, `helvyx` reste la CLI. Pour
l'activer : `source ~/.zshrc`, puis `helvyx-run`. Si le port dev est déjà pris
par Helvyx, l'alias ouvre l'instance existante au lieu d'afficher une erreur.

`helvyx.localhost` est un alias : les navigateurs (Chrome, Firefox) résolvent
tout `*.localhost` vers `127.0.0.1`, sans toucher `/etc/hosts`. Le port vient de
`config.toml` pour le service, de `.env.local` pour le mode dev.

## Démarrage manuel (développement)

```bash
cargo build --release
./target/release/helvyx user add admin        # mot de passe ≥ 8 caractères
./target/release/helvyx source add-local "Notes" ~/Notes --category Personnel
./target/release/helvyx sync
./target/release/helvyx serve                 # http://127.0.0.1:8787
```

Config : `~/.config/helvyx/config.toml` (créée au premier lancement, token
calendrier généré automatiquement).
Données : `~/.local/share/helvyx/` (`helvyx.db`, `blobs/`).

Variables utiles : `HELVYX_CONFIG`, `HELVYX_DATA_DIR`, `HELVYX_BIND`,
`HELVYX_PORT`, `HELVYX_BASE_URL`, `HELVYX_NTFY_URL`, `HELVYX_NTFY_TOPIC`,
`HELVYX_SECURE_COOKIES=1`.

## CLI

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

## Tests

```bash
cargo test --workspace
```

## Documentation

- `MAP.md` : carte courte du dépôt, commandes, déploiement en cours
- `AGENTS.md` : façon de travailler, garde-fous, quel document lire (humains et agents IA)
- `docs/GLOSSARY.md` : le sens exact des mots de Helvyx
- `docs/comprendre/` : architecture, flux de synchro, schéma, API, sécurité
- `docs/domain/` : règles métier (tâches, événements, corbeille, synchro)
- `docs/guides/` : ajouter une source, connecter le téléphone, Outlook, DavMail, versions
- `docs/exploitation/` : serveur, ntfy, accès distant, matériel, migration
- `docs/decisions/` : journal des choix (ADR), études, suite du travail
- `CHANGELOG.md` : ce qui change d’une version à l’autre
- `CONTRIBUTING.md` : comment contribuer, construire, tester
- `SECURITY.md` : signaler une faille en privé
- `deploy/` : unités systemd, Caddyfile, modèle WireGuard

## Licence

Code sous **GNU AGPL-3.0-or-later** (`LICENSE`) : si tu modifies Helvyx et le fais tourner
pour d'autres, même seulement sur un serveur, tu dois publier tes changements.
Le nom et le logo ne sont pas couverts par la licence : voir `TRADEMARKS.md`.
