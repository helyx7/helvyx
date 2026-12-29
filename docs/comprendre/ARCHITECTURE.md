# Architecture

## But et contraintes

Un seul utilisateur, plusieurs sources, un seul endroit pour tout retrouver.
Contraintes qui expliquent la plupart des choix :

- **Auto-hébergé** : sur ton ordinateur, un petit serveur, un Raspberry Pi ou dans un conteneur, par exemple ;
  connexion domestique classique.
- **Rust au maximum**, interface web légère, installable en PWA sur Android et
  iOS.
- **Hors ligne d'abord** : la base et les fichiers vivent à la maison.
- **Sources hostiles** : les API Microsoft et Moodle peuvent changer, limiter,
  ou refuser le consentement. Chaque source doit pouvoir échouer seule.

## Vue d'ensemble

```
 Outlook / Teams / SharePoint ─┐
 Moodle (ICS) ─────────────────┼──> crates/ingest ──> PostgreSQL ──> crates/server ──> navigateur
 Dossier local / Obsidian ─────┘        │                          │
                                        │                          └──> flux ICS (téléphone)
                                        └──> crates/notify (ntfy, bureau)
```

Le serveur et le planificateur tournent dans le même processus (`helvyx serve`).
La synchro automatique suit un réglage modifiable à chaud ([sync.md](../domain/sync.md#planification)).
Déclenchement manuel par source depuis l'UI ou la CLI.

## Crates

| Crate | Responsabilité | Ne fait pas |
|---|---|---|
| `helvyx-core` | config, chemins, pool PostgreSQL, migrations, modèles, auth, ICS | aucune I/O réseau |
| `helvyx-ingest` | fetchers, normalisation, dédup, blobs, catégories, runs | aucune route HTTP |
| `helvyx-notify` | envoi ntfy et bureau, heures calmes | ne décide pas *quand* notifier |
| `helvyx-server` | routes axum, sessions, SSE, export ICS, shell PWA | aucune synchro directe |
| `helvyx-cli` | binaire `helvyx`, commandes, boucle de fond | aucune logique métier propre |

Règle de dépendance : `cli → server → ingest → notify → core`. Aucun retour en
arrière.

## Flux de synchronisation

1. `Engine::sync_source(&source)` ouvre une ligne `sync_runs` (`running`).
2. `sources::fetcher()` mappe `source.kind` vers une implémentation de
   `SourceFetcher`.
3. `fetch()` renvoie un `Fetched` : des `IncomingItem` normalisés, ou
   `items: None` si le serveur répond 304 (flux ICS inchangé). Dans ce cas
   le moteur n'écrit rien et ne supprime rien ; il enregistre seulement la
   synchro comme réussie. Une source ne connaît ni SQL ni le schéma.
4. Pour chaque item, `Engine::upsert` :
   - cherche `(source_id, external_id)` ;
   - compare `content_hash` (titre, résumé, corps, dates) ;
   - insère ou met à jour `items` ;
   - écrit les fichiers dans `blobs/<sha256>` et une ligne `documents` ;
   - crée/met à jour `events` si `event_uid` est présent ;
   - crée/met à jour une `tasks` liée si `due_at` est présent et que ce n'est pas un événement ;
   - le worker de rappels crée séparément les notifications `pending` pour les
     tâches à échéance.
5. Le run est clôturé (`ok` ou `error`), `sources.last_*` est mis à jour.
6. Un cycle de rappels tourne aussitôt ([Notifications](#notifications)).
7. `broadcast` envoie `refresh` aux onglets ouverts via SSE. Depuis la CLI (`helvyx sync`, `helvyx source add-*/remove`), un `NOTIFY helvyx_refresh` PostgreSQL (charge utile vide) prévient le serveur, qui relaie `refresh` via `PgListener`.

Propriétés importantes :

- **Idempotent** : re-synchroniser sans changement donne `inchangés=N`.
- **Isolé** : l'échec d'une source n'empêche pas les autres.
- **Traçable** : chaque run garde le nombre de nouveaux, mis à jour, échoués et
  l'erreur éventuelle.

## Schéma PostgreSQL

| Table | Rôle |
|---|---|
| `users`, `sessions` | un compte local, argon2id, sessions hashées SHA-256 |
| `sources` | kind, nom, config JSON, cadence, dernier état |
| `items` | tout élément normalisé (mail, event, doc, note externe) |
| `documents` | fichiers importés, contenu adressé par SHA-256 |
| `annotations` | surlignage/note par page de document (schéma prêt, UI à faire) |
| `notes` | notes personnelles Markdown, liées à un item ou un document |
| `note_versions` | ancien texte des notes, rempli par un déclencheur ([historique](../domain/trash.md#historique-des-notes), ADR-023) |
| `events` | calendrier, UID stable pour l'export ICS |
| `tasks` | échéances, priorité, statut (`open`, `late`, `done`, `dismissed`), `remind_at`, `managed_by_source`, `source_due_at` (dernière date de la source, ADR-016) |
| `events` | titre, horaires, lieu, catégorie et `description` ICS conservée |
| `notifications` | file d'envoi (canal, priorité, planification, `dedupe_key`, essais, erreur) |
| `notification_actions` | jetons des boutons ntfy (SHA-256 seulement, usage unique) |
| `sync_runs` | historique de synchro par source ([durée](../domain/sync.md#planification)) |
| `categories` | nom, couleur, règles (liste de mots-clés) |
| `settings` | préférences clé/valeur JSON |
| `secrets` | tokens (Microsoft, Moodle) — prévu, pas encore utilisé |
| `user_time_zone` | fuseau de `config.toml`, copié au démarrage pour les dates civiles (ADR-018) |

Instants en `timestamptz` (UTC) ; une journée entière a aussi sa date civile (`tasks.due_date`,
`events.start_date`, `events.end_date`), remplie par un déclencheur. Recherche : sans
accents, début de mot, racine française ou anglaise (les 145 000 premiers caractères d'un texte ; ADR-024, migration `0017`) ; colonne `search` calculée par PostgreSQL et index GIN pour `notes`, `tasks` (avec étiquettes), `documents`, `events` et `items` (ADR-021, migrations `0010` et `0011` : petits mots, apostrophe courbe et secours `pg_trgm` sur fautes de frappe), exposée aussi par la route authentifiée `GET /api/search` (filtres `from`, `to`, `source`, `category` et `tag`), avec index partiels et contraintes `IS JSON ARRAY` (migrations `0012` et `0020`). Durée d'un événement : colonne `events.span` calculée par
PostgreSQL, index GiST (ADR-022).

Migrations : `crates/core/migrations-pg/*.sql`, appliquées par sqlx au démarrage. Ne jamais modifier une
migration déjà livrée.

## Règles métier

Le comportement des [tâches](../domain/tasks.md), des [événements](../domain/events.md), de la
[corbeille](../domain/trash.md) et de la [synchro](../domain/sync.md) est décrit dans `docs/domain/`.
Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md).

## API HTTP

Publiques :

| Route | Rôle |
|---|---|
| `GET /` | UI (HTML embarqué) |
| `GET /app.css`, `GET /app.js` | styles et interface PWA embarqués |
| `GET /healthz` | sonde : 200 si la base répond en 800 ms, sinon 503 |
| `POST /api/login` | session cookie `helvyx_session` |
| `POST /api/notifications/action` | boutons ntfy (jeton à usage unique, 30 req/min) |
| `GET /cal/{token}/helvyx.ics` | abonnement calendrier en lecture seule |

Authentifiées (cookie) :

| Route | Rôle |
|---|---|
| `GET /api/me`, `POST /api/logout` | identité, déconnexion |
| `GET /api/config` | URL du calendrier, timezone, état ntfy, `sync_interval_minutes` (effectif) |
| `GET /api/readiness` | checklist prêt / à vérifier / manquant + actions |
| `GET /api/dashboard` | agrégats du jour ; `past_events` et `trash` (badges) |
| `GET /api/stats` | Statistiques : tâches terminées par semaine (8), en retard, délai moyen, par catégorie ; heures de cours par module (9 semaines, `unparsed_series` = règles de répétition illisibles) ; imports par jour et source, erreurs de synchro (14 jours) ; documents et notes. Lecture seule, calculé à la demande (`crates/core/src/stats.rs`). |
| `GET /api/items?q=&category=&kind=&status=` | recherche plein texte + filtres |
| `GET|PATCH /api/items/{id}` | détail, statut/priorité/catégorie |
| `GET /api/events?from=&to=` | calendrier (hors corbeille et archivés) |
| `GET /api/events/past?days=` | À décider : [événements passés](../domain/events.md#événement-passé) sans décision ni tâche liée |
| `POST /api/events/{id}/decide` | `{action: task\|archive\|trash, due_at?, title?}` ; `task` renvoie `{ok, task}` |
| `POST /api/events/past/decide-all` | `{action: "archive"}` → `{count}` |
| `DELETE /api/tasks/{id}`, `DELETE /api/events/{id}` | mettent à la corbeille (`{ok, trashed}`) |
| `GET /api/trash` | `{tasks, events, items, archived, done, dismissed, purge_days}` |
| `POST /api/trash/{task\|event\|item}/{id}/restore` | restaure |
| `DELETE /api/trash/{task\|event\|item}/{id}`, `DELETE /api/trash` | supprime pour de bon ([trash.md](../domain/trash.md#supprimer-pour-de-bon)), vide → `{count}` |
| `GET /api/tasks?view=active|review|late|reminders|done|dismissed|history|all&recent_done=true` | listes et files de décision ; `q` : partie du titre ou de la description, sans tenir compte des accents ni de la casse ; `recent_done` ajoute les tâches finies récemment (`done_task_days`) |
| `POST /api/tasks` | créer une tâche manuelle ou liée à un élément (`description` acceptée) |
| `PATCH /api/tasks/{id}` | modifier une tâche active (`description` : `null` efface, 4000 caractères max) |
| `POST /api/tasks/{id}/action` | `complete`, `reopen`, `keep_overdue`, `reschedule`, `snooze`, `cancel_reminder`, `dismiss` ([effets](../domain/tasks.md#actions-post-apitasksidaction)) |
| `GET /api/documents?limit=&offset=&q=&source=` | liste des documents (1000 par défaut) ; `q` : mots ou partie du titre, sans tenir compte des accents ni de la casse, meilleur résultat d'abord ; des mots trouvent aussi le contenu d'un fichier texte importé, après les titres, avec `in_text: true` |
| `GET /api/documents/{id}/file` | téléchargement/affichage du blob |
| `GET|POST /api/notes`, `PATCH|DELETE /api/notes/{id}` | notes (`GET` : `q`, `tag`, `sort`=updated\|title ; titres triés sans accents). Chaque note porte `version` (texte opaque, change avec le contenu) ; `PATCH` avec `base_version` périmée : 409, rien n’est écrit, `{error, note}` donne la note actuelle ; sans `base_version`, écrit toujours |
| `GET /api/notes/{id}/versions`, `GET /api/notes/deleted` | [historique](../domain/trash.md#historique-des-notes) d’une note, et notes supprimées qui peuvent revenir (leur dernière version) : `[{id, note_id, title, saved_at, deleted, chars}]`, la plus récente d’abord, sans le texte |
| `GET /api/notes/versions/{version_id}` | une version avec `body_md`, `tags` (texte JSON, comme dans une note) et `category` |
| `POST /api/notes/versions/{version_id}/restore` | reprendre cette version, ou faire revenir la note supprimée avec le même `id` ; répond la note, comme `PATCH` |
| `DELETE /api/notes/versions/{version_id}`, `DELETE /api/notes/{id}/versions` | effacer pour de bon une version, ou tout l’historique d’une note, même supprimée |
| `POST /api/notes/render` | aperçu Markdown d’un brouillon (même rendu que la liste de documents) |
| `GET|PUT /api/notes/settings` | tri par défaut et modèle de nouvelle note |
| `GET /api/sources`, `POST /api/sources/{id}/sync` | état et synchro |
| `POST /api/sources/discover` | agendas d'un compte CalDAV : `{url, username, password}` → `[{name, url}]` ; n'enregistre rien |
| `POST /api/sources/{id}/replace` | nouvelle adresse (`url`), `username` ou `password` d'une source ICS, RSS, CalDAV, WebDAV, GitHub ou GitLab (pour ces deux dernières, `password` est le jeton) ; un champ absent ou vide ne change pas. L'adresse est essayée avant ; éléments, tâches et notes restent. Autre serveur : mot de passe obligatoire. `428` : la nouvelle adresse ne contient rien de connu, renvoyer avec `confirm: true` (la synchro suivante retire alors les événements à venir sans tâche, note ni document) |
| `GET /api/categories` | catégories et couleurs |
| `GET /api/notifications`, `POST /api/notifications/test` | historique, test ntfy |
| `GET|PUT /api/notifications/settings` | réglages de notification à chaud |
| `GET|PUT /api/settings` | préférences |
| `GET /api/stream` | SSE `refresh` |

Toutes les réponses d'erreur sont `{ "error": "message" }`, en anglais ou en français selon le réglage `lang`.

## Notifications

`helvyx-notify` expose `Notice` et `Notifier` :

- **ntfy** : POST sur `{ntfy_url}/{topic}` avec `Title`, `Priority`, `Tags`,
  `Click`, `Actions` ; supporte un token bearer et un serveur auto-hébergé.
- **bureau** : `notify-send` (Linux) ; limites dans [NTFY.md](../exploitation/NTFY.md#6-pièges-connus).
- **heures calmes** : fenêtre `HH:MM` (fuseau `calendar.timezone`) qui peut
  traverser minuit ; ce qui est dû pendant la fenêtre part à la fin. Passent outre :
  le test manuel et, si `tasks_pierce_quiet` est vrai (faux par défaut), les rappels
  des tâches très importantes.

Le worker (`helvyx_ingest::reminders::run_cycle`) tourne chaque minute dans
`helvyx serve` :

1. rappels des [tâches](../domain/tasks.md#notifications-dune-tâche)
   et des [événements](../domain/events.md#rappels) ; échéance dépassée : priorité 5 ;
2. résumé quotidien groupé (`digest_time`, 07:30 par défaut) : échéances du
   jour, retards, agenda. Généré au plus 4 h après l'heure prévue ;
3. envoi des lignes `pending` dues, en JSON vers ntfy (`POST ntfy_url`,
   jeton `Authorization: Bearer` optionnel), avec `click` vers
   `base_url/?task=<id>` ou `base_url/?view=today` et des boutons
   « Terminer », « +1 h », « Demain 8h » pour une tâche (« Ouvrir » sinon,
   ntfy limite à 3 boutons) ;
4. purge des jetons d'action expirés.

Dédup : chaque ligne a une `dedupe_key` unique (`task:<id>:<date>:<j>`,
`event:<id>:<début>:<minutes>`, `digest:<AAAA-MM-JJ>`) et elle est réservée
(`sending`) avant l'appel réseau. Un redémarrage ne renvoie donc rien. Un
échec réseau est retenté 3 fois (10 puis 20 min), jamais après un succès.

Boutons : jetons aléatoires à usage unique (7 jours), seul leur SHA-256 est en
base (`notification_actions`). Utiliser un bouton invalide les autres boutons
de la même tâche. Route publique `POST /api/notifications/action`
`{"token": "…"}` (jeton dans le corps, jamais dans l'URL ni les logs).

Réglages modifiables à chaud (`GET/PUT /api/notifications/settings`) :
stockés dans `settings` (clé `notifications`) par-dessus `config.toml`.
L'URL, le sujet et le jeton ntfy restent dans le fichier.

## PWA et indisponibilité du serveur

`/` sert le shell HTML; `/app.css`, `/app.js`, manifeste, icônes et service worker
sont intégrés au binaire. Le service worker met en cache uniquement ce shell
statique, jamais `/api/*` ni les données privées. Si l'hôte est arrêté, l'app
installée affiche une page hors ligne avec vérification Tailscale et bouton
Réessayer; elle ne prétend pas afficher les dernières données à jour. Le
document garde le viewport fixe et laisse défiler uniquement la zone de contenu.

## Checklist de préparation

`helvyx_core::readiness` produit une liste de contrôles indépendants, utilisée
par `helvyx doctor`, `helvyx connect` et l'écran Réglages de l'UI. Trois états :

- **Missing** (✗) : une action est nécessaire pour que la promesse soit tenue
  (compte absent, aucune source, pas de HTTPS, pas de ntfy, pas de sauvegarde).
- **Warn** (!) : optionnel, recommandé, ou bloqué par un tiers (Graph en attente
  de consentement, sauvegarde non copiée hors site).
- **Ok** (✓) : vérifié.

Chaque contrôle porte une `action` concrète. Ils couvrent : configuration,
espace disque, base, compte, sources, fraîcheur de synchro, HTTPS/PWA, ntfy,
notifications en attente, WireGuard, Tailscale, accès distant, VPS (utile
seulement sans IPv4 publique), Moodle, Microsoft, Obsidian, sauvegarde, service
systemd et préparation du téléphone.

## Sécurité

- Un compte, mot de passe argon2id, session en cookie `HttpOnly`, `SameSite=Lax`,
  `Secure` quand `server.secure_cookies = true`. Le mot de passe n'est saisi que
  par `helvyx user add` ([SERVER.md](../exploitation/SERVER.md#pièges-connus)). Le hash est vérifié par test (`$argon2id$`).
- `/api/login` : le corps de la requête n'est pas journalisé (le `TraceLayer`
  ne log que méthode, chemin et statut). Dix échecs par minute au plus, tous appareils confondus,
  puis 429 ; une session ouverte continue. Un nom inconnu répond aussi lentement qu'un mauvais mot de passe.
- Le token ICS est un secret de lecture : 24 octets aléatoires, comparable en
  temps constant côté route (à durcir).
- Aucun port exposé à Internet : le serveur écoute sur `127.0.0.1` derrière Caddy
  ou `tailscale serve` ; WireGuard pour le réseau privé. Exception :
  dans un conteneur, par exemple, `bind = "0.0.0.0"` pour que `tailscale serve` sur l'hôte
  le joigne ; 8787 est alors ouvert en HTTP au réseau local, à ne jamais rediriger depuis le routeur.
- Les secrets Microsoft devront être chiffrés au repos (clé dérivée d'un secret
  local) avant d'être stockés dans `secrets`.
- Aucun mot de passe ne transite par le chat, un commit ou un log.

## Déploiement

- `deploy/helvyx.service` : service système durci (`ProtectSystem=strict`,
  `ReadWritePaths=/srv/helvyx`).
- `deploy/Caddyfile` : HTTPS public optionnel.
- `deploy/wg0.conf.example` : modèle WireGuard.
- `docs/exploitation/REMOTE-ACCESS.md` : procédure complète, y compris `tailscale serve`
  pour obtenir un HTTPS valide et installer la PWA.

## Décisions

Les choix et leurs raisons sont dans [`DECISIONS.md`](../decisions/DECISIONS.md). En résumé :
Rust + axum pour la robustesse et le coût mémoire, PostgreSQL pour les dates
et la recherche (ADR-018), blobs adressés par hash pour la déduplication, ntfy pour des
notifications multi-appareils sans compte, WireGuard + Tailscale pour l'accès,
et un plan B ICS pour les sources que Microsoft refuse de laisser interroger.

## Dette connue

- PWA en HTML/CSS/JS embarqués; SvelteKit reste une option future, APK Android
  natif non construit.
- Pas de préférence de notification par catégorie.
- Pas d'export Obsidian.
- `resolve_path` et `default_lead_days` sont inutilisés.
- L'API des tâches a un test HTTP de cycle de vie; les autres routes n'ont pas
  encore de tests d'intégration dédiés.
- `secrets` n'est pas encore branché.
- L'ingestion Obsidian passe par `local` : frontmatter et wikilinks non traités.

## Aperçu des documents (#25)

- `GET /api/documents/{id}/view` rend le contenu côté serveur (`documents_view.rs`) :
  Markdown et Word en HTML nettoyé (ammonia), tableurs (xlsx, xls, ods, csv) et
  texte en valeurs brutes que le navigateur écrit avec `textContent`.
- Garde-fous : fichier source ≤ 15 Mo, archive zip annoncée ≤ 50 Mo décompressés
  (vérifiée avant tout parseur), 50 000 cellules au total, 500 lignes et 40
  colonnes par feuille, deux rendus simultanés (sinon 503), délai de 10 s.
- Fichier absent du disque : note dans l’aperçu, 404 sur `/file`.
- `GET /api/documents/{id}/file` diffuse le fichier (pas de lecture complète en
  mémoire), avec `Content-Length` et `Content-Disposition` RFC 5987 (`filename*=`).
- PDF : affiché par le lecteur PDF du navigateur dans un `iframe` (même origine).
  Compromis accepté pour un hub mono-utilisateur qui ne sert que ses propres
  fichiers ; à revoir avant de servir des PDF d’autres personnes.
