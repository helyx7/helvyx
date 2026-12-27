# Corbeille, archives et nettoyage

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Règles : `crates/core/src/trash.rs`,
`cleanup.rs` et `inbox.rs` ; API : `crates/server/src/trash.rs`.

## Trois rangements différents

| Rangement | Marque en base | Effacé tout seul ? |
|---|---|---|
| Corbeille | `trashed_at` (tâche, événement) ; `status = 'trashed'` (élément) | oui, après `trash_days` |
| Archivé | `events.archived = 1` ; `items.status = 'archived'` | jamais |
| Retirée ou terminée | `tasks.status` = `dismissed` ou `done` | jamais, la tâche sort seulement des listes |

`DELETE /api/tasks/{id}` et `DELETE /api/events/{id}` mettent à la corbeille ; ils n'effacent pas.
Une tâche de source peut aussi y aller.

L'écran Corbeille montre aussi toutes les tâches terminées et retirées, dès que leur délai « Annuler » est
passé : les récentes viennent de `GET /api/tasks`, les plus anciennes de `GET /api/trash` (clés `done` et
`dismissed`). « Rouvrir » les ramène dans les listes. Une note supprimée ne passe pas par la corbeille :
elle est effacée pour de bon, après une question.

## Restaurer

- Tâche : sort de la corbeille avec son statut ; une tâche retirée redevient `open`. Le rappel demandé
  est perdu, et un lien coupé avec la source n'est pas rétabli.
- Événement : perd aussi `archived` et `decided_at`, donc peut revenir dans « À décider ».
- Élément : revient `new` dans la Boîte de réception.

## Supprimer pour de bon

Possible seulement pour ce qui est à la corbeille, un événement archivé, ou une tâche
terminée ou retirée. « Vider la corbeille » ne touche que la corbeille, pas les archives ni les
tâches terminées ou retirées.

- Tâche ou événement **manuel** : la ligne est effacée.
- Tâche ou événement **de source** : la ligne reste comme pierre tombale (`purged = 1`), sinon la
  synchro la recréerait. Aucune liste ne la montre.
- Élément : pierre tombale `status = 'purged'`.

La synchro n'écrit jamais `trashed_at`, `decided_at`, `archived` ni `purged` (champs locaux d'un
événement : [events.md](events.md#manuel-ou-synchronisé)). Sur un élément de la Boîte de réception,
elle écrit `decided_at` dans trois cas :

- tu avais changé la date d'échéance, la source change la sienne, et les deux diffèrent : l'élément
  revient en `new`, sans `decided_at` ;
- la ligne d'une tâche active disparaît d'une note : l'élément revient en `new`, sans `decided_at` ;
- un ticket GitHub ou GitLab sans date est fermé : l'élément, s'il est `new` ou `read`, est archivé.

## Délais

Le planificateur applique ces règles toutes les 5 minutes. Valeurs réglables dans Réglages ou
par `PUT /api/defaults` ; `[cleanup]` de `config.toml` donne les valeurs de départ.

| Clé | Défaut (jours) | Effet |
|---|---|---|
| `trash_days` | 30 | efface pour de bon le contenu de la corbeille |
| `past_event_days` | 2 | archive les événements passés sans décision |
| `read_item_days` | 7 | archive les éléments lus de la Boîte de réception |
| `done_task_days` | 1 | une tâche terminée quitte les listes |
| `retired_task_days` | 3 | une tâche retirée quitte les listes |
