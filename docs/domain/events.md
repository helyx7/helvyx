# Événements

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Code : `crates/server/src/events.rs`,
`crates/core/src/recurrence.rs`, `crates/core/src/ics.rs`.

## Manuel ou synchronisé

- Manuel (`manual = 1`) : tout est modifiable.
- Synchronisé : seuls `hidden` (masquer), `note`, `reminder_minutes` et `color` sont modifiables.
  La synchro n'écrit jamais ces champs. Elle remplace en revanche titre, description,
  horaires, lieu, catégorie, étiquettes et répétition à chaque lecture.

## Journée entière

L'API reçoit une date de fin **incluse** ; la base stocke une fin **exclusive** (minuit local
suivant), comme iCalendar. Exemple : du 24 au 26 décembre est stocké jusqu'au 27 à 00:00.
`GET /api/events` renvoie la valeur stockée.

## Répétition

`events.rrule` accepte `FREQ=DAILY|WEEKLY|MONTHLY|YEARLY`, `INTERVAL`, `BYDAY` (hebdomadaire, ou
un rang mensuel ou annuel comme `2TU` = 2e mardi), `BYSETPOS`, `BYMONTHDAY`, et `COUNT` **ou**
`UNTIL`. `BYMONTH` n'est accepté que pour une règle annuelle, et une règle annuelle qui a `BYDAY`
ou `BYMONTHDAY` doit l'avoir.

- La base garde une ligne par série ; `GET /api/events` calcule les occurrences
  (`occurrence_start`, `occurrence_end`).
- Une règle synchronisée hors de ce sous-ensemble n'affiche que sa première date
  (`rrule_supported = false`) et n'envoie aucun rappel.
- Une série mensuelle **saute** les mois sans ce jour. Une tâche mensuelle, elle, prend le
  dernier jour du mois.
- `exdates` retire des occurrences. Une occurrence déplacée par la source est une ligne à part,
  d'UID `<UID>#<instant d'origine>` ; mettre la série à la corbeille, l'archiver ou la
  restaurer l'emporte aussi.

## Rappels

- Avec heure : `reminder_minutes` avant le début (0 à 7 jours), 30 min par défaut.
- Journée entière : à `morning_hour` (07:00 par défaut) le jour même, ou `reminder_minutes`
  avant minuit si le réglage existe.
- Un événement masqué, archivé ou à la corbeille n'envoie rien. Un rappel bloqué jusqu'au début
  de l'événement (journée entière : jusqu'à la fin du jour) est abandonné, jamais envoyé en retard.

## Événement passé

Il entre dans « À décider » s'il n'est ni répété, ni masqué, ni archivé, ni à la corbeille, sans
décision ni tâche liée, et terminé depuis 14 jours au plus (`days` de `GET /api/events/past`, 60 au
maximum). Filtre unique : `PAST_EVENT_FILTER` (`crates/core/src/trash.rs`).
Choix possibles (`POST /api/events/{id}/decide`) : `task` crée une tâche manuelle liée, `archive`
archive, `trash` met à la corbeille. Sans choix, il est archivé après `past_event_days`
([trash.md](trash.md)).

## Flux ICS exporté

`GET /cal/{token}/helvyx.ics` contient les événements manuels et synchronisés, archivés compris ;
pas les masqués ni ceux de la corbeille. Les tâches n'y sont pas.
