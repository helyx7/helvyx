# Événements

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Code : `crates/server/src/events.rs`,
`crates/core/src/recurrence.rs`, `crates/core/src/ics.rs`.

## Manuel ou synchronisé

- Manuel (`manual`) : tout est modifiable.
- Synchronisé : seuls `hidden` (masquer), `note`, `reminders` et `color` sont modifiables.
  La synchro n'écrit jamais ces champs. Elle remplace en revanche titre, description,
  horaires, lieu, catégorie, étiquettes et répétition à chaque lecture.

## Journée entière

L'API reçoit une date de fin **incluse** ; la base stocke une fin **exclusive** (minuit local
suivant), comme iCalendar. Exemple : du 24 au 26 décembre est stocké jusqu'au 27 à 00:00.
`GET /api/events` renvoie la valeur stockée.

## Répétition

`events.rrule` accepte `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY`, `INTERVAL`, et `COUNT` **ou** `UNTIL`, avec :

- `BYDAY` quotidien (`MO,TU,WE,TH,FR` : les jours ouvrables) ou hebdomadaire ;
- `BYDAY` mensuel ou annuel : une liste de rangs, de 1 à 5 ou -1 pour le dernier (`1MO,3MO`, `1SU,-1SU`) ;
- `BYMONTHDAY` mensuel ou annuel : une liste de jours, de 1 à 31 ou de -31 à -1 (`1,15` ; `-1` = le dernier
  jour du mois). Pas avec `BYDAY` ;
- `BYSETPOS` seulement pour placer un seul jour mensuel (`BYDAY=TU;BYSETPOS=2` = `2TU`) ;
- `BYMONTH` seulement pour une règle annuelle, qui doit l'avoir si elle a `BYDAY` ou `BYMONTHDAY`.

Le début de l'événement est toujours la première date, et compte dans `COUNT`.

- La base garde une ligne par série ; `GET /api/events` calcule les occurrences
  (`occurrence_start`, `occurrence_end`).
- Les dates d'une série sont celles de la règle et celles que l'agenda ajoute une à une (`RDATE`,
  `events.rdates`), sans doublon, moins `exdates`. Une seule fonction les donne à l'agenda, aux rappels, au
  résumé du matin et aux statistiques : `Series` (`crates/core/src/recurrence.rs`). Un `RDATE` sans heure prend
  celle de la série.
- Une règle synchronisée hors de ce sous-ensemble n'affiche que sa première date et les dates `RDATE`, les
  seules qui ont un rappel (`rrule_supported = false`).
- Un `RDATE` qui ne peut pas être lu (une période, `VALUE=PERIOD`) met `events.has_rdate` : `rrule_supported`
  vaut aussi `false`, et les autres dates restent affichées. `GET /api/sources` donne le nombre de ces
  événements par source (`unsupported_repeats`).
- Une synchronisation qui change le début, la règle, le fuseau, les dates ajoutées ou les dates retirées
  d'un événement efface ses rappels en attente ; ils sont recalculés.
- Une série synchronisée se répète dans le fuseau que nomme son calendrier (`events.rrule_tz` ; `UTC`
  pour un début en `…Z`). Vide : le fuseau de l'utilisateur, comme pour un événement créé dans Helvyx.
  L'affichage et les rappels restent dans le fuseau de l'utilisateur.
