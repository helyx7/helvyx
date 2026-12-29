# Journal des modifications

Les versions suivent `X.Y.Z.W` (voir [docs/guides/VERSIONS.md](docs/guides/VERSIONS.md)). Les plus récentes
sont en haut.

## [0.5.9.0] - 2026-12-29

**Version**: +0.0.1.0, an open event says what changes elsewhere.

Nothing to do before you update.

- **Event panel**: when an event changes in another tab, on the phone or by a sync while its panel is open, the panel takes the new values at once and says so. What you are typing stays.
- **Save** sends only the parts you changed. When the same part changed on both sides, you see it first; a second Save keeps your version. Before, Save overwrote the other change without a word.
- **For programs**: `GET /api/events/{id}` gives a `version`. Send it back as `base_version` with `PATCH`, and an old version is refused with 409. Without it, nothing changes for them.
- **PWA cache**: `helvyx-shell-v53`.

**Coming soon**: hours of the panel in the time zone of the hub, also when you travel.

## [0.5.8.10] - 2026-12-29

**Version**: +0.0.0.1, note lines with the same title keep their own tasks.

Nothing to do before you update.

- **Two lines with the same title**, for example two "Report" on different days: when you change only their priorities, each task keeps its own day. Before, they could swap, or both land on the same day.
- **A finished task stays finished on its own day.** An open line with the same title on another day is a new task. Before, it could go onto the finished one, and you never saw it. One case is left: a line that loses its date, is synced, and gets a new date.
- Not repaired, because the note itself does not say which line is which: two lines with the same title on the same day, and two lines both moved by exactly the days between them.

**Coming soon**: an event that changes elsewhere while its panel is open.

## [0.5.8.9] - 2026-12-29

**Version**: +0.0.0.1, a rare repair of reminders.

Nothing to do before you update.

