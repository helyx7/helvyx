# Décisions

Journal des choix structurants. Format court : contexte, décision,
conséquences. On ajoute une entrée, on ne réécrit pas l'histoire.

## ADR-001 — Backend en Rust avec axum

**Contexte** : le hub tourne 24/7 sur un Pi 4 8 Go et doit rester réactif avec
une base locale, des téléchargements et des flux.

**Décision** : Rust 2024, tokio, axum 0.8, sqlx/SQLite.

**Pourquoi** : empreinte mémoire faible et prévisible, un seul binaire à
déployer, pas de runtime à maintenir, typage fort sur un domaine qui va grossir.

**Rejeté** : Node/Next (deux runtimes, plus de RAM), Python/FastAPI (plus simple
mais plus gourmand et typage plus faible), Go (bon candidat, mais l'écosystème
Rust couvre déjà ICS, argon2, sqlx et l'apprentissage était l'un des buts).

**Conséquence** : compilation plus lente ; cross-compilation ARM à prévoir ou
compilation directe sur le Pi.

## ADR-002 — SQLite en WAL, fichiers adressés par hash

**Contexte** : un utilisateur, des milliers d'éléments, des pièces jointes, des
sauvegardes simples.

**Décision** : une base SQLite (`helvyx.db`) en WAL sur le disque USB, et des
blobs nommés par leur SHA-256 dans `blobs/`.

**Pourquoi** : un seul fichier à sauvegarder, pas de serveur à administrer,
déduplication naturelle des pièces jointes identiques, intégrité vérifiable.

**Conséquence** : pas d'écriture concurrente massive (inutile ici) ; il faut
désactiver la mise en veille du disque et sauvegarder avec `.backup`.

## ADR-003 — Une PWA sans chaîne de build front

**Contexte** : il faut une interface utilisable tout de suite, puis une PWA
installable sur Android et iOS.

**Décision** : `crates/server/src/dashboard.html` fournit le shell HTML ;
`crates/server/assets/dashboard.css` et `dashboard.js` portent l'interface.
Le serveur les embarque avec `include_str!`, avec manifeste, icônes et service
worker. La PWA s'installe comme application autonome; pas d'APK natif pour
l'instant.

**Pourquoi** : zéro dépendance npm ni étape de compilation front à maintenir sur
le Raspberry Pi ; la PWA donne l'installation, le plein écran et le shell hors
ligne.

**Conséquence** : les fichiers front restent simples et servis depuis le même
binaire. SvelteKit ou un wrapper TWA pourront être ajoutés si les limites de la
PWA deviennent concrètes.

## ADR-004 — Sources normalisées derrière un registre

**Contexte** : Outlook, Teams, SharePoint, Moodle et Obsidian n'ont ni le même
format ni le même mode d'authentification. Il faut pouvoir en ajouter sans
toucher au reste.

**Décision** : un fichier par source dans `crates/ingest/src/sources/`, un trait
`SourceFetcher`, une structure `IncomingItem`, un registre `fetcher()` et une
liste `KINDS`.

**Pourquoi** : une source ne connaît ni SQL ni HTTP interne ; le moteur de
dédup, les blobs, les catégories et les notifications sont écrits une fois.

**Conséquence** : ajouter une source = un fichier + quatre lignes de registre +
une commande CLI. Voir `docs/guides/ADDING-A-SOURCE.md`.

## ADR-005 — Catégorisation par règles, pas de modèle

**Contexte** : il faut trier automatiquement sans envoyer de données scolaires
à un service tiers.

**Décision** : chaque catégorie porte une liste de mots-clés (`categories.rules`,
JSON). Premier mot-clé trouvé dans titre + corps + auteur gagne.

**Pourquoi** : explicable, modifiable depuis l'UI, zéro dépendance, zéro fuite.

**Conséquence** : moins fin qu'un classifieur ; on pourra ajouter des règles
prioritaires et des regex plus tard, sans changer le schéma.

## ADR-006 — ntfy pour les notifications

**Contexte** : notifications sur Linux (Arch/Fedora) et Android/iOS, sans
compte obligatoire, avec priorité, heures calmes et action au clic.

**Décision** : ntfy (serveur public ou auto-hébergé) + `notify-send` en local.

**Pourquoi** : une simple requête HTTP, pas de SDK, pas de compte, application
mobile mature, sujet privé difficile à deviner, auto-hébergement possible.

**Rejeté** : Firebase (compte Google, SDK, confidentialité), e-mail (lent,
facilement ignoré), Telegram (compte et bot).

**Conséquence** : le sujet ntfy est un secret ; il doit être long et aléatoire.
Le serveur public voit le contenu des messages si aucun chiffrement de bout en
bout n'est utilisé.

## ADR-007 — WireGuard auto-hébergé + Tailscale

**Contexte** : accès depuis le PC maison, le PC travail et les téléphones, avec
une IPv4 publique disponible mais pas de garantie que le routeur coopère.

**Décision** : WireGuard sur le Pi comme chemin principal (UDP 51820 redirigé,
DDNS), Tailscale installé en parallèle comme filet de sécurité et pour obtenir
un HTTPS valide via `tailscale serve`.

**Pourquoi** : WireGuard est simple, audité, et ne dépend de personne ;
Tailscale règle le NAT, les certificats et l'installation PWA en cinq minutes.

**Conséquence** : deux plans à maintenir, mais aucun point de défaillance unique.
Les deux peuvent tourner simultanément.

## ADR-008 — ICS comme plan B pour Microsoft

**Contexte** : le tenant scolaire peut interdire l'enregistrement d'application
et le consentement admin ; les comptes personnels compliquent Graph.

