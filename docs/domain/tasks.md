# Tâches

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Code : `crates/core/src/task.rs`
(statuts, transitions, actions demandées et heures de report, sans SQL ni HTTP), `crates/server/src/tasks.rs`
(routes et SQL des tâches), `Engine::upsert` (`crates/ingest/src/lib.rs`).

## Statuts

| `tasks.status` | Sens | Où on la voit |
|---|---|---|
| `open` | active | listes ; dans « À décider » si l'échéance est passée |
| `late` | l'utilisateur a choisi « Garder en retard » (ou a reporté le rappel d'une tâche déjà en retard) | « Gardées en retard », sans nouvelle question |
| `done` | terminée, datée par `done_at` | barrée dans les listes pendant `done_task_days` ([délais](trash.md#délais)), puis Corbeille › Terminées |
| `dismissed` | retirée de Helvyx, source intacte | masquée par défaut ; visible sous le filtre « Retirées » de Tâches pendant `retired_task_days` ; voir [trash.md](trash.md#délais) |

La corbeille n'est pas un statut : c'est `trashed_at`, à côté du statut.

## Diagramme d'états

`transition(état, action, maintenant)` (`crates/core/src/task.rs`) donne le nouveau statut ou un refus.
Tout changement de statut passe par elle ; une tâche est toujours créée `open`.

```mermaid
stateDiagram-v2
    [*] --> open : création
    open --> late : keep_overdue ou snooze, si l'échéance est passée
    late --> open : reschedule, « Reporter d'un jour » (ntfy), PATCH de l'échéance, date repoussée ou retirée par la source
    open --> done : complete, case cochée ou ticket fermé dans la source
    late --> done : complete, case cochée ou ticket fermé dans la source
    open --> dismissed : dismiss, ligne annulée dans la source, suppression définitive (tâche de source)
    late --> dismissed : dismiss, ligne annulée dans la source, suppression définitive (tâche de source)
    done --> open : reopen
    dismissed --> open : reopen, restauration
```

Toute flèche absente est interdite, en particulier `done` ↔ `dismissed`, et `done` ou `dismissed`
vers `late`. Les cas qui laissent le statut tel quel :

- `snooze` sur une tâche `late`, ou `open` dont l'échéance n'est pas passée ; `cancel_reminder` ;
  `reschedule` sur une tâche `open` ; `reopen` sur une tâche active.
- Action déjà faite (`complete` sur `done`, `keep_overdue` sur `late`, `dismiss` sur `dismissed`) :
  acceptée sans effet, même à la corbeille. Exception : un bouton ntfy exige une tâche active.
- Mettre à la corbeille ; restaurer une tâche `open`, `late` ou `done`.

| Refus | Quand |
|---|---|
| « cette tâche est dans la corbeille… » | action de l'utilisateur sur une tâche à la corbeille ; vérifié en premier |
| « cette tâche n'est plus active » | tâche `done` ou `dismissed`, sauf `reopen` |
| « seules les tâches actives peuvent être modifiées » | `PATCH` d'une tâche `done` ou `dismissed` |
| « cette tâche n'est pas encore en retard » | `keep_overdue` sans échéance passée |

La synchro, la restauration et la suppression définitive agissent aussi sur une tâche à la corbeille.

## Invariants

1. Une tâche `late` a une échéance passée.
2. `done_at` est rempli si et seulement si la tâche est `done`.
3. Une tâche `done` ou `dismissed` ne redevient active que par `reopen` ou la restauration, et
   toujours en `open`, jamais en `late`.
4. Une tâche `done`, `dismissed` ou à la corbeille n'envoie aucun rappel. `remind_at` est effacé, sauf
   quand la source termine ou retire la tâche (case cochée, ticket fermé, ligne annulée) : il reste
   alors en base, sans effet.
5. Une pierre tombale (`purged`) n'est jamais active.

`dismissed_at` n'est pas un invariant : `reopen` ne l'efface pas, et les tâches retirées avant la
migration SQLite 0018 ou supprimées pour de bon n'en ont pas toujours.

## Actions (`POST /api/tasks/{id}/action`)

| Action | Échéance (`due_at`) | Rappel (`remind_at`) | Statut | Lien avec la source |
|---|---|---|---|---|
| `complete` | gardée | effacé | `done` | gardé |
| `snooze` (« Me rappeler ») | **gardée** | heure choisie | `late` si la tâche était `open` et en retard, sinon inchangé | **gardé** |
| `cancel_reminder` | gardée | effacé | inchangé | gardé |
| `reschedule` (« Changer l'échéance ») | remplacée, date future obligatoire | effacé | `open` | **coupé** ; la date appartient à l'utilisateur |
| `keep_overdue` (sans effet si déjà `late`) | gardée | effacé | `late`, refusé si la date n'est pas passée | gardé |
| `dismiss` | gardée | effacé | `dismissed` | gardé |
| `reopen` | gardée | effacé | `open` (depuis `done` ou `dismissed`) | **rétabli** si `origin = 'source'` et si l'élément existe encore |

Aucune n'agit sur une tâche à la corbeille. Toutes sauf `reopen` demandent une tâche active (`open` ou `late`).
Chaque changement annule les notifications encore en attente de la tâche, sauf `reopen`.
Un `snooze` ou `cancel_reminder` arrête pour de bon toute notification déjà essayée ou en cours d'envoi, alors qu'un autre
changement libère sa clé : ce qui est encore voulu est remis en file (#198).

Au clavier, une décision prise sur une ligne mène à la même action de la ligne suivante, ou de la précédente en fin de liste.
Dans le volet à côté de la liste, « Reporter » et « Me rappeler » **restent sur la même tâche** tant qu'elle est encore dans la
liste, pour que la nouvelle date se voie ; le volet passe à la suivante seulement quand la tâche quitte la liste.

Pendant un report de rappel, la tâche sort d'Aujourd'hui et des vues `active`, `review` et `late` de
l'API jusqu'à `remind_at`. L'écran Tâches (`view=all`) la montre toujours. À l'heure choisie, une
notification « Rappel : … » part et `remind_at` est effacé. Préréglages : 1 h, ce soir 18:00 (demain si l'heure est passée),
demain 08:00, lundi 08:00. Les boutons ntfy « +1 h » et « Demain 8h » font ce même `snooze`.

## Tâche qui suit sa source

`origin` dit qui a créé la tâche (`source` ou `manual`) et ne change jamais.
`managed_by_source` dit si la synchro peut encore la modifier.

Chaque champ a son propriétaire ([ADR-016](../decisions/DECISIONS.md#adr-016--échéance--la-source-garde-la-date-tant-que-lutilisateur-ne-la-change-pas),
[#81](https://github.com/helyx7/helvyx/issues/81)) :

- **Échéance** : `tasks.source_due_at` garde la dernière date donnée par la source. Tant que
  `due_at` est le même instant, la date appartient à la source et suit ses changements, quel que
  soit `managed_by_source` (tâches `origin = 'source'`, hors pierres tombales).
- Seul un changement d'échéance par l'utilisateur (`reschedule`, `PATCH` de la date, « Clore la
  journée ») lui donne la date. Un nouveau changement de la source est alors noté dans
  `source_due_at`, la date de l'utilisateur est gardée, et l'élément revient dans la Boîte de
  réception (`items.status = 'new'`) si la nouvelle date de la source est différente de la sienne.
- Une nouvelle date de la source sur une tâche `late` : la tâche redevient `open` si la date est
  dans le futur (prolongation) ou retirée, reste `late` si elle est passée. Un rappel demandé (`remind_at`) est gardé. Une tâche `done` ou `dismissed` suit la date et garde son statut.

| Situation dans Helvyx | Nouvelle date de la source | Test (`crates/ingest/src/lib.rs`) |
|---|---|---|
| tâche jamais modifiée | appliquée | `source_date_change_applies_to_an_untouched_task` |
| « Me rappeler », tâche pas en retard | appliquée, rappel gardé | `source_date_change_applies_after_a_reminder_snooze` |
| échéance changée à la main | ignorée, élément remis dans la Boîte de réception | `source_date_change_keeps_a_date_the_user_changed_and_shows_it` |
| titre, priorité, catégorie ou étiquettes modifiés | appliquée | `source_date_change_applies_after_a_title_priority_category_or_labels_edit` |
| `late` (« Garder en retard », ou rappel après l'échéance) | appliquée ; `open` si elle est dans le futur ou retirée | `source_extension_takes_a_late_task_back_to_open` |

- **Titre, catégorie, étiquettes**, et pour une note la priorité et les jours prévu et de début :
  la synchro les met à jour seulement si `managed_by_source` est vrai **et** `status = 'open'`.
- `reschedule`, ou une modification (`PATCH`) du titre, de l'échéance, de la catégorie, de
  la priorité ou des étiquettes, met `managed_by_source` à `false`. Modifier la description, la
  liste de contrôle, la répétition, la durée estimée ou l'événement lié ne coupe pas le lien.
- Une case cochée dans une note (`- [x]`) termine la tâche (`open` ou `late`) qui suit encore sa
  source. La rouvrir dans Helvyx n'est pas annulé à la synchro suivante, tant que l'élément ne
  change pas dans la note. Un ticket GitHub ou GitLab fermé ou fusionné fait de même.
- Une ligne annulée (`- [-]`) retire la tâche (`open` ou `late`, hors corbeille) qui suit encore sa
  source.

## Échéance

`due_date` (date seule) est stockée à 23:59, heure locale, avec `due_all_day` vrai
(jamais affichée comme « 23:59 » dans les rappels ni le résumé du matin, #144 ; le Markdown de la description est retiré avant l'envoi, #155) ;
`due_at` porte une heure. L'API refuse les deux ensemble. Heure locale =
`calendar.timezone`. Modifier l'échéance par `PATCH` remet la tâche à `open`, accepte une date
passée ou vide, et efface `remind_at`. `reschedule` prend une heure précise : `due_all_day` repasse à `false`.

## Priorité

`tasks.priority` : 0 normale (par défaut), 1 basse, 2 importante, 3 très importante.

## Répétition

Règle JSON dans `tasks.recurrence` (`crates/core/src/recurrence.rs`) : `daily`, `weekly`,
`monthly`, intervalle 1 à 365, jours de semaine, date de fin.

- Terminer une tâche répétée dans Helvyx (ou par le bouton ntfy) crée **une nouvelle tâche** avec la date suivante. Elle est
  manuelle, sans lien avec la source ni l'événement ; la liste de contrôle est recopiée, décochée.
  Une case cochée dans la note source termine la tâche sans créer la suivante.
- `from = "due"` compte depuis l'échéance et saute les dates déjà passées ;
  `from = "completion"` compte depuis le jour où la tâche est terminée.
- Avec `from = "due"`, une règle mensuelle garde son jour visé (`month_day`) : le 31 devient le dernier jour
  d'un mois court, puis revient au 31.
- Rouvrir l'ancienne tâche ne supprime pas la nouvelle.

## Ajout rapide

Le titre est lu comme une phrase, en français ou en anglais, par un seul code : `crates/server/src/quick_add.rs`.
`POST /api/quick-add/preview` dit comment il se lit, sans rien enregistrer ; `POST /api/quick-add` enregistre.
Les dates sont celles de `calendar.timezone`. Phrases et résultats attendus : `scripts/quick-add-cases.json`.
Le panneau, lui, enregistre l'heure dans le fuseau du navigateur : seul le jour est lu dans `calendar.timezone`.

- Une plage d'heures (« 14h-16h ») donne un événement ([events.md](events.md#ajout-rapide)), tout le reste une tâche.
- `!1`, `!!`, « urgent » et un « ! » seul : très importante ; `!2` : importante ; `!3` : basse. `#mot` : étiquette.
- Aucun mot ne se perd : ce qu'aucun champ ne garde reste dans le titre (« Appel 14h 15h » : « Appel 15h »).
  Un jour de la semaine sort du titre s'il est la date enregistrée ou s'il touche une date écrite (« mercredi 5 mai ») ;
  « ce soir », si l'heure enregistrée est à partir de 18 h ; un « A » majuscule avant une heure, au début du titre seulement,
  ou entre deux heures (« Cours 14h A 16h » : 14 h à 16 h). Un petit mot (« le », « de », « à », « vers ») avant une étiquette ou une priorité reste.
  Une tâche n'a qu'une heure : la fin d'une plage est dite dans son titre, « (jusqu’à 16 h) ».
- Une date qui n'existe pas (« 31 février ») reste dans le titre : la tâche n'a ni date, ni heure, ni répétition.
- Dans le panneau, ce qui est choisi à la main gagne sur le titre : les mots du champ remplacé restent alors dans le titre. Ajouter attend que le titre du moment soit lu.

## Notifications d'une tâche

Seules les tâches `open` reçoivent les rappels automatiques (`lead_days`, 7, 3 et 1 jours par défaut ; jour même,
`task_lead_minutes` avant une échéance avec heure (30 min par défaut), échéance dépassée depuis
7 jours au plus). Une tâche `late` ne reçoit que le
rappel demandé. Une tâche importée avec une échéance déjà passée ne déclenche pas
« En retard ». « Me rappeler » sur une tâche `open` ne suspend pas ces rappels automatiques.
`tasks_enabled = false` arrête les rappels automatiques des tâches, sans toucher à ceux des événements, et retire ceux qui
attendent. Un « Me rappeler » part quand même.

Un rappel en attente ne montre jamais un ancien titre, une ancienne description, une ancienne salle ou une ancienne
heure, que le changement vienne de la page, de l'API ou d'une synchro, et même s'il attend la fin des heures calmes ou
un nouvel essai. Il est mis en file seulement si la ligne est encore celle que le passage a lue (`xmin`), avec une
empreinte de ce qu'il montre, texte de l'élément source compris (`notifications.actions`). Il est réservé seulement si
la tâche est toujours active, ou l'événement visible, et si l'empreinte est la même. Sinon il est retiré de la file
(`drop_outdated()`) et le passage suivant décide de nouveau. Un « Me rappeler » retiré ainsi rend son heure à la tâche
(`remind_at`) ; un « Rappeler 10 min » est réécrit. Une synchro qui ne change rien de montré ne retire rien. Aucun
verrou n'est gardé pendant l'envoi.

Le résumé du matin est réécrit juste avant son envoi : il montre l'état du moment, pas celui de sa mise en file.
S'il n'a plus aucune ligne, il n'est pas envoyé (`skipped`) et la journée n'en reçoit pas d'autre (#194).
Un résumé du soir retenu par les heures calmes part le matin. Si plusieurs attendent, seul le plus récent part.

Clé de dédup du retard : `task:<id>:<AAAA-MM-JJTHH:MM:SS+00:00>:overdue` (`overdue_key()`,
`crates/ingest/src/reminders.rs`). Ne pas changer ce format : les clés déjà en
base empêchent un second envoi. L'envoi est décrit dans
[ARCHITECTURE.md](../comprendre/ARCHITECTURE.md#notifications).