- Une série mensuelle **saute** les mois sans ce jour, et `COUNT` ne les compte pas. Une tâche mensuelle suit
  [une autre règle](tasks.md#répétition).
- `exdates` retire des occurrences. Une occurrence déplacée par la source est une ligne à part,
  d'UID `<UID>#<instant d'origine>` ; mettre la série à la corbeille, l'archiver ou la
  restaurer l'emporte aussi.

## Ajout rapide

Le titre d'un nouvel événement est lu comme celui d'une tâche ([tasks.md](tasks.md#ajout-rapide)).

- Une plage d'heures fait passer le panneau de « Tâche » à « Événement », avec les deux heures, sauf si le type ou
  un autre champ a été choisi à la main. Une fin plus tôt que le début, à partir de 18 h, est le lendemain.
  Avant 18 h (« 17h-1h »), c'est une tâche ; si « Événement » est choisi dans le panneau, la fin est aussi le lendemain.
- Un événement n'a ni priorité ni étiquette : `!2` et `#mot` restent dans son titre, à leur place.
- Une répétition doit tomber le premier jour enregistré. Sinon le panneau n'en enregistre aucune et ses mots restent
  dans le titre : « Sport tous les lundis » avec un mercredi choisi à la main, « Loyer 3 mars le 12 du mois »,
  « le 31 du mois » dans un mois de 30 jours. La ligne rapide de l'API refuse la phrase avec un message.

## Panneau « Nouveau »

- Fermé sans « Ajouter » (clic à côté, Échap, Retour), le panneau garde ce qui y est écrit : le prochain « Nouveau » le
  montre tel qu'il était, avec son type, et « Vider le formulaire ». Un panneau sans texte ne garde rien ; un ajout réussi non plus.
- Un panneau ouvert depuis un élément ou un événement passé ne revient que là, avec son lien, même si
  l'élément a changé. Les autres reviennent au prochain « Nouveau », le dernier fermé d'abord. « Vider le formulaire »
  rend les valeurs avec lesquelles le panneau a été ouvert : vide, ou le titre de l'élément, de l'événement passé ou de la ligne rapide.
- Fermé pendant l'enregistrement, il ne revient que si le serveur refuse ; le refus est alors affiché.
- Ces textes restent dans la page ouverte : la recharger ou changer d'utilisateur les efface.
- Dans l'Agenda, « Nouveau » et la touche `n` l'ouvrent sur « Événement » ; ailleurs, sur « Tâche ». Un texte gardé revient avec son type.
- Un clic sur une heure vide de Jour l'ouvre sur « Événement », ce jour, à cette heure, pour une heure. Semaine n'affiche pas
  d'heures : la partie vide d'un jour donne ce jour, à 10:00. Un texte gardé prend le jour et l'heure cliqués.

## Panneau d'un événement existant

Fermé sans « Enregistrer » (clic à côté, Échap, Retour), il garde ce qui y a été changé, comme le panneau « Nouveau » :
rien n'est envoyé au serveur, et les changements reviennent à la prochaine ouverture de cet événement seulement, avec un
message et « Abandonner mes changements ». Si l'événement a changé ailleurs entre-temps, un champ que l'utilisateur n'a pas
touché prend la nouvelle valeur ; un champ changé des deux côtés garde la sienne, le message donne celle du serveur, et
« Enregistrer » la remplace. Le jour et les heures sont annoncés ensemble, comme un seul champ.

La même règle vaut quand l'événement change ailleurs (autre onglet, synchro) pendant que le panneau est ouvert : le message
arrive sans fermer le panneau, et une heure à moitié tapée reste en place. « Enregistrer » n'envoie que les champs changés ici,
avec la `version` lue (`base_version` de `PATCH /api/events/{id}`). Si elle n'est plus celle de la base, le serveur répond 409 et
n'écrit rien ; le panneau relit l'événement et enregistre de nouveau, sauf si un champ a changé des deux côtés. Un message que
l'utilisateur n'a pas encore eu à l'écran est montré d'abord ; un second « Enregistrer » remet sa version. Sans `base_version`,
l'API écrit sans comparer.

Une date ou une heure incomplète ne fait perdre rien d'autre : à la fermeture, sa dernière valeur complète la remplace et un
message le dit. « Enregistrer » (ou « Ajouter ») la refuse avec un message, et rien n'est envoyé. Les heures cachées par
« Journée entière » ne comptent pas.

## Chevauchement

`GET /api/events` marque `conflict = true` deux événements avec une heure qui partagent du temps. L'autre
événement compte aussi s'il est hors de la période demandée, jusqu'à 48 h avant ou après ; il n'est
alors pas dans la réponse. Une journée entière, un événement masqué, archivé ou sans fin ne
chevauche jamais, ni deux événements qui se touchent seulement.

## Rappels

- `events.reminders` est une liste de minutes avant le début : `null` suit le réglage commun, `[]` veut
  dire aucun rappel, sinon cinq valeurs au plus, de 0 à 7 jours. `reminder_minutes`, l'ancien rappel
  unique, n'est lu que si `reminders` est `null` ; écrire l'un efface l'autre.
- Avec heure, réglage commun : `event_lead_minutes` (30 min par défaut).
- Journée entière, réglage commun : `event_all_day_lead_days` (le jour même par défaut), à `morning_hour`
  (07:00 par défaut). Dans la liste d'un événement, un nombre entier de jours part à la même heure ;
  une autre valeur compte avant minuit.
- Si plusieurs rappels sont ouverts en même temps, seul le plus proche du début part.
- `events_enabled = false` arrête tous les rappels d'événements, sans toucher à ceux des [tâches](tasks.md#notifications-dune-tâche),
  et retire ceux qui attendent. Un « Rappeler 10 min » déjà demandé part quand même.
- Boutons ntfy : « Ouvrir », « Rappeler 10 min » (le même message, l'événement ne bouge pas) et
  « Ignorer » (plus de rappel pour cette occurrence, table `event_reminder_dismissals`).
- Un événement masqué, archivé ou à la corbeille n'envoie rien. Un rappel bloqué jusqu'au début
  de l'événement (journée entière : jusqu'à la fin du jour) est abandonné, jamais envoyé en retard. Deux exceptions : un rappel
  à 0 minute part encore jusqu'à 10 minutes après le début, et un « Rappeler 10 min » jusqu'à 60 minutes après son heure.
- Un événement changé pendant qu'un rappel attend : voir [tasks.md](tasks.md#notifications-dune-tâche).
- Dans le résumé du matin (#145), un événement de plusieurs jours ou à cheval sur la nuit apparaît chaque jour qu'il recouvre (« jusqu'à <jour> Titre » pour une journée entière, fin exclusive ; « jusqu'à HH:MM Titre » avec heure).

## Lien

`events.url` accepte seulement `http://` et `https://`. Le lien n'est jamais mis dans une notification.

## Événement passé

Il entre dans « À décider » s'il est terminé et n'est ni répété (dates `RDATE` comprises), ni masqué,
ni archivé, ni à la corbeille, sans décision ni tâche liée. Choix possibles (`POST /api/events/{id}/decide`) : `task`
crée une tâche manuelle liée, `archive` archive, `trash` met à la corbeille.

Sans décision, il est archivé après `past_event_days` ([délais](trash.md#délais)). Sans paramètre `days`, `GET /api/events/past` et
`POST /api/events/past/decide-all` utilisent le plus grand entre 14 jours et `past_event_days`
(60 au maximum ; un `days` explicite reste prioritaire jusqu'à 60).
Filtre unique : `PAST_EVENT_FILTER` (`crates/core/src/trash.rs`).

## Flux ICS exporté

`GET /cal/{token}/helvyx.ics` contient les événements manuels et synchronisés, archivés compris ;
pas les masqués ni ceux de la corbeille. Les tâches n'y sont pas. Une série y est écrite dans le
fuseau où elle se répète.