**Décision** : commencer par les flux ICS (Moodle, calendriers publiés) et les
liens de synchronisation SharePoint ; Graph seulement si le consentement passe.

**Pourquoi** : un flux ICS ne demande aucune permission spéciale et ne casse
pas quand l'admin change les politiques.

**Conséquence** : moins de données (pas de corps de mail), mais un chemin qui
fonctionne dès aujourd'hui.

## ADR-009 — Raspberry Pi 4 8 Go + stockage USB

**Contexte** : budget serré, livraison suisse, consommation, silence.

**Décision** : kit Pi 4 8 Go (case, alim, carte), OS sur microSD, base et
documents sur un disque USB alimenté par hub.

**Pourquoi** : 10–15 W, ARM64 supporté par Debian, 8 Go suffisent pour
compiler et servir, prix inférieur à un mini-PC neuf.

**Conséquence** : pas de SATA natif, donc USB ; la fiabilité dépend de l'alim et
du hub. Un SSD externe est préférable au HDD pour SQLite.

## ADR-010 — Un seul compte, argon2id, sessions hashées

**Contexte** : usage strictement personnel, mais accessible depuis Internet via
le tunnel.

**Décision** : un compte local, mot de passe argon2id, session aléatoire de 32
octets dont seul le SHA-256 est stocké, cookie `HttpOnly` + `SameSite=Lax` +
`Secure` en HTTPS.

**Pourquoi** : surface d'attaque minimale, pas de fournisseur d'identité
externe, révocation immédiate côté serveur.

**Conséquence** : pas de multi-utilisateur, pas de récupération de mot de passe
(la CLI `helvyx user add` recrée un compte).

## ADR-011 — Aucun mot de passe dans le chat

**Contexte** : l'assistant doit aider à connecter des comptes Microsoft et
Moodle.

**Décision** : device-code flow Microsoft, tokens Moodle fournis par
l'utilisateur, credentials GitHub via `gh auth login`. L'agent ne demande et ne
stocke jamais un mot de passe.

**Conséquence** : quelques allers-retours manuels, mais aucun secret dans
l'historique de conversation ni dans un commit.

## ADR-012 — Dédup par hash de contenu

**Contexte** : les sources réémettent les mêmes éléments à chaque synchro.

**Décision** : identité = `(source_id, external_id)` ; mise à jour seulement si
le hash de (titre, résumé, corps, dates) change.

**Pourquoi** : évite les notifications en double et les écritures inutiles sur
le disque.

**Conséquence** : un changement de catégorie manuel n'est pas écrasé par un
sync (la catégorie n'entre pas dans le hash) ; un champ non hashé qui change ne
provoque pas de mise à jour — à garder en tête quand on ajoute un champ.

## ADR-013 — Bibliothèque iCalendar : icalendar avec `recurrence`

**Contexte** : le parseur maison `crates/core/src/ics.rs` saute `RECURRENCE-ID`
(occurrences déplacées), ignore `EXDATE` (occurrences supprimées) et ignore
`DURATION`. Les fuseaux Windows (`W. Europe Standard Time`) sont convertis depuis
la table CLDR (commit « fix(ics): understand Windows time-zone names from Outlook »),
avec ou sans guillemets, en casse différente ou avec espaces ; un créneau tombant
dans un trou de changement d'heure est décalé d'une heure au lieu d'être perdu.
Issue #36.

**Comparatif** (vérifié le 2026-12-10) :

| | icalendar 0.17.17 | ical 0.11.0 | rrule 0.14.0 |
|---|---|---|---|
| Rôle | parse et écrit ; option `recurrence` | parseur générique iCal/vCard | RRULE et `RRuleSet` (RDATE, EXDATE) |
| Licence | MIT/Apache-2.0 | non-standard (non-SPDX) sur crates.io, dépôt GitHub Apache-2.0 | MIT OR Apache-2.0 |
| Dernière version | 2026-10-26 | 2024-03-13 | 2025-04-20 |
| Dépôt | push 2026-12-02, 13 issues | **archivé**, dernier push 2024-08-17 | push 2025-04-20, 36 issues |
| MSRV | 1.88 | non déclarée (à vérifier) | 1.74 |
| Dépendances (hors crate) | 13 ; 35 avec `recurrence` | 9 | 24 |
| RECURRENCE-ID | propriété lue ; overrides non fusionnés | brut, non interprété | non (pas un parseur) |
| EXDATE / RDATE | oui avec `recurrence` | non interprétés | oui (`RRuleSet`) |
| TZID | noms IANA seulement | nom conservé | noms IANA seulement |
| Noms Windows | non | non | non |
| VTIMEZONE | non | parsé, règles non converties (à vérifier) | non |
| DURATION | type reconnu ; accès à l'événement à vérifier | à vérifier | sans objet |

**Décision** : icalendar 0.17.17 avec la feature `recurrence` (rrule inclus)
pour le parsing, `RDATE`/`EXDATE` et l'expansion des séries.

**Pourquoi** : ical est archivé et n'interprète aucune récurrence. rrule seul
n'est pas un parseur iCal : on garderait notre parseur, qui est le problème de
départ.

**Rejeté** : ical (archivé), rrule seul (pas de parseur).

**Conséquence** : 35 dépendances au lieu de 24 (rrule seul). À écrire nous-mêmes
quel que soit le choix : fusion des overrides, masquage de l'occurrence remplacée.
La table Windows → IANA (CLDR `windowsZones.xml` : `W. Europe Standard Time` →
`Europe/Berlin`) est déjà faite, voir étape 2. `recurrence.rs` des tâches n'est pas touché.

**Plan de migration (abandonné, voir la mise à jour du 2026-12-10 ci-dessous)** :

1. Tests d'abord : export Outlook anonymisé (`crates/core/tests/fixtures/outlook-serie.ics`,
   sans adresse ni jeton). Les tests attendus échouent sur le code actuel.
