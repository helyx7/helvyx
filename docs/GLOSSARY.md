# Glossaire

Un mot, un sens. Tout nouveau mot métier passe d'abord par ce fichier, puis dans l'interface, la doc
et le code. Les règles détaillées sont dans [domain/](domain/).

Reporter le rappel et changer l'échéance ont deux mots distincts
([#78](https://github.com/helyx7/helvyx/issues/78)) ; la date qui fait foi quand la source change
est fixée par l'[ADR-016](decisions/DECISIONS.md#adr-016--échéance--la-source-garde-la-date-tant-que-lutilisateur-ne-la-change-pas)
([#81](https://github.com/helyx7/helvyx/issues/81)).

## Les objets

### Source

- **Interface** : « Source » (Réglages › Synchronisation et sources)
- **Code** : table `sources`, `Source`, `SourceFetcher`
- **Définition** : un endroit extérieur que Helvyx lit régulièrement, sans jamais y écrire.
- **Exemple** : le calendrier ICS de Moodle, ou un dossier de notes Obsidian.
- **Ce que ce n'est pas** : un élément lu dans cet endroit, ni une catégorie.

### Élément

- **Interface** : « élément » (Boîte de réception)
- **Code** : table `items`, `Item` ; `IncomingItem` avant l'écriture en base
- **Définition** : une chose importée d'une source, identifiée par `(source_id, external_id)`.
- **Exemple** : une échéance notée dans Obsidian, un fichier ou un cours lu dans une source.
- **Ce que ce n'est pas** : la tâche ou l'événement que Helvyx en tire. Dans la Corbeille, « élément » est
  aussi employé au sens courant, pour tout ce qui s'y trouve.

### Tâche

- **Interface** : « Tâche »
- **Code** : table `tasks`, `Task` ; statut `open`, `late`, `done` ou `dismissed`
- **Définition** : une chose à faire, avec ou sans échéance.
- **Exemple** : « Rendre le rapport », pour vendredi.
- **Ce que ce n'est pas** : un événement, qui occupe un moment et ne se termine pas par une coche.

### Tâche manuelle

- **Interface** : pas de mot affiché
- **Code** : `tasks.origin = 'manual'` (l'inverse est `'source'`)
- **Définition** : une tâche créée dans Helvyx, et non par la synchro.
- **Exemple** : une tâche saisie à la main, créée depuis la Boîte de réception, ou née d'une répétition.
- **Ce que ce n'est pas** : une tâche de source que tu as modifiée. Celle-ci garde
  `origin = 'source'` et passe à `managed_by_source = false`. Ce que la synchro change encore :
  [tasks.md](domain/tasks.md#tâche-qui-suit-sa-source).

### Événement

- **Interface** : « Événement » (Agenda)
- **Code** : table `events`, `Event` ; `manual = true` s'il est créé dans Helvyx
- **Définition** : une chose qui a lieu à un moment donné.
- **Exemple** : un cours mardi de 8 h à 10 h.
- **Ce que ce n'est pas** : une échéance, qui est la date limite d'une tâche.

## Les dates

### Échéance

- **Interface** : « Échéance »
- **Code** : `tasks.due_at` ; `due_all_day = true` si elle n'a pas d'heure
- **Définition** : la date limite d'une tâche.
- **Exemple** : vendredi 18 décembre à 17:00.
- **Ce que ce n'est pas** : le moment où Helvyx te prévient.

### Prévue le, Commence le

- **Interface** : « Prévue le », « Commence le » (fiche et panneau d'une tâche)
- **Code** : `tasks.scheduled_date`, `tasks.start_date`
- **Définition** : les jours écrits dans une note Obsidian (⏳ et 🛫) pour dire quand travailler à la tâche.
- **Exemple** : prévue le 11 mars, à rendre le 15.
- **Ce que ce n'est pas** : une échéance. Elles ne sont jamais rouges et ne mènent jamais à « À décider ».

### Rappel

- **Interface** : « Rappel »
- **Code** : `tasks.remind_at` (demandé pour une tâche), `events.reminders` (événement),
  `lead_days` et `task_lead_minutes` (automatiques, avant l'échéance) ; notification `kind = 'reminder'` ou `'event'`
- **Définition** : le moment où Helvyx te prévient.
- **Exemple** : une notification la veille de l'échéance.
- **Ce que ce n'est pas** : l'échéance. Un rappel ne la change jamais.

### Me rappeler

- **Interface** : « Me rappeler », puis « Dans 1 h », « Ce soir », « Demain 8 h » ou « Lundi 8 h » ; boutons
  ntfy « +1 h » et « Demain 8h ». Ne pas écrire « Reporter » : le mot laisse croire que l'échéance bouge.
- **Code** : action `snooze`, `snooze_until()`, `tasks.remind_at`
- **Définition** : être prévenu plus tard, en gardant la même échéance et le lien avec la source.
- **Exemple** : une tâche due à 17:00, reportée d'une heure à 16:30, donne un rappel à 17:30 ; son
  échéance reste 17:00.
- **Ce que ce n'est pas** : changer l'échéance. Après l'action, l'interface affiche l'heure du
  rappel (« Rappel à … »), jamais l'échéance.

### Ignorer

- **Interface** : bouton ntfy « Ignorer » d'un événement
- **Code** : action `ignore`, table `event_reminder_dismissals`
- **Définition** : ne plus être prévenu pour cette occurrence.
- **Exemple** : ignorer le cours de mardi laisse le rappel de mardi prochain.
- **Ce que ce n'est pas** : masquer ou supprimer l'événement, qui reste dans l'Agenda.

### Changer l'échéance

- **Interface** : « Changer l'échéance » ; la date dans la fiche de la tâche ; ou le report à demain
  de « Clore la journée ».
- **Code** : action `reschedule`, ou `PATCH` de `due_at` / `due_date`
- **Définition** : remplacer la date limite d'une tâche, qui cesse alors de suivre sa source.
- **Exemple** : un rapport dû vendredi est maintenant dû lundi.
- **Ce que ce n'est pas** : « Me rappeler ». Si la source change ensuite de date, la date choisie
  est gardée et l'élément revient dans la Boîte de réception
  ([tasks.md](domain/tasks.md#tâche-qui-suit-sa-source)).

## Quand la date est passée

### En retard

- **Interface** : « En retard »
- **Code** : calculé : tâche `open` ou `late` avec `due_at` avant maintenant
- **Définition** : une tâche active dont l'échéance est passée.
- **Exemple** : une tâche due hier et pas terminée.
- **Ce que ce n'est pas** : le statut `late`, qui veut dire « gardée en retard ».

### À décider

- **Interface** : « À décider » (Aujourd'hui, Tâches)
- **Code** : `GET /api/tasks?view=review` et `GET /api/events/past` (`PAST_EVENT_FILTER`)
- **Définition** : les tâches en retard et les événements passés pour lesquels tu n'as pas encore choisi quoi
  faire.
- **Exemple** : une tâche due hier, encore `open`.
- **Ce que ce n'est pas** : la Boîte de réception (éléments importés à trier), ni un statut en base.

### Garder en retard

- **Interface** : bouton « Garder en retard », étiquette « Gardée en retard », filtre « Gardées en
  retard »
- **Code** : action `keep_overdue`, `tasks.status = 'late'`
- **Définition** : décider de laisser une tâche en retard dans la liste, sans que Helvyx repose la question.
- **Exemple** : un exercice dû hier que tu feras quand même ce week-end.
- **Ce que ce n'est pas** : changer l'échéance, qui reste passée. Si la source repousse ensuite la
  date dans le futur, la tâche redevient `open`
  ([tasks.md](domain/tasks.md#tâche-qui-suit-sa-source)).

## Faire sortir quelque chose

### Terminer

- **Interface** : « Terminée » (fiche, liste), « Terminer » (bouton ntfy)
- **Code** : action `complete`, `tasks.status = 'done'`, `done_at`
- **Définition** : marquer une tâche comme faite.
- **Exemple** : cocher « Rendre le rapport » après l'envoi.
- **Ce que ce n'est pas** : la retirer. « Rouvrir » (`reopen`) annule les deux.

### Retirer

- **Interface** : « Retirer de Helvyx » ; filtre « Retirées »
- **Code** : action `dismiss`, `tasks.status = 'dismissed'`
- **Définition** : sortir une tâche non faite des listes, sans toucher à sa source.
- **Exemple** : un devoir facultatif que tu ne feras pas.
- **Ce que ce n'est pas** : la mettre à la corbeille ([trash.md](domain/trash.md)). « Retirer la
  source » est une autre action ([sync.md](domain/sync.md#ce-qui-disparaît-de-la-source)).

### Corbeille

- **Interface** : « Corbeille », « Mettre à la corbeille », « Restaurer »
- **Code** : `trashed_at` (tâche, événement), `items.status = 'trashed'`, `/api/trash`
- **Définition** : l'endroit où va ce que tu supprimes, avant d'être effacé pour de bon après un délai
  ([trash.md](domain/trash.md#délais)).
- **Exemple** : une tâche créée par erreur, que tu peux encore restaurer.
- **Ce que ce n'est pas** : un effacement immédiat. L'écran montre aussi les événements archivés et les
  tâches terminées, qui ne sont pas à la corbeille.

### Archiver

- **Interface** : « Archiver », « Événements archivés »
- **Code** : `events.archived = true` ; `items.status = 'archived'`
- **Définition** : ranger un événement passé ou un élément de la Boîte de réception, sans limite de durée.
- **Exemple** : un cours de la semaine dernière qui ne demande rien de plus.
- **Ce que ce n'est pas** : supprimer. Une tâche ne s'archive pas : elle se termine ou se retire.

### Supprimer pour de bon

- **Interface** : « Supprimer définitivement », « Vider la corbeille »
- **Code** : `DELETE /api/trash/{kind}/{id}`, `delete_*_for_good()` ; `purged = true` si l'objet vient d'une
  source
- **Définition** : faire disparaître quelque chose de Helvyx sans retour possible.
- **Exemple** : vider la corbeille.
- **Ce que ce n'est pas** : effacer l'original dans la source. Helvyx garde une trace cachée (pierre
  tombale) pour que la synchro ne le recrée pas.

## Ce qui se répète

### Récurrence

- **Interface** : « Répétition »
- **Code** : `tasks.recurrence` (JSON, `Recurrence`), `events.rrule` (`RRule`)
- **Définition** : la règle qui dit quand une tâche ou un événement revient.
- **Exemple** : « chaque lundi ».
- **Ce que ce n'est pas** : une des dates produites par la règle.

### Occurrence

- **Interface** : pas de mot affiché (« la suivante » pour une tâche)
- **Code** : événement : `occurrence_start`, `occurrence_end` ; tâche : `next_occurrence()`, `next_task_id`
- **Définition** : une des fois où la chose répétée a lieu.
- **Exemple** : le cours du lundi 7 décembre, dans la série « chaque lundi ».
- **Ce que ce n'est pas** : la série entière. Les occurrences d'un événement sont calculées à l'affichage ;
  pour une tâche, la suivante est une vraie tâche, créée quand tu termines la précédente.

## En anglais

La page est en anglais tant que l’appareil n’a pas choisi le français (Réglages › Général › Langue, ou page de connexion). Le texte français est la clé de
`crates/server/assets/js/i18n.js`. Un mot de ce glossaire a une seule traduction :

| Français | English | | Français | English |
|---|---|---|---|---|
| Aujourd’hui | Today | | À décider | To decide |
| Tâche | Task | | Gardée en retard | Kept overdue |
| Agenda | Calendar | | Garder en retard | Keep overdue |
| Boîte de réception | Inbox | | En retard | Overdue |
| Corbeille | Trash | | Échéance | Due date |
| Réglages | Settings | | Reporter | Reschedule |
| Élément | Item | | Rappel, Me rappeler | Reminder, Remind me |
| Événement | Event | | Terminée | Done |
| Source | Source | | Retirer de Helvyx | Remove from Helvyx |
| Prévue le | Planned | | Supprimer définitivement | Delete permanently |
| Commence le | Starts | | Répétition | Repeat |

« Remind me » n'est jamais « Snooze » et « Reschedule » n'est jamais « Postpone » : le rappel et l'échéance
restent deux choses.

Ce que le serveur et la ligne de commande écrivent (erreurs, état du hub, notifications, `doctor`) est en
anglais, ou en français avec `lang = "fr"` ([SERVER.md](exploitation/SERVER.md#langue)). Les deux textes sont côte à côte dans le code :
`tr("Overdue", "En retard")` (`crates/core/src/lang.rs`). L'ajout rapide lit toujours les deux langues
(« demain 14h », « tomorrow 2pm »).
