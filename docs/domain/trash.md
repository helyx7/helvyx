# Corbeille, archives et nettoyage

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Règles : `crates/core/src/trash.rs`,
`cleanup.rs` et `inbox.rs` ; API : `crates/server/src/trash.rs`.

## Trois rangements différents

| Rangement | Marque en base | Effacé tout seul ? |
|---|---|---|
| Corbeille | `trashed_at` (tâche, événement) ; `status = 'trashed'` (élément) | oui, après `trash_days` |
| Archivé | `events.archived` ; `items.status = 'archived'` | jamais |
| Retirée ou terminée | `tasks.status` = `dismissed` ou `done` | jamais, la tâche sort seulement des listes |

`DELETE /api/tasks/{id}` et `DELETE /api/events/{id}` mettent à la corbeille ; ils n'effacent pas.
Une tâche de source peut aussi y aller.

L'écran Corbeille montre aussi toutes les tâches terminées et retirées, dès que leur délai « Annuler » est
passé : les récentes viennent de `GET /api/tasks`, les plus anciennes de `GET /api/trash` (clés `done` et
`dismissed`). « Rouvrir » les ramène dans les listes.

Il montre enfin les notes supprimées (`GET /api/notes/deleted`), avec « Restaurer » et « Supprimer définitivement ».
Elles viennent de leur [historique](#historique-des-notes) : elles y restent 180 jours, sans suivre `trash_days`, et
« Vider la corbeille » ne les efface pas.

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
- Tâche ou événement **de source** : la ligne reste comme pierre tombale (`purged`), sinon la
  synchro la recréerait. Aucune liste ne la montre.
- Élément : pierre tombale `status = 'purged'`.

La synchro n'écrit jamais `trashed_at`, `decided_at`, `archived` ni `purged` (champs locaux d'un
événement : [events.md](events.md#manuel-ou-synchronisé)). Sur un élément de la Boîte de réception,
elle écrit `decided_at` dans trois cas :

- la source change une date d'échéance que tu avais changée ([tasks.md](tasks.md#tâche-qui-suit-sa-source)) :
  l'élément revient en `new`, sans `decided_at` ;
- la ligne d'une tâche active disparaît d'une note : l'élément revient en `new`, sans `decided_at` ;
- un ticket GitHub ou GitLab sans date est fermé : l'élément, s'il est `new` ou `read`, est archivé.

## Historique des notes

Un déclencheur PostgreSQL garde l'ancien texte d'une note dans `note_versions` (migration `0015`, ADR-023).
Code : `crates/server/src/notes.rs`. Les tâches et les événements n'ont pas d'historique.

- **Une version** est le texte d'**avant** une séance d'écriture : titre, texte, étiquettes et catégorie.
  Une modification en crée une au plus toutes les 10 minutes, une suppression en crée toujours une.
  Épingler ou lier une note n'en crée pas. Une restauration termine la séance : la modification suivante
  garde toujours le texte restauré, car le nettoyage peut effacer la version d'où il vient.
- `saved_at` est le moment où ce texte a été remplacé ou supprimé. `deleted` dit que la version vient
  d'une suppression ; elle le garde après le retour de la note.
- **Restaurer une note vivante** : elle reprend titre, texte, étiquettes et catégorie de la version. Le texte
  remplacé devient d'abord une version, même si la dernière a moins de 10 minutes. Épingle et liens ne changent pas.
- **Restaurer une note supprimée** : elle revient avec le même `id`, sa date de création, et l'épingle et les
  liens qu'elle avait à sa suppression, même si la version choisie est plus ancienne. Un lien vers un événement,
  un document ou un élément ne revient que si celui-ci existe encore.
- **Effacer pour de bon** : une version, ou tout l'historique d'une note. Sans historique, une note
  supprimée ne peut plus revenir. Effacer l'historique d'une note vivante ne touche pas la note.

**Limites** : une version reste 180 jours, et une note garde ses 50 versions les plus récentes. Le nettoyage
efface le reste (`NOTE_VERSION_DAYS` et `NOTE_VERSIONS_MAX`, `crates/core/src/trash.rs`). Ces deux
nombres ne se règlent pas.

**Vie privée** : un texte effacé d'une note, ou une note supprimée, reste donc lisible dans la base jusqu'à
180 jours, aussi avec le jeton agent en lecture seule. Pour l'enlever tout de suite, effacer l'historique de la
note. Les sauvegardes contiennent aussi l'historique : effacer pour de bon ne change pas celles
qui existent déjà.

## Délais

Le planificateur applique ces règles toutes les 5 minutes. Valeurs réglables dans Réglages ou
par `PUT /api/defaults` ; `[cleanup]` de `config.toml` donne les valeurs de départ.

| Clé | Défaut (jours) | Limites | Effet |
|---|---|---|---|
| `trash_days` | 30 | 1 à 365 | efface pour de bon le contenu de la corbeille |
| `past_event_days` | 2 | 1 à 30 | archive les événements passés sans décision |
| `read_item_days` | 7 | 1 à 365 | archive les éléments lus de la Boîte de réception |
| `done_task_days` | 1 | 1 à 30 | une tâche terminée quitte les listes |
| `retired_task_days` | 3 | 1 à 30 | une tâche retirée quitte les listes |