2. **Fait** : table Windows → IANA depuis CLDR (142 noms, territoire 001) et tests
   de conversion, de normalisation du nom et de trou de changement d'heure.
3. `ics::parse` sur icalendar, même signature, sortie `IcsEvent` ; ajouter
   `exdates`. Garder les tests actuels.
4. Migration SQL append-only : EXDATE stockés. Une occurrence remplacée devient
   un événement avec `original_start`, qui masque l'occurrence d'origine.
5. `events::expand` applique EXDATE et masquages. Retirer `recurrence_id.is_none()`
   et le `shortcut:` de `crates/ingest/src/sources/ics.rs`.
6. Supprimer le parseur maison ; vérifier `cargo tree` et la MSRV (icalendar 1.88,
   Helvyx 1.89).

**À vérifier** : MSRV d'ical, numéros RFC 5545 pour
EXDATE, RDATE et VTIMEZONE, accès à DURATION dans icalendar.

**Sources** : crates.io API
(https://crates.io/api/v1/crates/icalendar, …/ical, …/rrule) ; dépôts
https://github.com/hoodie/icalendar, https://github.com/Peltoche/ical-rs,
https://github.com/fmeringdal/rust-rrule ; RFC 5545
https://datatracker.ietf.org/doc/html/rfc5545 ; CLDR windowsZones.xml
https://raw.githubusercontent.com/unicode-org/cldr/main/common/supplemental/windowsZones.xml.
Dépendances mesurées avec `cargo tree` dans un projet jetable, sans build.

**Mise à jour (2026-12-10, #36)** : le parseur maison reste (pas d'icalendar pour
l'instant). Les overrides `RECURRENCE-ID` sont fusionnés dans `ics::parse` :
l'occurrence d'origine (instant du `RECURRENCE-ID`) est ajoutée aux EXDATE du
maître ; un override déplacé devient un événement propre, d'UID
`<UID>#<instant d'origine UTC>`, donc stable d'une synchro à l'autre et gardé par
le retrait des événements disparus ; un override annulé supprime seulement
l'occurrence ; un override sans maître dans le flux reste un événement ordinaire.
Le `shortcut:` de `sources/ics.rs` est retiré.

**Statut (2026-12-10, ADR-013 révisé)** : **on garde notre parseur ; les tests sont la
spécification.** La migration vers icalendar est abandonnée (étapes 3 à 6 ci-dessus
non faites).

Raisons, vérifiées en lisant le source icalendar 0.17.17 :

- `read_calendar` rend `Err` pour tout le document à la moindre erreur de structure
  (END:VEVENT manquant, ligne mal formée) : un VEVENT illisible ferait échouer tout le
  flux, alors que notre parseur isole chaque bloc (`rejected_uids`, aucun effacement).
- Il ne lit que `DTEND` : pas de `DURATION`. Pas de fuseaux Windows (`W. Europe…`),
  pas de fusion `RECURRENCE-ID`, pas de `SEQUENCE`, pas de suffixe d'UID.
- Environ 25 tests de notre parseur fixent ces comportements ; une migration les mettrait
  en danger (folding, échappements, identité des UID donc clés de synchro).

Le crate reste une option future pour l'expansion RRULE seulement (`recurrence`), si nos
cas limites le justifient. Aucune dépendance n'est ajoutée.


## ADR-014 — Licence AGPL-3.0-or-later, nom et logo réservés

**Date :** 2026-12-14. **Décision :** passer de MIT à AGPL-3.0-or-later ; le nom Helvyx et
le logo sont réservés (`TRADEMARKS.md`).
**Pourquoi :** Helvyx est un service web ; l'AGPL oblige quiconque le modifie et l'héberge
pour d'autres à publier ses changements. Seul auteur du code : le relicenciement est possible.
**Écarté :** MIT (permet une reprise fermée), GPL-3.0 (ne couvre pas l'usage en réseau).

## ADR-015 — Renommage Helix → Helvyx et versions à quatre chiffres

**Date :** 2026-12-14. **Décision :** le projet s'appelle Helvyx partout (crates `helvyx-*`,
binaire `helvyx`, variables `HELVYX_*`, cookie `helvyx_session`, cache `helvyx-shell-v1`,
unités `helvyx*.service`, chemins `/srv/helvyx`, `/etc/helvyx`, `/var/lib/helvyx-*`, comptes
`helvyx` et `helvyx-build`, dépôt `helyx7/helvyx`). Aucune compatibilité avec l'ancien nom :
la migration serveur renomme les fichiers. La version affichée vient du fichier `VERSION`
(quatre chiffres, voir `docs/guides/VERSIONS.md`) ; `Cargo.toml` reste en `0.0.1`.
**Pourquoi :** décision du propriétaire du projet.

## ADR-016 — Échéance : la source garde la date tant que l'utilisateur ne la change pas

**Date :** 2026-12-20. **Issue :** [#81](https://github.com/helyx7/helvyx/issues/81).
**Contexte :** un enseignant change la date d'un devoir après une action dans Helvyx. Avant,
un seul drapeau (`managed_by_source`) décidait pour toute la tâche : mettre une priorité ou
garder en retard bloquait aussi la date, sans rien dire.
**Décision :** propriété par champ.
- L'échéance appartient à la source tant que l'utilisateur ne l'a pas changée. Nouvelle colonne
  `tasks.source_due_at` (migration 0023) : la dernière date de la source. `due_at` égal à
  `source_due_at` (même instant, pas même texte : `…Z` et `…+00:00` coexistent) veut dire
  « jamais changée ».
- Seul un changement d'échéance (`reschedule`, `PATCH` de la date, « Clore la journée ») donne la
  date à l'utilisateur. Titre, priorité, catégorie, étiquettes, « Me rappeler » et « Garder en
  retard » ne la bloquent pas.
- Une prolongation sur une tâche `late` la remet `open` (`TaskAction::SourceDueChange`).
- Une date de l'utilisateur est gardée ; les deux dates sont conservées et l'élément revient dans
  la Boîte de réception, pour que le changement ignoré soit visible.
- Titre, catégorie et étiquettes gardent l'ancienne règle (`managed_by_source = true` et `open`).
**Écarté :** la source gagne toujours (écraserait un choix explicite) ; demander à chaque fois
(bruit pour le cas courant, où l'utilisateur n'a pas touché la date) ; garder un drapeau unique.
**Tests :** un par situation, dans `crates/ingest/src/lib.rs` (tableau dans
[`docs/domain/tasks.md`](../domain/tasks.md#tâche-qui-suit-sa-source)).

## ADR-017 — Mot de passe CalDAV/WebDAV : un fichier privé par source

**Contexte** : le mot de passe était dans `sources.config`, donc en clair dans la base et dans
chacune de ses copies.

**Décision** : `<data_dir>/source-secrets/<id>` (dossier 700, fichier 600), écrit par le hub. Au
démarrage, les anciens mots de passe sortent de la base, qui est réécrite (`VACUUM`).

**Rejeté** : la table `secrets` chiffrée. La clé serait sur le même disque et lisible par le même
compte : une dépendance de plus, sans protection de plus. `/srv/helvyx/secrets` : à root, le hub ne
peut pas y écrire.

**Conséquence** : `backup.sh` copie ce dossier (archive en 600), et la copie hors site le chiffre.
Les sauvegardes faites avant cette version contiennent encore l'ancien mot de passe jusqu'à leur
rotation.

## ADR-018 — PostgreSQL à la place de SQLite

**Date :** 2026-12-22. **Issue :** [#91](https://github.com/helyx7/helvyx/issues/91). Remplace la
recommandation « rester sur SQLite » de [`DATABASE-CHOICE.md`](DATABASE-CHOICE.md) (#60).
**Statut :** sur la branche `agent/postgres` seulement. La fusion et le déploiement sont une décision
séparée du propriétaire.

**Contexte** : les dates sont le cœur de Helvyx, et SQLite n'a pas de type date. Elles sont en texte,
sous deux formes (`…Z` et `…+00:00`), et chaque comparaison passe par `julianday()`.

**Décision** : PostgreSQL 16 ou plus récent est la seule base du hub. Pas de double moteur ni de
`sqlx::Any` : deux dialectes, c'est deux fois les tests. Le pilote SQLite ne sert plus qu'à la
commande qui copie une ancienne base.

**Modèle de dates**
- Un instant est un `timestamptz`, en UTC. La session est toujours en UTC.
- Une ligne « journée entière » a aussi sa date civile, en `date` : `tasks.due_date`,
  `events.start_date`, `events.end_date` (fin exclue, comme iCalendar). `NULL` pour une ligne avec heure.
  La date est la vérité ; l'instant (`due_at`, `start_at`) en est déduit et sert à trier et comparer.
- Un déclencheur remplit la date à chaque écriture : aucune requête ne peut l'oublier.
- Le fuseau de l'utilisateur reste `calendar.timezone` de `config.toml`. Le hub le copie au démarrage
  dans la table `user_time_zone` pour le déclencheur. S'il a changé, les instants des journées
  entières sont recalculés : le 24 décembre reste le 24 décembre. Les instants avec heure ne bougent pas.
- La répétition (RRULE, « tous les lundis ») reste calculée en Rust, dans le fuseau de la série
  (`events.rrule_tz`, migration `0013`, #142), sinon dans celui de l'utilisateur.
- En Rust, une colonne `timestamptz` se lit dans `helvyx_core::stamp::Stamp`, qui donne toujours la
  forme `…Z`. L'API garde des dates en texte RFC 3339.

**Autres choix**
- Migrations dans `crates/core/migrations-pg/`, à partir d'un schéma de départ égal à SQLite 0023.
  `crates/core/migrations/` ne change plus : la copie s'en sert pour reconnaître une ancienne base.
- Recherche : `tsvector` + index GIN. Chaque mot est indexé deux fois, sans accent : tel quel (début de
  mot, pendant la frappe) et avec la racine française (« devoirs » trouve « devoir »). Même règle pour les
  éléments et les notes : tous les mots doivent être présents, dans n'importe quel ordre.
- Les listes JSON (`labels`, `tags`, `config`) restent en `text` : l'API les renvoie telles quelles, et une
  valeur abîmée ne doit pas bloquer une lecture (fonctions SQL `json_list` et `json_field`).
- Les drapeaux 0/1 exposés par l'API restent des entiers ; les colonnes sont des booléens depuis la migration 0018.
- PostgreSQL refuse le caractère NUL dans un texte : il est retiré de ce qui vient d'une source.
- L'adresse de la base contient un mot de passe : c'est un secret (`HELVYX_DATABASE_URL`, ou
  `secrets/database.env`), jamais écrit dans `config.toml` par le hub ni affiché.

**Pour quelqu'un déjà sur SQLite**
1. Mettre à jour vers la dernière version SQLite et la démarrer une fois (schéma 0023), puis l'arrêter.
2. Créer une base PostgreSQL vide et donner son adresse au hub.
3. `helvyx db import-sqlite <helvyx.db>` : essai à blanc, compte les lignes et n'écrit rien. Puis la même
   commande avec `--apply` : une seule transaction, comparaison table par table, tout ou rien.
4. Démarrer. Le fichier SQLite est seulement lu : le garder 30 jours. Revenir en arrière, c'est
   réinstaller la version SQLite sur ce fichier (ce qui a été saisi depuis est perdu).

Sans adresse de base, ou avec une base vide à côté d'un `helvyx.db` existant, le hub refuse de démarrer et
explique ces étapes : il ne repart jamais de zéro en silence.

**Conséquences** : un service de plus à installer, sauvegarder (`pg_dump`) et mettre à jour ; les tests
demandent un PostgreSQL jetable ; restaurer n'est plus copier un fichier.

**Écarté** : garder les deux moteurs ; rester sur SQLite avec les dates en entiers (règle le tri, pas les
fuseaux ni les dates civiles) ; `start_at` à `NULL` pour une journée entière (chaque tri et chaque
comparaison aurait deux cas).

## ADR-019 — Tailwind CSS pour les styles, fichier compilé dans Git

**Date :** 2026-12-22. **État :** acceptée pour les nouveaux blocs seulement.

**Contexte** : `dashboard.css` faisait 1 939 lignes. Le style d'un bloc y était écrit à plusieurs endroits (règle
partagée, règle Almanach, règle téléphone), et il fallait les lire tous pour changer une marge. L'ADR-003 excluait
toute étape de build.

**Décision** :
- Les sources sont dans `crates/server/assets/css/`. `scripts/css.sh` écrit `crates/server/assets/dashboard.css`, qui
  est dans Git : `cargo build` n'a besoin ni de Node, ni du réseau, et le serveur ne change pas.
- Tailwind 4.3.5, programme autonome, fixé par version et SHA-256. Pas de `devDependency` : un seul fichier à vérifier,
  pas de `node_modules` ni de fichier de verrouillage, et le projet reste sans dépendance npm.
- Les couleurs restent des variables d'`almanach.css`. Le thème Tailwind leur donne seulement un nom ; ses propres
  couleurs et tailles ne sont pas chargées.
- Pas de « preflight » : la remise à zéro existante reste seule.
- L'ancien CSS est dans la couche `almanach`, avant `utilities` : une classe utilitaire gagne,
  sauf contre une règle `!important` de l'ancien CSS.

- Tailwind sert aux nouveaux blocs. Les anciens écrans restent comme ils sont : le propriétaire du projet l'a décidé après
  le pilote sur Aujourd'hui, qui reste en place.

**Bilan du pilote** : aucun gain de taille. Le CSS passe de 214 667 à 185 760 octets, mais l'ancien fichier seulement
minifié en fait 185 953. Le style d'un bloc se lit à un seul endroit, au prix de longues listes de classes et d'une étape
de plus. Ce n'est pas assez pour convertir le reste.

**Rejeté** : le préfixe `tw:` (aucun nom ne se croise aujourd'hui) ; `@apply` partout (le même CSS, écrit autrement).

**Conséquence** : une étape de plus pour qui change un style, et `bash scripts/css.sh --check` pour voir un oubli. Les
composants partagés restent des classes. Cette décision remplace « sans étape de compilation front » de l'ADR-003 pour
le CSS seulement ; le JavaScript reste sans build.

## ADR-020 — Identité des sources, des éléments et des événements

**Date :** 2026-12-23. **État :** acceptée.

**Contexte** : `events.uid` est unique dans toute la base, et l'import ne regardait pas à qui était la ligne. Deux sources
qui avaient le même événement s'écrasaient à chaque synchro, et un événement créé à la main pouvait être remplacé.

**Décision** :

| Objet | Clé |
|---|---|
| Source | l'identifiant de la ligne ; l'adresse peut changer (« Remplacer le lien ») |
| Élément | `(source_id, external_id)` |
| Événement | `uid`, propriété d'un seul élément : la première source le garde |
| Occurrence déplacée | `<UID>#<instant>` |
| Tâche d'une note | chemin de la note et clé de la ligne, suivies par `follow_vault` |
| Même événement dans deux agendas | même début et même titre sans accents : un indice, jamais une fusion ni une suppression |

- Un événement sans élément est manuel : aucune source ne l'écrase.
- Quand la source propriétaire est désactivée, une autre source active reprend l'événement.
- Quand le propriétaire part, est désactivé ou ne liste plus l'événement, les autres sources qui l'ont perdent leurs `ETag` et
  `Last-Modified`. Leur prochaine lecture est complète, et l'événement revient.
- Une heure locale devient un instant **en Rust seulement** (`recurrence::to_utc`). Quand une heure existe deux fois, Rust
  prend la première et PostgreSQL la seconde.

**Rejeté** : un `uid` unique par source. Chaque événement partagé serait affiché deux fois, et l'agenda exporté aurait
deux fois le même UID.

**Conséquence** : le titre affiché est celui de la première source ajoutée, même si l'autre est plus récente.

## ADR-021 — Recherche classée par pertinence

**Date :** 2026-12-23. **État :** acceptée. Complète la partie « Recherche » de l'ADR-018.

**Contexte** : la recherche triait par date. Un mot présent dans presque toutes les notes prenait 2,8 s sur 2 000 notes :
PostgreSQL recalculait le vecteur de chaque texte au lieu d'utiliser l'index.

**Décision** (migration 0006) :

- `notes`, `tasks` et `documents` ont une colonne `search`, un `tsvector` calculé et stocké par PostgreSQL. Un mot du titre
  pèse plus qu'une étiquette, et une étiquette plus que le texte.
- Sans tri demandé, une recherche est triée par `ts_rank`. Un `sort` donné dans la requête gagne. Les notes épinglées restent
  en tête.
- Tâches et documents : le texte est aussi cherché tel quel, même au milieu d'un mot. Ces résultats viennent en dernier. Avec
  un signe (« 100% », « doc-12 »), seule cette recherche exacte s'applique, dans
  l'ordre habituel. Un accent écrit à part (`e` + U+0301) n'est pas un signe : `unaccent` l'enlève du texte et de la requête.
- Une requête écrit `@@ (SELECT search_query($1))`. Sans la sous-requête, la fonction est recalculée à chaque ligne et l'index
  peut être ignoré.

**Rejeté** :

- `ts_rank_cd` : il additionne les répétitions. Une note qui répète un mot 60 fois passait devant celle qui le porte en titre,
  et le calcul était 3 à 25 fois plus lent.
- Une colonne `search` dans `items` : les listes lisent `SELECT *` et transporteraient le vecteur. Les éléments gardent leur
  index de 0001 et leur tri par date.
- Une colonne virtuelle : PostgreSQL 18 seulement, et recalculée à chaque lecture.

**Conséquence** : la migration réécrit trois tables (5 à 8 s pour 2 000 notes, 6 000 tâches et 5 000 documents). Si les règles de
`unaccent` ou la configuration de recherche changent, les vecteurs stockés doivent être recalculés.

*Mise à jour (migration `0010`) :* `items` et `events` ont désormais eux aussi une colonne `search` stockée (et `tasks.search` inclut les étiquettes) ; toutes les lectures d'`items` passent par `ITEM_COLUMNS`.

## ADR-022 — Stored event span

**Date:** 2026-12-23. **Status:** accepted.

**Context**: the agenda looked for the events of a period with `event_span(start_at, end_at)`, computed by an expression index
and again for each row checked.

**Decision** (migration 0007): `events.span` is a `tstzrange` that PostgreSQL computes and stores, with a GiST index. Range
queries write `span && tstzrange(…)`. Rust reads events by column name, never with `*`, so `span` stays in the database.

**Rejected**:

- An `EXCLUDE` constraint: overlapping events are valid, the agenda only marks them.
- Marking overlaps in SQL: the occurrences of a series are not rows. `mark_conflicts` stays in Rust.

**Consequence**: the migration rewrites `events` once.

## ADR-023 — History of the notes in PostgreSQL

**Date:** 2026-12-28. **Status:** accepted.

**Context**: a note saves itself while it is written, and its old text was lost at once. A deleted note was lost too: notes
were the only text written in Helvyx without a way back (#181).

**Decision** (migration 0015): one table, `note_versions`, filled by triggers on `notes`. An edit keeps the text it replaces, at
most once per note every 10 minutes; a deletion always keeps the last text. The rules and the limits are in
[trash.md](../domain/trash.md#historique-des-notes).

- The triggers see every write, also one that does not come from the API. There are two, with one shared function, because the
  edit trigger has a condition that compares the old and the new text, and a deletion has no new text.
- `note_id` has no foreign key, because the versions outlive the note. `GET /api/notes/deleted` lists the versions
  whose note is gone.
- A restore and a deletion for ever take an advisory lock on the note's id: a deleted note has no row to lock.

**Rejected**:

- A `trashed_at` column on `notes`: every query that reads notes would have to leave the deleted ones out, and an edit would
  still lose the old text.
- One version per save: the page saves 0.8 s after each pause, so the limit on versions per note would cover a few minutes.
- The same for tasks and events: their deletion already goes through the trash.

**Consequence**: private text stays in the database after it is removed from a note, until the
[limits](../domain/trash.md#historique-des-notes) apply, and in the backups made
meanwhile. Deleting the history of a note removes it from the database at once, not from the backups.

## ADR-024 — Search in French and English

**Date:** 2026-12-28. **Status:** accepted. Completes ADR-021.

**Context**: words were reduced with the French rules only. "company" did not find "companies", and "the" had to be in the
text (#163). The hub does not know the language of a text, and one text can have both.

**Decision** (migration 0017): both languages are always on, without a setting. **When they disagree, the French meaning
wins.**

- Each word is indexed as written and with its French stem, as before. A word in plain letters that ends in `-y`, `-ies`,
  `-ed` or `-ing` also gets its English stem. The French stem already joins the other plurals.
- An English stem is stored after the mark `ǂ`, so the French stem of a question never matches it. Without the mark, "petit"
  finds "petting", "fille" finds "filling" and "événements" finds "evenly": about 4,500 frequent French words gained such a
  result. The mark protects French searches only: a question in `-ing` or `-ed` also looks for its English stem without the
  mark, because "running" must find "run".
- `not_english()` lists the words that get no English stem: frequent French words that have another meaning in English
  ("planning", "camping", "parking", "pied", "tire", "file"), French nouns whose English stem is another French word
  ("training" and "train", "dressing" and "dresser", "footing" and "foot"), and "evening" and "during", which are no verb forms.
- Small words of both languages do not filter, unless the question has nothing else. "son", "ton", "pour" and "par" are small,
  as before; "an", "as", "but" and "or", which are nouns in French, still filter. "These" also filters: it is "thèse" typed
  without its accent. The English list has the articles, demonstratives, possessives and common prepositions, "and", "is",
  "be", "it" and "you". Other words, such as "not" or "are", filter.
- The limits do not change: 1,000 characters of the title, 4,000 of the tags, 145,000 of the text. A note accepts 200,000
  characters: a word that is only after the first 145,000 is not found.
- The rules name their letters, so they do not depend on the locale of the database.

**Rejected**:

- An English stem for every word, in the same space as the French ones: a French search gains thousands of wrong results.
- "Small in one language is small in both": "but du jeu" would find every "jeu".

**Checked** on the 50,132 forms, with and without accents, of the frequent French words of Lexique 3.83, against these words
and 25,000 frequent English ones: no result is lost. 117 forms gain one, and it is the same word or the same family in both
languages ("jury" and "juries", "colonies" and "colony"). Rarer French words were not checked.

**Known limits**:

- English verbs in `-e` whose stem loses the `e` are joined in one direction only or not at all. "managing" finds "manage",
  but "manage" does not find "managing". Neither "organizing" nor "organize" finds the other, and the same is true for many
  verbs in `-ate` and `-ize`: the English stem cuts more than the ending ("organ"). Short verbs work ("write", "writing").
- An English question in `-ing` or `-ed` can find a French word with the same stem: "filling" finds "fille", "paying" finds "pays", "organizing"
  finds "organe", "running" finds "rune". Of the 3,316 frequent English words
  with these endings, 1,255 find at least one French word in this way,
  often of the same family. The French words themselves do not find the English ones.
- "tests" does not find "testing"; "test" does.
- The words of `not_english()` lose their English forms: "building" does not find "build", nor "party" "parties".
- "Thé" typed without its accent is the English small word: "the vert" also finds a text with only "vert".
- "an exam" finds only the texts that also have a word starting with "an". Same for "as", "but" and "or".

**Consequence**: the migration rewrites `notes`, `tasks`, `documents`, `events` and `items` once, so the first start is longer:
55 s for 20,000 items and 3,000 notes on a busy development machine. The search columns and their indexes grow by about 5 %.

## ADR-025 — Text of PDF files read by pdftotext, in its own process

**Date:** 2026-12-28. **Status:** accepted. Last step of #128.

**Context**: the search found Word files, spreadsheets and text files by their content, but PDF files by their title only. A
PDF comes from outside and its format is large: a reader can crash, run for ever or fill the memory. The release build aborts
on a panic, so a reader inside the server could stop it.

**Decision**: `pdftotext` of poppler reads the file as a separate process, once for each sync, after its last source. The
timer, the page, the sync of one source and the CLI share this step (`sync_sources_locked`), so 50 files is the limit of the
whole sync.

- A shell sets the limits, then becomes `pdftotext`: 512 MiB of memory, 10 s of processor, no file written, no core dump. If
  a limit cannot be set, nothing is read. Helvyx adds 15 s of real time, 300 pages and 1.6 MB of answer, then kills the whole
  process group. A crash is only an exit code.
- The process gets the file on its standard input, never its name. Its environment has only `PATH` and `LC_ALL`, so no
  database address and no token. Its working folder is empty, private and removed afterwards.
- `items.raw` remembers the SHA-256 of the content and the version of the reader. The hash, the dates and the status of the
  item stay, so there is no new version and no notification. No migration.
- A reading that is too slow or killed by the system may be the fault of a busy computer. It is tried three times in all, after
  the other files, then it is final. The count is in `items.raw` too, so a new content starts at zero. Any other failure is
  final at once.

**Compared**, on invented files (December 2026):

| | pdftotext 26.12 | pdf-extract 0.12.1 (Rust) |
|---|---|---|
| Two columns drawn line by line | one after the other | mixed |
| Word cut at the end of a line | joined | stays cut, not found |
| File with a broken index (xref) | read | refused |
| 20 pages | 0.03 s, 18 MB | 0.03 s, 14 MB |
| 680 MB of text in a 2 MB file | stopped by the memory limit | stopped by the memory limit |
| A form that draws itself | read | stack overflow, abort |
| Licence | GPL, a separate program | MIT |
| Cost | a package, about 45 MB on Debian 13 | 2 MB test program, 78 crates, no C code |

**Rejected**: `pdf-extract`, for the quality of its text; it would need a process of its own too. `pdf_oxide`: its build did
not end in 10 minutes, so its text was not measured.

**Known limits**:

- Poppler is written in C++. The limits stop a crash, a loop and a large use of memory, not a security hole: code run through
  one would have the rights of the Helvyx user, its data folder and the network included. There is no sandbox of its own.
  Security updates come from the distribution, so the system must be kept up to date.
- The system service (`deploy/helvyx.service`) already restricts all that Helvyx starts: `NoNewPrivileges`,
  `ProtectSystem=strict` with only `/srv/helvyx` writable, `ProtectHome=read-only`, `PrivateTmp`, `RestrictNamespaces`,
  `MemoryDenyWriteExecute` and `RestrictAddressFamilies`. In Docker, it is the container and its user 10001. The user service
  (`deploy/helvyx-user.service`) has none of this.
- A scan has no text: there is no text recognition in pictures.
- The limits need Linux.

## ADR-026 — sqlx 0.9 and SQL text built at run time

**Date:** 2026-12-29. **Status:** accepted.

**Context** (#166): two advisories stayed in `Cargo.lock` through sqlx 0.8.6, `rsa` (RUSTSEC-2023-0071) and
`libsqlite3-sys` (RUSTSEC-2026-0459). Neither crate is compiled in Helvyx. sqlx 0.8 allowed no fixed version.

**Decision**: sqlx 0.9.1, with `libsqlite3-sys` 0.40.0 chosen in the lock file, because the range of sqlx also accepts the
old one. Rust 1.94 is the minimum, as sqlx 0.9 asks. `cargo audit` runs without an ignore list.

sqlx 0.9 takes only fixed text or `AssertSqlSafe(...)`. The rules here:

- A fixed text comes first, when it repeats no SQL.
- `AssertSqlSafe` is written at the call, never hidden in a helper, so a review finds every one with a search.
- Its text holds only constants of the code and choices from a fixed list. What a user types or sets goes in `bind`, numbers
  too. One exception: the two delays of the task list (`RecentWindows` in `tasks.rs`) are `i64` in a text for
  `QueryBuilder`, which asks for no `AssertSqlSafe`. A review searches for `format!` beside `QueryBuilder` as well.

**Consequence**: `rust-toolchain.toml` names the version of Rust instead of `stable`. A server that builds Helvyx with rustup
fetches it by itself at the next update (tried with rustup 1.29; only 1.28.0 does not). Without rustup, Rust must be 1.94 or
later.

## ADR-027 — Only tasks get a module of rules, not events or reminders

**Date:** 2026-12-29. **Status:** accepted.

**Context** (#84): the rules of a task action were mixed with SQL in an HTTP handler. They now live in
`crates/core/src/task.rs`, which needs neither axum nor sqlx, and the SQL in `crates/server/src/tasks.rs`. Do events and
reminders follow the same path?

**Measured**, before and after:

| | Before | After |
|---|---|---|
| Lines of the task action handler | 137 | 20 |
| Files to open for the rule of an action | 2 (`task.rs`, `lib.rs`), 3 for `complete` | 1 (`task.rs`) |
| Files to open for the rule and what it saves | 2, 3 for `complete` | 2 (`task.rs`, `tasks.rs`) |

What becomes of the pushes of the task is one more file, `crates/ingest/src/reminders.rs`, before and after.

**Decision**: no. Events and reminders stay where they are.

- **Events** have no status that goes from one value to another, only independent marks (`hidden`, `archived`,
  `trashed_at`, `decided_at`). A decision on a past event is two files to open: `crates/core/src/trash.rs` says which events
  wait (`PAST_EVENT_FILTER`) and archives them after some days, `crates/server/src/events.rs` saves the choice of the user.
  Each rule is still written once. The hard part, the dates of a series, is already without SQL in
  `crates/core/src/recurrence.rs`. A module would only move conditions that are SQL.
- **Reminders** are decided in `crates/ingest/src/reminders.rs`. When one may go out is already said by functions without
  SQL (`reminder_windows`, `reminder_due`). The rest is about rows changed by two programs at once: the rule is the SQL
  statement, and to separate them would hide it. They are not one file: `crates/ingest/src/lib.rs` calls the same
  function to drop waiting pushes, and `crates/core/src/trash.rs` has a statement of its own, as `core` cannot call
  `ingest`.

**Look again** when one rule of an event is written in two files, or when events get a real status.

## ADR-028 — Tags and labels stay text, not jsonb

**Date:** 2026-12-29. **Status:** accepted.

**Measured** (#165) on 20,000 tasks and 3,000 notes, median of 20 runs on a busy machine: a rare label on tasks takes 292 ms
as text, 168 ms when `json_list` parses twice instead of four times, 45 ms as `jsonb`, 5 ms with a GIN index on either type. The sync shows no gain.

**Decision**: no conversion. It would change about 30 lines of Rust and remove none, and `jsonb` writes `["a", "b"]` with a
space: the lists sent by the API and every note `version` would change. Migration 0020 makes `json_list` parse twice instead of four times, and the
database now refuses a damaged list in `events.labels` and `items.labels` too.

**Look again** when a label filter is slow on a real database. Try a GIN index on the text first: it needs no conversion.

## ADR-029 — Text with a sign searched through trigram indexes

**Date:** 2026-12-29. **Status:** accepted. Completes ADR-021.

**Context**: a search for « doc-32 » looks for the words and also for the text as written, anywhere in a title, a text or a
label. The words have an index, but most of the texts had none. One such column in an `OR` is enough: PostgreSQL then reads
the whole table and folds (`unaccent`, `lower`) every text of it.

**Decision** (migration 0021): each text searched as written has a trigram index on the same expression as the query, with
`pg_trgm`, as the titles already had. The queries, the results and their order do not change.

- Labels and tags are JSON. `fold_list(labels)` gives their folded elements as one text, for the index only. The query
  still checks the elements one by one, so a question never matches across two labels.
- `pg_trgm` stays optional: without it, the same results come from a read of the whole table.
- A new column searched as written needs its index too. A test reads the plan of tasks, notes, events and documents, not of
  the inbox.

**Rejected**: looking for the words first and checking the text as written after. The search also finds « oc-3 » inside
« doc-32 », and texts where folding makes the sign (« ½ » is « 1/2 »): these results would be lost.

**Measured** with 20,000 tasks, events and items and 3,000 notes, median of 20 runs of `GET /api/search`: « doc-32 » goes from
2,188 to 152 ms, « INF-204 » from 2,201 to 47 ms, « b204.pdf » from 2,140 to 18 ms and « l'examen » from 2,223 to 284 ms. The
indexes take 38 MB for 383 MB of data, and the migration takes 7 to 9 s.

**Known limits**:

- A text without two letters or digits together (« C++ », « R&D ») gives no useful trigram: it still reads the whole table, in about
  the same time as before (1,685 and 1,790 ms). A condition that finds no row keeps PostgreSQL from choosing the index then.
- Writing costs more: archiving 8,000 inbox items in one statement takes 3.2 s, and 9,000 took 0.5 s without the three indexes
  of `items`; 1,000 new items take 0.9 s instead of 0.6 s. So one pass archives at most 5,000.
- « l'examen » costs more than « examen » when thousands of texts have the word: each one is folded for its rank.
