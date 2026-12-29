# Synchronisation

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Le déroulé technique est dans
[ARCHITECTURE.md](../comprendre/ARCHITECTURE.md#flux-de-synchronisation), la recette d'une source
dans [ADDING-A-SOURCE.md](../guides/ADDING-A-SOURCE.md). Code : `crates/ingest/src/`.

## Identité et mise à jour

- `(source_id, external_id)` identifie un élément ; `content_hash` (titre, résumé, corps, échéance,
  début, case cochée, et `raw` sauf pour un événement) décide s'il a changé. Relire un flux identique doit donner
  `inchangés=N`, pas `mis à jour=N`.
- Un élément avec une échéance, autre qu'un événement, crée une tâche, une seule fois.
  Les notes d'un dossier local en donnent, comme les tickets et demandes GitHub ou GitLab datés
  (date propre, sinon celle du jalon). Un flux ICS (Moodle, Outlook) ne crée que des événements.
- Ce que la synchro peut réécrire : [tasks.md](tasks.md#tâche-qui-suit-sa-source) pour les tâches,
  [events.md](events.md#manuel-ou-synchronisé) pour les événements.

## Ce qui disparaît de la source

Seul un flux ICS lu en entier peut retirer des événements, et seulement des événements à venir.
Une réponse CalDAV lue en entier le peut aussi, avec les mêmes protections. Si le serveur CalDAV
n'a pas pu donner une entrée (erreur 404 ou 500), rien n'est retiré.
Helvyx garde ceux qui sont à la corbeille, archivés, masqués, annotés, ou liés à une
tâche, à une note ou à un document. Un flux vide, inchangé (304) ou avec un bloc illisible sans UID ne retire
rien. Un bloc illisible dont l'UID est connu protège seulement son propre événement.

Une échéance qui disparaît de l'élément source est un changement de date comme un autre :
[tasks.md](tasks.md#tâche-qui-suit-sa-source).

Retirer une source de Helvyx efface ses éléments, événements, documents et toutes les tâches liées
à ces éléments, même créées à la main depuis la Boîte de réception (« Inbox » en anglais). Cela ne passe pas par la corbeille (« Trash »).

## Planification

- Toutes les N minutes (15 min à 7 jours, 15 min par défaut) ou chaque jour à HH:MM :
  `GET/PUT /api/sync/settings`. Le planificateur relit le réglage toutes les 30 s.
- Une seule synchro à la fois, même entre processus : verrou dans `Engine` et fichier
  `<data_dir>/sync.lock`, libéré par l'OS si le processus meurt. `helvyx sync` attend ; l'API
  répond 409.
- L'échec d'une source n'arrête pas les autres.
- L'historique (`sync_runs`) garde 90 jours. La synchro de toutes les sources efface le reste, sauf la dernière réussite et
  la dernière erreur de chaque source.

## Sécurité des flux ICS

- L'URL d'un flux contient un jeton : elle reste dans `sources.config`, jamais copiée
  dans `items.url`. L'API ne montre que
  `hôte/…`, et les erreurs et journaux la masquent.
- `https://`, `webcal://` et `webcals://` seulement (les deux derniers convertis en `https://`).
  Seule exception : `http://` est accepté pour CalDAV sur
  une adresse IP de bouclage (`127.x.x.x` ou `[::1]`), quand `allow_private_ics = true`
  (DavMail sur la même machine). Taille maximale : 20 Mo.
- Une adresse privée (127.x, 10.x, 192.168.x, Tailscale 100.64/10, IPv6 locales) ou un nom local
  (`localhost`, `*.lan`, `*.local`, `*.internal`, `*.home.arpa`,
  `*.intranet`, `*.corp`, nom sans point) est refusé à l'ajout
  et au téléchargement, résolution DNS comprise. Pour un agenda du réseau local :
  `[sources] allow_private_ics = true`.
- Redirections : même hôte, 3 au plus (`MAX_REDIRECTS`), jamais de https vers http.

## Dossiers locaux

Depuis le web, un dossier doit être sous `[sources] local_roots`, liens symboliques résolus.
Sans cette clé, seule la CLI peut en ajouter ; elle n'a pas cette limite.
Helvyx lit le dossier choisi et jusqu'à cinq niveaux de sous-dossiers. Il ignore les fichiers et dossiers
cachés (nom commençant par un point) à l'intérieur du dossier choisi, qui peut lui-même se trouver sous un
dossier caché, et n'importe pas un fichier de plus de 50 Mo.

Les notes Markdown donnent des tâches : lignes d'un tableau sous un titre « Échéances », cases
avec `📅 AAAA-MM-JJ`, `[due:: AAAA-MM-JJ]` ou `@due(AAAA-MM-JJ)`, et la note elle-même si ses propriétés ont `due`. Les échéances de plus de 7 jours sont ignorées.
Corriger la date, la priorité ou le titre d'une ligne met à jour la même tâche, la date et la priorité ensemble aussi (#199).
Pour la date et la priorité ensemble, il faut une seule tâche sans ligne et une seule ligne nouvelle, ouverte et datée, de même titre,
mêmes étiquettes et mêmes autres champs dans la note (les dates prévue et de début ne comptent pas), et aucune autre tâche de ce texte ne doit avoir changé de ligne ; sinon la ligne donne une nouvelle tâche. Deux lignes de même titre à des dates
différentes sont deux tâches : si seules leurs priorités changent, chaque tâche garde la ligne de sa date.
Une tâche terminée ou retirée ne prend une ligne à un autre jour que si cette ligne est cochée (ou annulée) ; une ligne ouverte à un autre jour donne une nouvelle tâche.
Une ligne disparue ne supprime rien : la tâche reste, marquée « absente de la note » (« missing from its note »), et la
marque part si la ligne revient. Cette marque est `tasks.source_missing_since`, pas une étiquette : modifier les étiquettes n'y change rien (#196). Un dossier vide ou lu à moitié ne marque rien. Helvyx n'écrit jamais dans le coffre.
La catégorie de ces tâches est celle de la source. Sans catégorie sur la source, une tâche déjà importée garde la sienne à
chaque synchro ; une nouvelle prend « School » ou « École », celle que le hub utilise déjà, sinon celle de la langue du serveur.
Une nouvelle tâche reçoit aussi l'étiquette « due » ou « échéance » selon cette langue, jamais les deux ; une tâche déjà importée garde la sienne.
Une ligne `- [/]` donne l'étiquette « in progress » ou « en cours », une ligne `- [>]` « forwarded » ou « transférée », selon la langue du serveur.
Format exact : `crates/ingest/src/sources/obsidian_parse.rs` (lecture) et `vault_tasks.rs` (suivi des lignes).

Pour la recherche plein texte (#128), Helvyx extrait aussi le texte des fichiers Word (`.docx`) et des tableurs (`.xlsx`, `.ods`) jusqu'à 200 000 caractères (les anciens `.xls` restent cherchés par titre seulement) (50 Mio décompressés et 5 000 entrées ZIP au plus ; 15 Mio en entrée, 8 feuilles et 50 000 cellules pour les tableurs). Un fichier corrompu, chiffré ou trop lourd est importé sans texte et n'arrête jamais la synchro.

Le texte des PDF est lu par `pdftotext` (poppler), un programme à part, une seule fois, après la dernière source, quelle que soit la façon
de synchroniser un dossier local : minuterie, page, une seule source ou CLI (ADR-025) :

- 50 fichiers au plus par synchro, tous dossiers confondus, un à la fois, les plus récents d'abord ; après 10 secondes, aucun autre n'est commencé.
  Les PDF importés avant cette fonction reçoivent leur texte de la même façon, sans nouvelle version ni notification.
- Par fichier : 300 pages, 200 000 caractères, 15 secondes et 512 Mio de mémoire au plus.
- Une lecture trop lente ou tuée par le système est retentée aux synchros suivantes, après les autres fichiers : trois essais
  en tout pour un même contenu, puis le PDF reste sans texte.
- Un PDF chiffré, abîmé, trop lourd en mémoire ou sans texte (un scan) reste sans texte dès le premier essai. La raison est dans le journal, comme
  pour les autres fichiers. Il n'est relu que si son contenu change ou si une version de Helvyx améliore la lecture.
- Quand le contenu change, l'ancien texte part à la même synchro.
- Sans `pdftotext`, les PDF sont cherchés par titre ; ils sont lus dès qu'il est installé.