- **Reminders**: when you moved a date, took it back and then snoozed the task, all while its reminder was being sent and the send failed, the same reminder came again. The snooze is now the last word (#198).

This case was found by a model checker that tries every order of events, not by a user.

**Coming soon**: two lines of a note with the same title that never swap their tasks.

## [0.5.8.8] - 2026-12-29

**Version**: +0.0.0.1, safer updates: a backup first, and a described way back.

**Before you update**

- `scripts/update.sh`, for a hub on your own computer, now makes a backup before it installs, and stops when that fails. It needs `pg_dump`, from the PostgreSQL client. `HELVYX_NO_BACKUP=1` updates without one.

**What changed**

- **SERVER.md** says how to go back to the version before an update: the program and the database together.
- **DOCKER.md**: the update takes a fresh Rust image, because an old one no longer compiles Helvyx since 0.5.7.2.
- **Widget**, forgotten in the text of 0.5.5.0: install the new `helvyx` on the computer with the bar first, then replace the script.

**Coming soon**: an event that changes elsewhere while its panel is open.

## [0.5.8.7] - 2026-12-29

**Version**: +0.0.0.1, a repair of the event panel.

Nothing to do before you update.

- **Event panel**: Save keeps a colour that is not one of the six swatches. Before, it was erased without a word. The colour of the event is now a swatch of its own.
- **PWA cache**: `helvyx-shell-v52`.

**Coming soon**: an event that changes elsewhere while its panel is open.

## [0.5.8.6] - 2026-12-29

**Version**: +0.0.0.1, a faster search for words with a sign.

**Before you update**

- Migration 0021 builds eight indexes: 7 to 9 seconds for 20,000 items, and about 10 % more disk. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What changed**

- **Search**: a word with a sign (`doc-32`, `INF-204`, `b204.pdf`) is found 8 to 100 times faster with a lot of data, with the same results. With 20,000 items, `doc-32` goes from 2.2 to 0.15 seconds.
- The inbox is archived in passes of 5,000 items, so a very large one no longer needs one long step.

**Known limit**: a text without two letters or digits together, such as `C++`, is as slow as before.

**Coming soon**: an event that keeps its own colour.

## [0.5.8.5] - 2026-12-29

**Version**: +0.0.0.1, repairs of the event panel.

Nothing to do before you update.

- **Event panel**: changes closed without Save come back when the event is opened again, with "Drop my changes". What changed elsewhere in the meantime is shown (#195).
- **Hours**: Save refuses a date or an hour that is only half typed. Before, a half-typed end hour erased the end of the event (#195).
- **Tasks**: a date typed beside the list stays after an Undo or a refusal (#197).
- **Clock**: AM and PM are never cut in the hours of an event, and a 24-hour clock can be read at 320 px (#191).
- **PWA cache**: `helvyx-shell-v51`.

**Coming soon**: a faster search for words such as `doc-32`, and an event that keeps its own colour.

## [0.5.8.4] - 2026-12-29

**Version**: +0.0.0.1, an internal change: labels are read faster and checked.

**Before you update**

- Migration 0020 runs in a moment. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What changed**

- Filters and counts by label or tag are faster (#165).
- A damaged list of labels is refused in events and items too; damaged ones become empty at the update (#165).

**Coming soon**: an event panel that never loses a change.

## [0.5.8.3] - 2026-12-29

**Version**: +0.0.0.1, a repair of reminders, and the rules of tasks in one place.

Nothing to do before you update.

- A reminder whose send fails no longer comes back after you snoozed, cancelled, moved or finished the task, or removed the reminders of the event (#198).
- **Inside**: the rules of a task action live in one module without web or database code (#84). 109 rules of the documents were compared with the code, 13 corrected (#83).

**Coming soon**: faster filters by label.

## [0.5.8.2] - 2026-12-29

**Version**: +0.0.0.1, repairs of tasks from notes.

**Before you update**

- Migration 0019 runs in a moment. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What changed**

- A line whose date and priority change in one edit stays the same task, when no other line can be meant (#199).
- "Missing from its note" is a state of the task, in the language of the page, and no longer a French label. It cannot be used as a filter any more. "In progress" and "forwarded" follow the language of the hub (#196).
- The next task of a repeated one may still carry the old label "absente de la note": remove it by hand.
- **PWA cache**: `helvyx-shell-v50`.

**Coming soon**: reminders that stay quiet after a snooze.

## [0.5.8.1] - 2026-12-29

**Version**: +0.0.0.1, repairs of the morning digest.

Nothing to do before you update.

- The morning digest shows the state of the moment it is sent. It is not sent when nothing is left (#194).
- When several digests wait, only the newest goes out (#194).
- On an English hub, the button of a test push and of a digest sent by hand says "Open".

**Coming soon**: repairs of tasks from notes.

## [0.5.8.0] - 2026-12-29

**Version**: +0.0.1.0, a new feature: the search reads PDF files.

**Before you update**

- Install `pdftotext` on the server: package `poppler-utils` on Debian and Ubuntu, `poppler` on Arch. It is already in the Docker image. Without it nothing breaks: a PDF is found by its title only, and `helvyx doctor` says so.

**What is new**

- **Search finds a PDF of a local folder by the words in it**, labelled "Found in the text". PDF files imported before are read up to 50 at each sync (#128).
- `pdftotext` runs in its own process, with limits on memory, time and size. A slow or damaged PDF does not delay the other sources. A reading stopped by a busy computer is tried three times (#128).

**Known limit**: encrypted, damaged and scanned files stay without text.

**Coming soon**: repairs of the morning digest and of tasks from notes.

## [0.5.7.2] - 2026-12-29

**Version**: +0.0.0.1, an internal change: safer dependencies.

**Before you update**

- Helvyx is now compiled with Rust 1.94 or later. With rustup, the server fetches the right version by itself. Rustup 1.28.0 does not: run `rustup self update` first.

**What changed**

- **Security**: sqlx 0.9.1. `cargo audit` reports no known vulnerability any more (#166, #162).

**Coming soon**: the text of PDF files in the search.

## [0.5.7.1] - 2026-12-29

**Version**: +0.0.0.1, an internal change: types of columns in the database.

The page and the answers of the API do not change.

**Before you update**

- Migration 0018 turns the yes/no columns of tasks and events into real booleans, in a few seconds. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What changed**

- **Database**: a value that is neither yes nor no is refused (#135).

**Coming soon**: no known vulnerability in the dependencies.

## [0.5.7.0] - 2026-12-29

**Version**: +0.0.1.0, a new feature: the search knows English word forms.

**Before you update**

- Migration 0017 computes the search columns again, so the first start is longer: about 1 minute for 20,000 items and 3,000 notes. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What is new**

- **Search**: English word forms are found as well as French ones ("company" finds "companies"), and English small words are ignored. When the two languages disagree, the French meaning wins (#163).

**Known limit**: a word in `-ing` or `-ed` can also find a French word with the same beginning. ADR-024 gives the cases.

**Coming soon**: a stricter database, and no known vulnerability in the dependencies.

## [0.5.6.0] - 2026-12-29

**Version**: +0.0.1.0, a new feature: more repeat rules and extra dates are read.

**Before you update**

- The first start adds one column, `events.rdates` (migration 0016). An older version cannot open the database afterwards: going back needs the backup made before the update.

**What is new**

- **Repeated events**: Helvyx now reads working days written as a daily rule, days counted from the end of the month, lists such as the 1st and 15th or the 1st and 3rd Monday, and extra dates given one by one (RDATE). They show in the Agenda, the reminders, the morning digest, the statistics and the exported calendar (#143).
- A repeat that Helvyx still cannot read keeps its warning (#143).

**Known limit**: a series that starts between 02:00 and 03:00 on the night the clocks go back, in the second of the two hours, is exported one hour early.

**Coming soon**: a search that knows English word forms.

## [0.5.5.2] - 2026-12-29

**Version**: +0.0.0.1, repairs of the everyday path: nothing typed or clicked is lost.

Nothing to do before you update.

**Nothing typed is lost**

- A tick in the checklist of a task counts while another one is being saved, and the words typed for the next item stay.
- Words typed while the page refreshes are no longer erased.
- A due date typed by keyboard is saved once, when it is complete. Closing the sheet in the middle keeps the old date. A date the server refuses says so, even after the sheet is closed.

**Moving in the page**

- Back finds the place in the page again, also when a sync arrives. Scrolling during a refresh no longer jumps back.
- By keyboard, a decision leads to the same button of the next task or past event. A key held down decides one only.
- **Statistics**: the last bar is read at once. The mouse, or a finger that slides over the chart, reads the others.
- **PWA cache**: `helvyx-shell-v49`.

**Coming soon**: repeated events with more rules.

## [0.5.5.1] - 2026-12-29

**Version**: +0.0.0.1, repairs of labels, large screens and words.

Nothing to do before you update.

- A label that stretches no longer covers its neighbour. Without room, the name is a tooltip (#184).
- From 2400 px, all texts are larger, not only the list of tasks (#184).
- **Acid style**: on the login page, long dates are no longer cut and the title stays inside its panel (#184).
- **English hub**: the conflict copy is named "my version", and new tasks from notes get "School" and "due". Existing tasks keep their words (#186).
- **PWA cache**: `helvyx-shell-v48`.

**Coming soon**: no typed word lost while the page saves.

## [0.5.5.0] - 2026-12-29

**Version**: +0.0.1.0, a new command: `helvyx widget`.

**Before you update**

- The Python script of the desktop widget is gone. Replace `~/.local/bin/helvyx-widget` with the two-line script of `docs/guides/WIDGET.md`. The widget speaks English by default: add `lang = fr` to `widget.conf` for French.
- A hub behind a private HTTPS authority cannot be read by the widget: only public certificates are trusted.

**What is new**

- **Widget**: `helvyx widget` prints today's tasks and events for Waybar and SwiftBar, `helvyx widget --panel` for Noctalia. Python is no longer needed (#93).

**Coming soon**: repairs of the interface.

## [0.5.4.0] - 2026-12-29

**Version**: +0.0.1.0, a new command: `helvyx token`.

Nothing to do before you update.

- **Tokens**: `helvyx token calendar` and `helvyx token ntfy` manage the two tokens, in English and French. A token between single quotes is found too (#136).
- `scripts/calendar-token.sh` and `scripts/ntfy-token.sh` only call this command and go in a later release (#136).
- `helvyx token ntfy revoke` also empties the token of `config.toml`, and says so when something is left (#136).

**Coming soon**: the desktop widget as a command of the program.

## [0.5.3.0] - 2026-12-29

**Version**: +0.0.1.0, new features of the "New" panel and the Agenda.

Nothing to do before you update.

- **The "New" panel** keeps what was typed when it closes by Escape, Back or a click beside it. The next "New" shows it again, with "Clear the form".
- **Agenda**: the key `N` opens "New" on Event. A click on an empty hour in Day, or on the empty part of a day in Week, starts an event there.
- "Synced (calendrier)" is translated.
- **PWA cache**: `helvyx-shell-v47`.

**Coming soon**: the tokens and the desktop widget as commands of the program.

## [0.5.2.1] - 2026-12-29

**Version**: +0.0.0.1, a repair of the quick add.

Nothing to do before you update.

- **No word is lost**: what no field saves (a second date or hour, a tag or a level on an event, the end of a range on a task) stays in the title (#136).
- A repeat that does not fall on the chosen day stays in the title of the event, instead of repeating on another day (#136).
- **PWA cache**: `helvyx-shell-v46`.

**Coming soon**: a "New" panel that keeps your text.

## [0.5.2.0] - 2026-12-29

**Version**: +0.0.1.0, a new feature: one quick add for the whole hub.

Nothing to do before you update.

- **Quick add**: the server alone reads the title, so the preview shows exactly what is saved (#136).
- A range of hours such as `14h-16h` makes an event, and a lone `!` means very important (#136).
- **PWA cache**: `helvyx-shell-v45`.

**Coming soon**: a quick add that loses no word.

## [0.5.1.0] - 2026-12-29

**Version**: +0.0.1.0, a new feature: the history of notes.

**Before you update**

- The first start adds one table, `note_versions` (migration 0015). Your notes do not change. An older version cannot open the database afterwards: going back needs the backup made before the update.

**What is new**

- **History of notes**: a note keeps its text from before each writing session, one version per 10 minutes at most. The details of the note open the history: read an old text, bring it back, or delete it permanently (#181).
- **Deleted notes** wait 180 days in the Trash and come back from there, with their pin and their links (#181).
- **Limits**: 50 versions per note, kept 180 days. They are also in your backups. A version or a whole history can be deleted for ever.
- **PWA cache**: `helvyx-shell-v44`.

**Coming soon**: one quick add for the whole hub.

## [0.5.0.3] - 2026-12-29

**Version**: +0.0.0.1, an internal change: how versions are numbered, and two tests.

Nothing to do before you update. Helvyx itself does not change.

- **Versions** go up by small steps only: `+0.0.0.1` for a repair or an internal change, `+0.0.1.0` for a new feature. One version for each thing, and its section says why.
- Two tests no longer depend on the hour of the day.

**Coming soon**: a history for notes.

## [0.5.0.2] - 2026-12-28

A version of repairs. Nothing to do before you update.

- **Reminders**: a waiting reminder always shows the current title, description, room and time. One that you cancel stays cancelled, and a "Remind me" is no longer lost when its task changes (#188).
- **Security**: a faulty `config.toml` gives the path and the line, never the text, which could hold a token.
- **Search**: the mouse wheel moves the rows of filters sideways (#188).
- **Restore check**: an update keeps the weekly check off when you turned it off, and turns it on after an unfinished installation (#188).
- **New Docker installs**: PostgreSQL data checksums are on, so a damaged page is noticed. `SERVER.md` and `DOCKER.md` say how to turn them on for an existing hub (#182).
- **Release**: `scripts/release.sh` stops when the version is not ready on GitHub: branch, commit, changelog, checks, open pull requests (#187).
- **PWA cache**: `helvyx-shell-v43`.

**Coming soon**: a history for notes, one quick add for the whole hub, repeated events with more rules, and a search that knows English word forms.

## [0.5.0.1] - 2026-12-27

**Before you update**

- An existing French hub becomes English. For the server messages, set `lang = "fr"` in `config.toml` and restart. For the page, choose Français on the sign-in page or in Settings > General, on each device that had not chosen a language.
- A hub that still uses SQLite must first go through `v0.4.1.3`, the last version that can import its data. This version refuses to start on an empty PostgreSQL database beside an old `helvyx.db`.

**The new interface**

- **Styles**: two new red styles, **Retro-futurism** (default) and **Acid graphics**, each in Black, White or Automatic. The menu is in the header, under More on a phone, and in Settings. They replace the Almanach look; a device keeps its choice of Black, White or Automatic.
- **Notes & Docs**: three panels (the list, the text, the details). The side panels roll away and keep their state on the device, and the filters sit behind one button that counts them.
- **Statistics**: written again around one period (7 days, 30 days or 12 weeks), with each figure defined in `docs/domain/statistics.md`. A task finished early no longer hides another one due that day, an event over midnight is shared between its two days, and archived events still count.
- **Movement**: one set of rules for every page. Days, weeks and periods slide, buttons press and stretch to show their name, and panels open in the middle over a blurred page. No red flash, and nothing moves when reduced motion is on.
- **Undo**: one compact bar, also with `Ctrl+Z` and a swipe down on a phone. Its time stands still under the pointer, several tasks finished in a row come back together, and nothing is lost when the page closes.
- **Icons**: one family, drawn again on one grid.
- **New panel**: the title of an event is read like the one of a task, such as `Lunch tomorrow 12:30 to 13:30`, and what is picked by hand wins. Enter in the title saves. The categories offered are those of the hub.
- **Trash**: finished and removed tasks are there at once. A deleted note does not go there: it is gone for good, and the page says so.

**Language**

- **English by default**: the page, the server messages, the reminders and `doctor`. French stays complete.
- **Quick add**: reads English and French, whatever the language of the page.
- **First categories**: a new hub gets them in the language of the server. Existing categories are never renamed.

**Under the hood**

- **SQLite removed**: the importer (`helvyx db import-sqlite`), its old migrations and its library are gone.
- **PWA cache**: `helvyx-shell-v42`.

## [0.5.0.0] - 2026-12-27

Published too early, without the new interface.

- **Search**: filters by date, source, category and tag (#164).
- **Repeated events**: a synced series keeps its own time zone (#142). A repeat rule that Helvyx cannot read in full is marked, and its first date still sends a reminder (#143).
- **Database**: migrations 0013 and 0014 add two columns for repeated events.

## [0.4.1.3] - 2026-12-26

- **Search**: Ctrl+K searches inside tasks, notes, documents, events and inbox, and shows the passage found. French small words are ignored, and close titles are proposed after a typing mistake (optional `pg_trgm` extension, inbox not covered). New `GET /api/search`; `GET /api/events` accepts `q`. Migrations 0010 and 0011.
- **Notes & Docs**: the list shows the passage found and marks the words; HTML inside a note stays plain text.
- **Lists**: tasks, notes and inbox accept a `limit` up to 5000 and an `offset`, and return `X-Total-Count` (#146).
- **Past events**: the list, "decide all" and the dashboard count use the same period: 14 days, or longer if the setting says so (#139).
- **Repeated events**: most long series are computed from the requested period, not from their first date (#156).
- **Health**: the report separates OK, damaged and not checked, so `integrity_ok` can be `null`. It also reports invalid indexes and a missing `pg_trgm`.
- **Database**: `sources.enabled` is a real boolean, also in the API (migration 0009, #135). Damaged tag and label lists are refused, and two partial indexes are added (migration 0012). A statement stops after 8 seconds, except migrations.
- **Sync**: a file put back to an earlier content is the current version again; an idle limit on the PostgreSQL server no longer cuts the live refresh; damaged tag and label lists no longer stop a SQLite import.
- **Dependencies**: `cargo audit` goes from 6 vulnerabilities to 2; the last two wait for a newer sqlx (#162).
- **PWA cache**: `helvyx-shell-v39`.

## [0.4.1.2] - 2026-12-25

- **Live refresh (`LISTEN`/`NOTIFY`)**: CLI commands (`sync`, `source add-local`, `source add-ics`, `source remove`) emit `NOTIFY helvyx_refresh` with an empty payload, and `serve` forwards updates to open SSE streams using a dedicated 1-connection listener pool (#133).
- **Office document search**: Local folder ingest extracts bounded plain text from `.docx`, `.xlsx`, `.ods`, and `.csv` documents and excludes binary Office MIME types from raw UTF-8 reading. Legacy `.xls` is safely skipped with a warning and PDF remains title-only (#128).
- **Reminders**: Date-only tasks no longer show `23:59` in any of the four reminder texts (#144); ongoing multi-day and overnight events appear in the daily digest (#145); task descriptions strip Markdown safely after checking secret markers (#155).
- **Accessibility & copy**: Note tabs in Notes & Docs and the event dialog use `aria-controls`, a wrapped `role="tabpanel"` around `<textarea>`, roving `tabindex`, and `ArrowLeft`/`ArrowRight`/`Home`/`End` navigation; `aria-current="true"` moved to focusable buttons in Inbox and Tasks; empty-state titles drop trailing periods, apostrophes are deduplicated, Settings labels use `t()`, and Statistics empty text is updated (#157).
- **PWA cache**: Bumped shell cache from `helvyx-shell-v37` to `helvyx-shell-v38`.
- **Docs & config**: PostgreSQL 17 to 18 upgrade guides in `SERVER.md` and `DOCKER.md` (#134), updated `README.md` search line and `CONTRIBUTING.md` private-words guide (#158), updated `.greptile/config.json` (#31), `MAP.md`, and domain docs.

## [0.4.1.1] - 2026-12-24

- **Database rules**: PostgreSQL refuses unknown states and priorities, and notifications point to real tasks and events. Old invalid values are corrected first. Migration 0008 (#135).
- **API**: `PATCH /api/items/{id}` answers 400 for an unknown status or a priority outside 0 to 3.
- **Reminders**: a task or event deleted for good during the reminder pass no longer stops the other reminders.
- **Weekly restore check**: every Sunday at 02:00, the newest backup is loaded into a separate test database, compared with the live one, and the result is sent. The live database is only read. The timer turns itself on at the update of a system install (#147).
- **Health**: `helvyx doctor` warns when the last restore check failed, is older than 8 days or never ran.
- **Backups**: dumps are compressed with zstd, and older gzip dumps still load; `ANALYZE` runs after a restore.
- **CLI**: `helvyx notify send --quiet`.
- **Pull requests**: design rules, French tone, translations and private data are checked by the CI.

## [0.4.1.0] - 2026-12-24

- **Spacing**: every screen sits on a 4 px scale, and a test keeps it that way (#148).
- **Agenda**: each event shows the colour bar and the name of its calendar; an overlap no longer hides the bar. In Day, titles and hours stay whole in small blocks.
- **Today**: warm Blanc background, soft rounded cards, a compact date and engraving, clean document titles.
- **Pages**: Tasks, Inbox, Notes & Docs, Settings, Trash and the login page are simpler and use wide screens better (#148).
- **Statistics**: one main chart and one band of figures; late tasks are readable without colour (#149).
- **Icons and empty pages**: one set of icons with one stroke; a small engraved drawing on empty Tasks, Inbox, Notes, Trash and the main chart of Statistics (#149).
- **Motion**: a finished task, windows, the Agenda and charts move with a purpose; nothing moves when reduced motion is on (#150).
- **Controls**: fields are 44 px high on wide screens too.
- **Search**: text files are found by their content (#128); a notes search starts with the best match (#132).
- **GitHub and GitLab**: long lists are read page by page, up to ten pages per list (#130).
- **Fixes**: the Tasks panel of Statistics was always empty; an overlap with an event just outside the period is marked, and short Agenda periods load faster (#131); a local folder under a hidden folder is read (#137).
- **Tests**: a spacing check, eight more dialogs, and touch targets at every width.

## [0.4.0.2] - 2026-12-24

- **Search**: common words are found much faster (2.8 s to 17 ms on 2,000 test notes); tasks and documents match words in any order; `100%` and `doc-12` stay literal. Migration 0006.
- **Sync history**: runs older than 90 days are deleted, except the last success and the last error of each source.
- **Events**: the time span is stored and indexed. Migration 0007.
- **Statistics**: three task queries instead of six.
- **Install**: the last `doctor` step of a system install runs as `helvyx`, not `root`.
- **Tests**: PostgreSQL 17 and 18 on every change.
- **Phone**: the item window no longer scrolls sideways; the sort menu of Notes & Docs is 44 px high.
- **README**: in English, with a short summary and new pictures.

## [0.4.0.1] - 2026-12-24

- **Notes & Docs**: documents show a clean title instead of the raw file name, with type, size, date and folder on one line; search, the event and task panels and the item dialog do the same.
- **Documents**: CSV files split into the right columns even with `;` or `,` inside quotes; tables scroll without cutting words; images have an Enlarge button.
- **Agenda**: events that overlap have a red edge and an « Overlap » / « Chevauchement » badge in Day, Week and List.
- **Controls**: buttons look the same on every screen and are at least 44 px high.
- **Fixes**: saving a note no longer changes the row of a document with the same number; task filters stay after a resize; multi-day events show in Today; a refused sync setting no longer looks switched on.

## [0.4.0.0] - 2026-12-23

- **Français et anglais** : la page existe dans les deux langues, au choix dans Réglages › Apparence. Les messages du serveur et la saisie de l’ajout rapide restent en français.
- **Toute la largeur** : la page va d’un bord à l’autre ; les réglages utilisent toute la place.
- **GitHub et GitLab** : les tickets et demandes qui te sont assignés, en lecture seule ; « Remplacer le jeton » quand il expire.
- **JSON Feed** : un lien RSS l’accepte aussi.
- **Ajouter une source** : la tester avant, et « Trouver mes agendas » pour un compte CalDAV.
- **« Remplacer le lien »** : nouveau bouton pour changer l’adresse d’une source sans la supprimer.
- **Obsidian** : les jours « Prévue le » et « Commence le » sont affichés.
- **Événement dans deux sources** : la première le garde ; un événement créé à la main n’est plus écrasé.
- **Base de données** : migration 0005 (index des durées et du texte sans accents) ; une liste abîmée ne provoque plus d’erreur sur PostgreSQL 18.
- **Sécurité** : l’ancien mot de passe n’ouvre plus de session pendant son changement ; les adresses IPv6 qui mènent à une adresse IPv4 privée sont refusées.
- **Agenda** : un jour chargé reste lisible, au clavier aussi ; une journée entière répétée sans fin reste listée jusqu’à minuit ; quatre points tiennent dans un jour du mois sur petit écran.
- **Ajout rapide** : « pas du tout urgent », « Non, urgent » et « Repas midi 14h30 » sont lus pareil par la page et le serveur.
- **Page en direct** : elle se remet à jour quand le serveur revient, sans recharger en boucle.
- **PostgreSQL (#91)** : la base passe de SQLite à PostgreSQL 16 ou plus récent (ADR-018). **À faire avant la mise à jour** : créer la base, donner son adresse (`secrets/database.env`), puis copier l'ancienne avec `helvyx db import-sqlite` (essai à blanc par défaut). Étapes dans `docs/exploitation/SERVER.md`, « Base de données ». Sur un poste de bureau aussi : l’ancien `update.sh` ne vérifie pas que cette adresse existe et remplacerait le programme.
- **Dates (#91)** : instants en UTC ; une journée entière garde sa date même si le fuseau change.
- **Sauvegarde (#91)** : `backup.sh` utilise `pg_dump` ; `restore-db.sh` remet une copie ; `helvyx doctor` signale l'absence de `pg_dump` et ne compte plus que les copies de la base.
- **`/healthz` (#91)** : répond 503 quand la base ne répond pas ; une mise à jour qui ne peut pas l’utiliser est annulée.
- **Recherche dans l'API** : `q` ignore les accents pour les tâches et les documents ; « echeance » trouve « échéance ».
- **Connexion** : dix essais ratés par minute au plus, et la réponse ne dit plus par son délai si un identifiant existe. Une session ouverte n’est pas touchée.
- **`config.toml`** : à chaque enregistrement, le fichier est fermé aux autres comptes de la machine (il peut contenir le jeton du calendrier).
- **Sujet ntfy** : l’enregistrer dans Réglages n’efface plus `config.toml` quand ce fichier contient une erreur ; Helvyx le dit et ne change rien.

## [0.3.3.1] - 2026-12-23

- **Ajout rapide** : « pas urgent », « non urgent » et « peu urgent » gardent leurs mots et ne donnent plus de priorité.
- **Ajout rapide** : « !1 », « !2 », « !3 » et « urgent » donnent la même priorité depuis la page et depuis un raccourci ; un jour de la semaine vise toujours le prochain, jamais aujourd’hui ; « le 32 du mois » garde ses mots.
- **README** : vues de l’Agenda, widget Noctalia, nouvelle image ; le numéro de version suit la dernière publication.

## [0.3.3.0] - 2026-12-23

- **Agenda, nouvelle présentation** : blocs doux et arrondis, une couleur et un point par agenda, toute la largeur de l’écran, dans les vues Jour, Semaine, Mois et Liste.
- **Vue Jour** : à côté des heures, les journées entières, ce qui est à rendre et la suite.
- **Plusieurs onglets (#113)** : en HTTP simple, un septième onglet se charge ; un onglet caché ferme son flux et se met à jour quand il revient.
- **Couleur turquoise** : choisir cette couleur pour un agenda n’est plus refusé.
- **Changements d’heure** : un événement répété de nuit finit à la bonne heure, et reste affiché jusqu’à sa fin.
- **Événement répété à minuit sans fin** : il apparaît bien sur son jour.
- **Première installation (#106)** : le jeton du calendrier est rangé dans `secrets/` dès le départ ; une installation existante garde le sien.

## [0.3.2.0] - 2026-12-23

- **Notes** : ce que tu écris n’est plus perdu si la page est rechargée, si le navigateur se ferme d’un coup ou si le serveur est coupé ; le texte reste sur l’appareil et part dès que possible.
- **Note modifiée sur deux appareils** : Helvyx le dit et te laisse choisir, garder les deux textes ou prendre l’autre version. Une note sans titre ne s’appelle plus « Sans titre » pour de vrai.
- **« Annuler » avec deux fenêtres** : le message dit toujours si l’action est déjà partie.
- **Synchronisation** : un événement retiré de son agenda reste dans Helvyx si une note ou un document y est lié.
- **Ajout rapide** : « 3 mars 14 h » est lu comme 14 h, plus comme l’année 2014, et « 8h 12 mars » comme le 12 mars à 8 h.
- **Widget** : plugin pour la barre Noctalia, avec un aperçu au survol et un panneau au clic. Guide : `docs/guides/WIDGET.md`.
- **Serveur** : guide de première installation, étape par étape (`docs/exploitation/SERVER.md`).
- **Agenda : vues Mois et Jour (#107)** : le mois en grille, le jour heure par heure ; un événement se voit sur chaque jour qu’il couvre.
- **Ajout rapide (#105)** : « 3 mars 14 personnes » garde ses mots, et une longue ligne ne fige plus la page.
- **Événements après minuit (#104)** : une fin plus tôt que le début veut dire le lendemain, et le formulaire le dit.
- **Brouillon en attente (#108)** : la note ouverte dit qu’un autre texte non enregistré attend, et permet de le voir.
- **Pages plus rapides** : en HTTP simple, la septième page ouverte attendait jusqu’à une minute ; ce n’est plus le cas.
- **Changements d’heure (#109, #110)** : dans une application abonnée au calendrier, un événement répété garde son heure ; une journée entière ne déborde plus sur le lendemain.
- **Calendrier exporté (#112)** : une date déplacée d’une série ne disparaît plus dans les applications abonnées.

## [0.3.1.8] - 2026-12-23

- **Ajout rapide par l’API** : un texte qui finit par « à », « a », « le », « de » ou « vers », comme « Vitamine A », arrêtait tout le serveur et la tâche était perdue. Il est maintenant enregistré en entier. L’ajout depuis la page n’était pas touché.

## [0.3.1.7] - 2026-12-23

- **Tâche cochée** : elle reste cochée même si tu recharges ou fermes la page juste après ; « Annuler » marche toujours.
- **Ajout rapide** : « 1er mars » est compris, une date qui n’existe pas (« 31 février ») est signalée (API : `warning`), et une heure impossible reste dans le titre.
- **Recherche** : avec ou sans accents, et avec n’importe quelle apostrophe, elle trouve la même chose.
- **Boîte de réception au clavier** : `e` et `#` marchent juste après avoir choisi une ligne avec Espace, et le clavier continue sur la ligne suivante.
- **Dossiers** : un fichier de plus de 50 Mo n’est toujours pas importé, mais il est maintenant nommé dans le résultat de la synchronisation, dans Réglages, dans `helvyx doctor` et dans le journal.
- **Widget pour ordinateur (#93)** : les tâches et l’agenda du jour dans la barre Waybar (Linux) ou SwiftBar (macOS). Guide : `docs/guides/WIDGET.md`.
- **Petits défauts** : boutons des événements passés sur les téléphones étroits, « Retirer de Helvyx » aligné dans le menu Plus, « 1 tâche » au singulier.
- **API des notes** : `base_version` permet de refuser l’écrasement d’une note modifiée ailleurs (réponse 409 avec la note actuelle). La page ne s’en sert pas encore.
- **Code** : les nouveaux blocs de la page utilisent Tailwind, sans rien à installer pour compiler Helvyx (ADR-019).

## [0.3.1.6] - 2026-12-22

- **Interface téléphone** : sur petit écran, les rubriques d’Aujourd’hui « Rappels », « Synchronisation », « Sept derniers jours » et « Récemment reçu » deviennent une ligne qui s’ouvre d’un tap ; l’état ouvert ou fermé est gardé sur l’appareil.
- **Nouvelle tâche** : le formulaire monte du bas de l’écran, ses boutons restent toujours atteignables, au-dessus du clavier ; quand le clavier prend la moitié de l’écran, seuls le champ et l’action principale restent.
- **Semaine** : elle commence aujourd’hui sur téléphone ; les jours passés se montrent d’un tap, et les événements passés se replient derrière « Voir les autres ».
- **Boutons plus grands** : dans la fiche d’événement, les boutons mesurent 44 px de haut ou plus, faciles au pouce.
- **Guide « Mettre à jour l’APK »** : comment remplacer l’application Android sans désinstaller l’ancienne.
- **Serveur** : les notes Obsidian du PC arrivent sur le serveur par Syncthing, sans manipulation manuelle (#13).

## [0.3.1.5] - 2026-12-22

- **Nouvelle apparence « Almanach »** : la page prend l’air d’un almanach imprimé, avec une grande date, une gravure qui suit la saison et l’heure, les titres en Playfair et le texte en Libre Franklin.
- **Deux thèmes** : noir et rouge, blanc et rouge, plus un mode automatique qui suit l’appareil ; le choix est conservé par appareil dans les Réglages.
- **Menu dans la page** : une seule ligne sous l’en-tête sur ordinateur, barre plate en bas sur téléphone ; la page s’élargit sur les grands écrans.
- **Sept derniers jours** : des barres à la place des cercles (faites, prévues, en retard).
- **Précédent et Suivant** : les boutons de la souris, les gestes du navigateur et d’Android permettent de passer d’une page à l’autre ; une fenêtre ouverte se ferme d’abord.
- **« Me rappeler » (#78)** : choisir un rappel affiche « Rappel : date » au lieu de « Reportée », car l’échéance ne bouge pas.
- **Nouveau logo** : un H d’imprimerie avec un soleil rouge, dans l’application, les icônes et la bannière.

## [0.3.1.4] - 2026-12-22

- **Mise à jour plus sûre (#34)** : un ancien tag signé republié sous un nom plus récent est refusé ; sur un serveur, la mise à jour manuelle passe aussi par un tag signé.
- **Mots de passe CalDAV et WebDAV (#34)** : gardés dans un fichier privé par source, plus dans la base ; les anciens sont déplacés au démarrage (ADR-017).
- **Sauvegarde locale (#34)** : inclut DavMail et les mots de passe des sources, fichiers privés ; étapes de restauration complétées.
- **Agendas (#34)** : séries mensuelles et annuelles d’Outlook affichées en entier (« 2e mardi », « dernier jour ouvré », chaque année) ; un événement supprimé ou annulé dans un agenda CalDAV disparaît aussi de Helvyx ; DavMail sur la même machine peut être ajouté depuis les Réglages.
- **README et docs** : page publique plus courte, 4 images ; guide pour tester une restauration sans risque ; formulaire de bug sans donnée privée.

## [0.3.1.3] - 2026-12-20

- **Navigation téléphone & responsive (#94)** : bouton « Retour » visible et gestion du geste Retour Android (`history.back()`) sur chaque dialogue, tiroir, note, document et section de réglages ; aucun balayage horizontal ; grille de priorité 2×2 sur téléphones étroits ; vérification Chromium headless `scripts/test-ux.mjs` sur 7 largeurs (320 px à 1920 px).
- **Éditeur unifié tâches / événements & origine** : pastille d'origine (Mail, Moodle, ICS, Obsidian, RSS, Dossier, WebDAV, Manuel) avec fiche de détail de la source ; l'éditeur d'événement partage le même composant que la fiche tâche avec raccourcis rapides de date et de durée (30 min à 2 h) et interrupteur « Journée entière » compact.
- **Interface & glossaire** : bordures pleines sobres à la place des pointillés gris (agenda, états vides, suggestions) ; pastilles « Me rappeler » dans le thème obsidienne/rouge ; cache PWA `helvyx-shell-v26`.
- **Guide de playtest** : `docs/guides/PLAYTEST.md` (installer Helvyx, créer son compte, première source, téléphone, retour de test).

## [0.3.1.2] - 2026-12-20

- **Création du premier compte (`/setup`)** : au premier lancement sans compte, `/` redirige vers « Créer un compte » (identifiant sans espace ≤ 64 car., mot de passe ≥ 10 car., création atomique SQLite, session ouverte tout de suite, page fermée définitivement ensuite). Guide mis à jour dans `docs/guides/SOURCES-GUIDE.md`.

## [0.3.1.1] - 2026-12-20

- **Échéance suivie de la source (#81)** : une date changée par Moodle, l’ICS ou un mail met à jour la tâche tant que tu n’as pas changé la date toi-même ; modifier le titre, la priorité, la catégorie ou les étiquettes ne bloque plus la date ; une prolongation fait sortir une tâche « en retard » ; un changement ignoré revient dans la Boîte de réception. Migration `0023_task_source_due.sql` (`tasks.source_due_at`), ADR-016.
- **« Me rappeler » et « Changer l’échéance » (#78)** : deux mots distincts dans la doc et le glossaire ; un rappel ne change jamais l’échéance (test sur la vraie action).

## [0.3.1.0] - 2026-12-20

- **Palette Signal Red pure** : rouge signal pur sur noir obsidienne, sans accents orange ni jaune, contraste AA du bouton principal `.btn-primary`.
- **Barre latérale PC repliable** : bouton `#sidebarToggle` et accès rapide à l’Assistant sources.
- **Menu téléphone** : `#moreDialog` groupé en grille avec actions rapides.
- **Réglages** : onglets avec icônes et pastille glissante horizontale sur mobile.
- **Menus & PWA** : menus ··· givrés anti-débordement, cartes `.rollmenu`, cache PWA `helvyx-shell-v25`.

## [0.3.0.0] - 2026-12-20

- **Thème Heat/Ember** : rouge, orange et jaune sur noir obsidienne.
- **Interface tactile** : surfaces modernes aux coins adoucis et pastilles actives glissantes (`.glider`).
- **Recherche universelle** : bouton de recherche en haut du menu sur PC et dans la barre du haut sur téléphone (`#mobileSearchBtn`), palette de commandes universelle avec 5 onglets de filtre.
- **Téléphone** : dock flottant en verre dépoli, bouton « Nouveau » (`#mobileAddBtn`) dans la barre du haut à la place de `.quick-fab`.
- **Accessibilité & PWA** : bordures et contours de champs chauds conformes au contraste WCAG, cache PWA `helvyx-shell-v24`.

## 0.2.0.0 — Espace Notes & Docs unifié, mouvement fluide, sources multiples et assistant

- **Espace unifié** : Notes et Documents fusionnés dans une vue Obsidian commune (Notes & Docs) avec motifs discrets par catégorie, table YAML, encadrés, rétroliens cliquables et blocs de code avec bouton Copier.
- **Liens complets** : liens directs événement / document / note (migration 0022), pastilles cliquables et aperçu Markdown dans les événements.
- **Mouvement & ergonomie** : transitions fluides normales (150/230/280/190 ms) et menus déroulants .rollmenu animés (respect strict de la réduction des mouvements), délai de 30 s entre deux rechargements sur PC et téléphone, libellés universels.
- **Sources & assistant** : nouveaux connecteurs RSS/Atom, CalDAV, WebDAV et amélioration ICS (webcal://, retry), route de test de source POST /api/sources/test, assistant d’installation guidé multi-fournisseurs (Obsidian, Outlook, Google Calendar, Gmail, iCloud, Proton, Moodle, DavMail, Nextcloud/WebDAV, RSS), guide docs/guides/SOURCES-GUIDE.md, cache PWA v23.

## 0.1.0.4 — Interface PC/téléphone, mouvement sobre et Markdown

- **Téléphone** : tâches d’Aujourd’hui au-dessus de la ligne de flottaison, menu « Plus » en feuille basse avec poignée et fermeture au glissement, barre d’onglet actif rouge 2 px sans fond gris, bouton '+' escamotable, synchro rapide dans la barre du haut, thème PWA '#000000', raccourcis et cache 'v22'.
- **Mouvement** : système Astryx sobre (crisp, tempo 0.85, sans rebond), transitions d’ouverture/fermeture des dialogues et tiroirs, barre de compte à rebours sur « Annuler », respect strict de la réduction des mouvements.
- **Markdown** : descriptions rendues proprement en Markdown, aperçus sans syntaxe brute, bascule Lire / Modifier dans la fiche tâche, tableaux défilants sur téléphone.

## 0.1.0.3 — Nouveau logo Helix H et interface affinée

- **Identité** : nouveau logo géométrique Helix H (favicon, icônes PWA, bannière GitHub).
- **Interface** : retouches visuelles du thème rouge/noir (contraste, cartes, barre active), correctif du débordement mobile sur Aujourd’hui, badge de version en direct dans le menu et les réglages, cache PWA mis à jour.

## 0.1.0.2 — Statuts et logique des tâches

- Les statuts et transitions des tâches sont centralisés dans `core::task` (`TaskStatus`, diagramme et invariants dans `docs/domain/tasks.md`), sans changement de comportement.
- Les calculs de report (`Snooze`, `postponed_due`, `add_local_day`) vivent dans `core::task` avec tests dédiés (400 tests verts).
- Restauration et suppression définitive de la corbeille exécutées en transaction atomique (`BEGIN IMMEDIATE`).

## 0.1.0.1 — Corrections des tâches et de l’interface

### Tâches

- Après un report de rappel, le message affiche l’heure du rappel, plus l’échéance.
- Terminer, rouvrir ou changer l’échéance d’une tâche efface son ancien rappel.
- Donner une heure précise à une tâche « toute la journée » retire bien ce réglage.
- Une tâche à la corbeille ne peut plus être modifiée ni rouverte : il faut d’abord la restaurer.
- Le compteur du menu inclut les tâches gardées en retard.

### Interface

- Sur ordinateur, une partie du nouveau look ne s’appliquait pas (filtres, agenda, statistiques). C’est réparé.
- **Tâches** : lignes deux fois moins hautes, actions à droite, plus de texte répété.
- **Aujourd’hui** : le prochain cours tient sur une ligne.
- **Agenda** : le titre des échéances se lit sur deux lignes.
- Panneaux et menu en noir neutre, comme le reste du thème.

## 0.1.0.0 — Nouveau look

Nouvelle interface, en thème noir et rouge.

### Nouveautés

- **Aujourd’hui** repensé : compte à rebours LED jusqu’au prochain événement, progression de
  la journée, graphique des 7 derniers jours.
- **Statistiques** : tâches faites par jour, régularité sur 12 semaines, charge par catégorie.
- **Notes** : Markdown rendu dans le thème (encadrés, cases à cocher, tableaux, rétroliens).
- **Palette `Ctrl K`** et raccourcis `?` ; navigation `g` puis une lettre.
- **Clore la journée** : reporte à demain ce qui reste, avec la liste des tâches en retard.
- **Téléphone** : barre du bas, bouton d’ajout, menu « Plus ».

## 0.0.0.1 — 2026-12-14

Première version publique, sous le nom **Helvyx** (ex-Helix).

### Nouveautés

- **Saisie rapide en français** : `demain 16h30 #cours !2`, avec aperçu avant d'enregistrer.
- **Répétitions** : chaque jour, chaque semaine, du lundi au vendredi, le 1er du mois,
  toutes les N semaines.
- **Jetons agents en lecture seule** (`helvyx agent`) : un agent IA peut lire le hub, pas
  l'modifier.
- **Kit DavMail** pour relier Outlook à Helvyx par ICS (`docs/guides/DAVMAIL.md`).
- **Icône de notification ntfy** sur téléphone.
- **Copie hors site** chiffrée des sauvegardes (`scripts/offsite.sh`, restic).
- **Mise à jour signée** : le serveur n'installe que les tags signés à quatre chiffres.
- **Migration** `helix` → `helvyx` en une commande pour une installation existante
  (`scripts/migrate-to-helvyx.sh`).

### Changements

- Nouveau nom, icônes et bannière. La nouvelle interface suit (branche en cours de revue).

### Corrections

- Répétition mensuelle « le 31 » : ramenée au dernier jour des mois plus courts.
- Mise à jour : le binaire est installé par root, une seule exécution à la fois.
- Interface : le message d'annulation (toast) s'affiche au-dessus de tout ; la touche `n` ignore l'aperçu Markdown.
