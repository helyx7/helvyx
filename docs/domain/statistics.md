# Statistiques

Les mots sont définis dans [GLOSSARY.md](../GLOSSARY.md). Code : `crates/core/src/stats.rs` (tous les calculs),
`GET /api/stats` (`crates/server/src/lib.rs`), `crates/server/assets/js/stats.js` (page) et `dayBars` dans
`today.js` (« Sept derniers jours », « Last seven days »). Rien n'est stocké : chaque chiffre est calculé à la demande.

## Règles

1. **Une période pour toute la page** : `?period=7d`, `30d` (par défaut) ou `12w`. Une autre valeur donne une erreur 400.
   Le choix est gardé par appareil (`helvyx-stats-period`).
2. Une période compte des jours entiers dans le fuseau `calendar.timezone`, **premier et dernier jour compris**. Le
   dernier est aujourd'hui : 7, 30 ou 84 jours.
3. Un chiffre sur des jours porte ses dates : `{"value": 12, "from": "2026-12-21", "to": "2026-12-27"}`. Un chiffre « en
   ce moment » porte son instant : `{"value": 3, "at": "2026-12-27T10:00:00Z"}`.
4. Les tâches **terminées** (rangées au jour où elles sont finies) et les tâches **à rendre** (rangées au jour de leur
   échéance) sont deux ensembles différents. On ne les soustrait jamais.
5. Une tâche a un seul état par chiffre : terminées = à l'heure + après l'échéance + sans échéance.
6. Un chiffre apparaît une seule fois sur la page. Le rouge est réservé à « En retard » (« Overdue »).
7. Une tâche à la corbeille, retirée (`dismissed`) ou supprimée pour de bon n'est dans aucun chiffre.

## Est-ce que je suis à l'heure ?

`punctuality` dans l'API. Tous ces chiffres portent sur la période choisie.

| Chiffre | Question | Définition | Limites |
|---|---|---|---|
| Terminées (`finished`) | Combien ai-je fini ? | tâches `done` dont `done_at` est dans la période | une tâche rouverte perd sa date et n'est plus comptée |
| à l'heure (`on_time`) | Combien à temps ? | terminées au plus tard à l'échéance ; sans heure, au plus tard le jour de l'échéance | c'est l'échéance actuelle : une date repoussée avant de finir compte comme à l'heure |
| après l'échéance (`late`) | Combien trop tard ? | terminées après l'échéance, selon la même règle | rien à voir avec le statut `late` |
| sans échéance (`no_due`) | Combien sans date ? | terminées sans `due_at` | ni à l'heure, ni trop tard |
| À l'heure en % (`on_time_rate`) | Suis-je ponctuel ? | à l'heure ÷ (à l'heure + après l'échéance), arrondi à l'unité | vide sous 5 tâches terminées avec une échéance (`min_sample`) |
| Délai moyen (`average_delay_days`) | De combien suis-je en avance ou en retard ? | moyenne de « fin − échéance » en jours ; écart exact avec une heure, jours du calendrier sans heure ; positif = après | vide sous 5 tâches ; une seule tâche très en retard pèse lourd |
| Régularité (`active_days`) | Est-ce que j'avance chaque jour ? | nombre de jours avec au moins une tâche terminée | ne dit pas combien ce jour-là |
| Terminées par jour (`days`) | Quand ai-je fini ? | les trois états, un jour par ligne | sur 12 semaines, la page groupe par sept jours ; le dernier groupe finit aujourd'hui |

« Sept derniers jours » (« Last seven days »), dans Aujourd'hui, lit les mêmes `days` avec `period=7d`.

## Qu'est-ce qui arrive ?

`coming` dans l'API. Ces chiffres ne dépendent pas de la période choisie.

| Chiffre | Question | Définition | Période | Limites |
|---|---|---|---|---|
| En retard (`overdue`) | Qu'est-ce que j'ai laissé passer ? | tâches `open` ou `late` avec `due_at` avant maintenant | en ce moment | compte aussi une tâche dont le rappel est reporté, qu'Aujourd'hui cache jusqu'au rappel : son échéance est passée |
| À faire (`open`) | Combien me reste-t-il ? | toutes les tâches `open` ou `late`, retards compris | en ce moment | compte aussi les tâches sans échéance |
| Échéances (`due`, `days[].due`) | Que dois-je rendre, et quand ? | tâches `open` ou `late` dont l'échéance est à venir | 7 jours, aujourd'hui compris | une échéance d'aujourd'hui déjà passée est « En retard », pas ici ; la prochaine tâche d'une répétition n'existe pas encore |
| Heures prévues (`hours`, `days[].hours`) | Quels jours sont chargés ? | durée des événements, comme ci-dessous | 7 jours, aujourd'hui entier | mêmes limites que ci-dessous |

## Où passe mon temps ?

`time` dans l'API. Ces chiffres portent sur la période choisie.

| Chiffre | Question | Définition | Limites |
|---|---|---|---|
| Heures prévues par module (`modules`) | Quel cours prend mes heures ? | durée des événements avec un début et une fin, coupée à chaque minuit ; module reconnu dans le titre, sinon catégorie, sinon « Sans module » | heures de l'agenda, pas du temps mesuré ; aujourd'hui compte en entier ; deux événements en même temps comptent deux fois ; pas de journée entière ni d'événement masqué |
| Tâches terminées par catégorie (`categories`) | Sur quoi ai-je avancé ? | les « Terminées », par catégorie | un nombre de tâches, pas une durée ; catégorie actuelle de la tâche |

- Les événements **archivés comptent** : Helvyx archive seul un événement passé après `past_event_days` ([trash.md](trash.md#délais)).
- Une occurrence garde son heure locale de fin, comme dans l'Agenda : de 22 h à 6 h, il y a 9 heures la nuit d'octobre où l'on recule l'heure, 7 en mars.
- `unread_series` compte les séries dont la répétition ne se lit pas en entier (règle inconnue, dates ajoutées une à
  une). Ce qui se lit compte : la première date, et les suivantes si la règle est connue. La page dit qu'il manque des heures.
- La page montre jusqu'à neuf lignes par liste. À partir de dix, elle montre les huit premières, puis la somme des autres.

## Les sources

`sources.in_error` : sources actives dont la dernière synchro a échoué, en ce moment. Une ligne sous les trois questions
mène à Réglages, où se trouve le détail. Les imports et la taille de la bibliothèque ne répondent à aucune des trois
questions : ils ne sont plus sur cette page.
