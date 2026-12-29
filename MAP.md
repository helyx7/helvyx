# MAP — Helvyx
Updated: 2026-12-26 (Wave 6 interface: `w6-*.css`, `motion.js`, PWA cache v37; v0.3.1.7: PC widget, PWA cache v29; v0.3.1.6: phone pass; v0.3.1.5: Almanach look with themes Noir and Blanc, new H mark; v0.3.1.4: signed updates, source passwords in files, CalDAV removals; v0.3.1.3: #81 source dates, first-run `/setup`, #94 responsive + phone Back + shared editor + origin chips, PWA cache v26, migrations up to 0023)

## What it is
Self-hosted personal hub (Rust, axum, PostgreSQL). Pulls Outlook/Teams/SharePoint/Moodle/Obsidian/ICS/local folders into a web dashboard + installable PWA with calendar, documents, notes, tasks and ntfy notifications. UI text in English, or French per device (Settings › General › Language: `languageSwitch()` in `i18n.js`). Full guide: `AGENTS.md`.

## Run / build / test
- check: `cargo check --workspace --all-targets` (must stay silent)
- test: `scripts/test-db.sh start` (throwaway PostgreSQL 17 in docker, port 55432; `HELVYX_TEST_PG=18` for 18), then `cargo test --workspace`
- run (dev): `cargo run -p helvyx-cli -- serve` (http://127.0.0.1:8787) or `npm run helvyx` (http://helvyx.localhost:8790)
- build: `npm run build` = `cargo build --release -p helvyx-cli`
- install as service: `./scripts/install.sh` (user service) or `./scripts/install.sh system` (system service, used on the server)
- other scripts: `scripts/update.sh`, `scripts/backup.sh` (local, `pg_dump`), `scripts/restore-db.sh` (dump back into the database), `scripts/restore-check.sh` (weekly test restore into `helvyx_restore_test`), `scripts/pg-env.sh` (database address to PG* variables), `scripts/offsite.sh` (restic, root unit `helvyx-offsite`), `scripts/first-run.sh`
- readiness: `helvyx doctor`; CI: `.github/workflows/ci.yml`

## Layout
- `crates/core/` — config (TOML + env), PostgreSQL pool (`db.rs`), `stamp.rs` (`timestamptz` read as `…Z` text), `testdb.rs` (one database per test), models, argon2 auth, ICS parser, readiness, `stats.rs` (Statistiques: agrégats de `GET /api/stats`, vue `viewStats` dans `assets/js/stats.js`)
- `crates/core/migrations-pg/` — append-only PostgreSQL schema (never edit an applied file); baseline `0001_init.sql` = SQLite 0023 (ADR-018); `0002_long_keys.sql`, `0003_events_notifs.sql` (event details + task/event notification settings), `0004_obsidian_meta.sql` (planned/start dates + « absente de la note »), `0005_pg_dates_search.sql` (indexes for event spans and for search without accents), `0006_pg_search_indexes.sql` (ranked search: stored `search` columns, ADR-021; indexes for the inbox and `sync_runs`), `0007_pg_event_span.sql` (stored `events.span`, ADR-022), `0008_pg_checks_fks.sql` (CHECK constraints and notification FKs, #135), `0009_pg_sources_boolean.sql` (`sources.enabled` as real boolean, #135), `0010_pg_search_upgrade.sql` (stored `events.search`, `items.search`, task labels in `tasks.search`, title trigram indexes), `0011_pg_search_quality.sql` (French small words, curly apostrophe, `pg_trgm` fallback), `0012_pg_indexes_json_check.sql` (partial `items`/`notes` indexes, JSON array CHECK constraints), `0013_pg_event_timezone.sql` (`events.rrule_tz`: time zone of a synced series), `0014_pg_event_rdate.sql` (`events.has_rdate`: some extra dates are not read), `0015_pg_note_versions.sql` (`note_versions` and its triggers, ADR-023), `0016_pg_event_rdates.sql` (`events.rdates`: extra dates of a series, with their index, #143), `0017_pg_search_english.sql` (English word forms beside the French ones, ADR-024), `0018_pg_task_event_booleans.sql` (flags of tasks and events as real booleans, #135), `0019_pg_missing_label.sql` (takes the old label « absente de la note » off, #196), `0020_pg_json_list_once.sql` (`json_list` parses twice instead of four times, JSON array CHECK on the labels of events and items, ADR-028, #165), `0021_pg_search_written.sql` (trigram indexes for the text searched as written, `fold_list` for labels, ADR-029)
- `crates/ingest/` — sync engine (dedup, blobs, categories); `src/sources/` = one file per source kind + registry (`ics.rs`, `rss.rs`, `caldav.rs`, `caldav_discovery.rs` (finds the calendars of an account from the server address), `webdav.rs`, `local.rs`, `forge.rs` (GitHub / GitLab issues and pull requests, read-only); `obsidian_parse.rs` reads one note's frontmatter/Dataview/tasks/links, shared with `enrichment.rs`; `vault_tasks.rs` turns task lines into tasks and tracks them across syncs); `office_text.rs` extracts bounded plain text from DOCX/XLSX/ODS for search (#128); `pdf_text.rs` runs `pdftotext` in a limited process for the text of PDF files (#128, ADR-025), called after the sources by `Engine::read_pdf_texts` in `lib.rs`, tests `crates/server/tests/pdf_search_api.rs`; `src/dav_secret.rs` = CalDAV/WebDAV passwords in private files (ADR-017); `src/scheduler.rs` = automatic sync loop; `src/reminders.rs` = reminders, digest, dispatcher
- `crates/notify/` — ntfy (JSON, action buttons, token) + desktop + quiet hours
- `crates/server/` — axum API, sessions, SSE, ICS export; `src/setup.rs` + `assets/setup.html` (first-run « Créer un compte » `/setup`, `/api/setup/status`, `POST /api/setup`); `src/tasks.rs`, `src/events.rs` (RRULE occurrences and extra dates; tests `tests/event_rules_api.rs`), `src/trash.rs` (Corbeille, past-events inbox; also trashed inbox items); `src/inbox.rs` (Boîte de réception triage, `/api/inbox`); `src/quick_add.rs` (ajout rapide : phrase française → tâche ou événement, `POST /api/quick-add`, `POST /api/quick-add/preview` qui lit sans rien enregistrer, parseur pur + tests); `src/notes.rs` (Notes: tags, pin, FTS search, `/api/notes/render` preview, section settings; migration 0020; UI = `assets/js/notes.js` (saving, drafts) and `viewKnowledge` in `assets/js/knowledge.js`); `src/search.rs` (unified ranked `GET /api/search`); `src/dashboard.html` = PWA shell
- `crates/server/assets/` — `css/` (style sources), `dashboard.css` (compiled from them by `scripts/css.sh`, never edited), `js/` (page script: consecutive slices of one closure, joined into `/app.js` in the order of `src/app_js.rs`; same scope, so the order matters), `fonts/` (those of the two styles, with their OFL texts), `art/` (pictures of the styles), `sw.js`, `manifest.webmanifest` (`manifest.fr.webmanifest` in French), icons (embedded in the binary)
- `crates/cli/src/main.rs` — `helvyx` binary (serve, user, source, sync, doctor, notify, connect), agent (lecture seule, #6)
- `scripts/` — install/update/backup/first-run, `npm/` wrappers, `tailscale-account.sh`, `davmail-check.sh` (test DavMail IMAP/CalDAV), `css.sh` (compiles the styles), `js.sh` (prints the joined page script, `--check` validates it), `release.sh` (refuses a version that is not ready on GitHub; test: `test-release.sh`, with a false gh), `verify-pr.sh` (checks a branch before a PR; `--notes` drafts it; test: `test-verify-pr.sh`), `test-ux.mjs` (headless Chromium UI check across 7 widths, #94), `test-leave.mjs` / `test-notes.mjs` / `test-flow.mjs` (nothing typed or ticked is lost; Back, focus and place in the page), `test-tabs.mjs` (ten tabs over HTTP, #113), `test-filters.mjs`, `test-spacing.mjs` (margins and gaps on the 4 px scale), `test-i18n.mjs` (every text has its English line); `test-ports.mjs` gives each page test a port that no other one takes
- `crates/cli/src/widget.rs` — `helvyx widget` : tâches et agenda du jour dans Waybar ou SwiftBar (#93), `--panel` pour Noctalia, lecture seule ; tests `crates/cli/tests/widget.rs` ; guide `docs/guides/WIDGET.md`
- `crates/cli/src/token.rs` — `helvyx token calendar|ntfy` (#136); tests `crates/cli/tests/token.rs`; a faulty `config.toml`: `tests/faulty_config.rs`
- `scripts/test-pr-rules.mjs` — rules of every PR: icons, motion, « tu », cache name, private addresses; `--root` for another checkout; run by `verify-pr.sh` and the CI
- `scripts/widget/noctalia/` — plugin Noctalia (barre, aperçu au survol, panneau au clic) sur `helvyx-widget --panel` ; adresse des liens = réglage `url` du plugin ; test sans Noctalia : `lua scripts/widget/test_noctalia.lua`
- `.greptile/config.json` — revue automatique Greptile : ignore `target/`, `web/node_modules/`, `data/` ; règles = garde-fous de `AGENTS.md` (#31)
- `deploy/` — `helvyx.service` (system), `helvyx-user.service`, `compose.yaml` + `.env.docker.example` (Docker + PostgreSQL 17, root `Dockerfile`), `Caddyfile`, `wg0.conf.example`, `davmail.service` + `davmail.properties.example` (DavMail)
- `docs/` — `GLOSSARY.md` (meaning of every domain word)
  - `comprendre/` — ARCHITECTURE (crates, sync flow, schema, API, security)
  - `domain/` — business rules, one file per subject: tasks, events, trash, sync
  - `guides/` — ADDING-A-SOURCE, SOURCES-GUIDE (user guide per provider), ANDROID, OUTLOOK, DAVMAIL (Microsoft 365 gateway), VERSIONS
  - `exploitation/` — SERVER, DOCKER (container setup + backup/restore), NTFY, REMOTE-ACCESS (HTTPS: Tailscale, WireGuard, Caddy), HARDWARE (minimum needs + Raspberry Pi example), TEST-RESTAURATION (practice restore), MIGRATION-HELVYX, MEMORY
  - `decisions/` — DECISIONS (ADR), DATABASE-CHOICE, SPEC-trash-decide (historical), AUDIT-2026-12-11 (design), NEXT
  - `brand/`, `screenshots/` — images
- `.claude/skills/impeccable/` — design skill (local only, in `.git/info/exclude`)

## Where to change things
- new source kind → `crates/ingest/src/sources/<kind>.rs` + `sources/mod.rs` (recipe: `docs/guides/ADDING-A-SOURCE.md`)
- source settings + test → `crates/ingest/src/manage.rs` (`checked_config`, `test_source`); routes `POST /api/sources`, `POST /api/sources/test`; UI = `openInstallerWizard` in `assets/js/installer.js`
- event ↔ document ↔ note links → `crates/server/src/events.rs` (`POST /api/events/{id}/documents`, `DELETE /api/events/{id}/documents/{doc_id}`), `crates/server/src/notes.rs`
- DB schema → new `crates/core/migrations-pg/000N_*.sql`
- Inbox triage (#24) → `crates/server/src/inbox.rs` + `crates/core/src/inbox.rs` (statuses, auto-archive, migration 0019); UI = `viewInbox` in `assets/js/inbox.js`; delay = cleanup key `read_item_days`
- Secrets → `crates/core/src/config.rs` (env > `secrets/*.env` > config.toml, redacted Debug), `crates/cli/src/token.rs` (`helvyx token calendar|ntfy`: status, init, migrate, rotate, set, revoke; `scripts/calendar-token.sh` and `scripts/ntfy-token.sh` only call it); steps in `docs/exploitation/SERVER.md`
- Réglages (#27) → `viewSettings` + `SETTINGS_SECTIONS`, `cleanupBlock` (all `/api/defaults` delays + morning hour), `appearancePane` (per-device prefs in localStorage), `aboutPane` (`/api/config` version + update status) in `assets/js/settings.js`; notifications section in `assets/js/notifications.js`; `versionPill` (live version: rail footer, « Plus », Réglages) in `assets/js/shell.js`
- Text of the server or the CLI → `tr("English", "Français")`, `tr!` or `plural` from `crates/core/src/lang.rs` (setting `lang`, `HELVYX_LANG`; its test refuses French without English)
- Sync errors in plain words (#28) → `crates/core/src/syncerr.rs` (`explain(kind, raw) -> Friendly{code,message,action,detail}`), used by `core/src/mask.rs` (`mask_urls`, `url_hint`, re-exported by ingest/manage), `ingest/src/manage.rs` (SourceView.last_error_info), `core/src/health.rs` (problem detail + `technical`), `core/src/stats.rs` (errors[].friendly), `server` outcome_json (`error_info`); UI `friendlyError` in `assets/js/sources.js`
- Syntax coloring (#25) → `crates/server/src/highlight.rs` (hand-written tokenizer, `span.tok-*`), used by `documents_view.rs` (text documents, Markdown fences; shared with the notes preview); colors = `.tok-*` in `assets/css/base.css`
- API route → `crates/server/src/lib.rs` (trash: `crates/server/src/trash.rs` + `crates/core/src/trash.rs`)
- Styles (Rétro-futurisme, Graphisme acide) and themes → `assets/js/look.js` (choice, menu), `assets/css/look.css`, `style-panels.css`, `style-retro.css`, `style-acid.css`; fonts and pictures of a style (`assets/fonts/`, `assets/art/`) are listed in `crates/server/src/style_files.rs`; first paint = script at the top of `src/dashboard.html` and `assets/setup.html`; how to add one: `DESIGN.md`; check: `scripts/test-styles.mjs`
- UI look/behaviour → `crates/server/assets/css/` (`base.css` = tokens, components and pages in plain shapes, `responsive.css` = the 4 screens, `events-tasks.css` = tasks in agenda & unified panel, `w6-pages.css` = Tasks, Inbox, Notes & Docs, Settings, Trash and login, `w6-graphics.css` = Statistiques, `w6-motion.css` = movement; then `bash scripts/css.sh`, never edit `dashboard.css`) / `crates/server/assets/js/` (one file per screen, `motion.js` = the classes that start a movement; a new file goes in `src/app_js.rs`, then `bash scripts/js.sh --check`) / `src/dashboard.html`
- UI text → `t("texte français")` or `plural()`, with its English line in `EN` of `assets/js/i18n.js`; then `node scripts/test-i18n.mjs`, and `node scripts/test-language.mjs` (opens every page in English and lists French words)
- History of the notes (#181) → `crates/server/src/notes.rs` (routes), migration `0015` (10-minute rule), `crates/core/src/trash.rs` (limits), rules in `docs/domain/trash.md`; UI = `openNoteHistory` and `restoreNoteVersion` in `assets/js/notes.js`; test: `scripts/test-note-history.mjs`
- PWA cache name → `CACHE` in `assets/sw.js` + `PWA_CACHE_VERSION` in `assets/js/core.js` (same value, checked by a test)
- notifications → `crates/notify/src/lib.rs`, `crates/ingest/src/reminders.rs`
- CLI command → `crates/cli/src/main.rs`
- task statuses, transitions and what an action changes → `crates/core/src/task.rs` (`transition`, `decide`, snooze presets, `postponed_due`; no SQL, ADR-027); its SQL → `crates/server/src/tasks.rs` (`action`, `save`); diagram in `docs/domain/tasks.md`
- task repeat (daily/weekly/monthly, JSON `tasks.recurrence`) → `crates/core/src/recurrence.rs` (`next_after`, table test); quick-add phrases in French and English (« tous les lundis », « le 1er du mois ») → `crates/server/src/quick_add.rs` (the only parser); `titleReader` + `repeatLabel` in `assets/js/quick-add.js`
- config keys → `crates/core/src/config.rs`

## Run locally
- PostgreSQL first (`docs/exploitation/SERVER.md`, « Base de données »), then `scripts/install.sh user` and http://127.0.0.1:8787 (the default address: this machine only).
- On a server: `docs/exploitation/SERVER.md`. HTTPS and phone: `docs/exploitation/REMOTE-ACCESS.md`.

## Gotchas
Each one is written in a single place:
- secrets, public exposure, `gh` account → `AGENTS.md`, « Garde-fous »
- env variables, port, password, storage, PWA over HTTPS → `docs/exploitation/SERVER.md`, « Pièges connus »
- ntfy, `notify-send`, action buttons → `docs/exploitation/NTFY.md`, « Pièges connus »

## History & next
- Session history + decisions: Obsidian `~/vault/Work/Helvyx/Helvyx History.md` (this map is linked there as `Helvyx MAP.md`).
- Open work: `docs/decisions/NEXT.md` (same list as `~/vault/Work/Helvyx/Helvyx Next.md`; issues labelled `next-session`).
