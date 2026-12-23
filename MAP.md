# MAP — Helvyx
Updated: 2026-12-23 (v0.3.1.7: PC widget, PWA cache v29; v0.3.1.6: phone pass; v0.3.1.5: Almanach look with themes Noir and Blanc, new H mark; v0.3.1.4: #34 signed updates, source passwords in files, CalDAV removals; v0.3.1.3: #81 source dates, first-run `/setup`, #94 responsive + phone Back + shared editor + origin chips, PWA cache v26, migrations up to 0023)

## What it is
Self-hosted personal hub (Rust, axum, SQLite). Pulls Outlook/Teams/SharePoint/Moodle/Obsidian/ICS/local folders into a web dashboard + installable PWA with calendar, documents, notes, tasks and ntfy notifications. UI text in French. Full guide: `AGENTS.md`.

## Run / build / test
- check: `cargo check --workspace --all-targets` (must stay silent)
- test: `cargo test --workspace`
- run (dev): `cargo run -p helvyx-cli -- serve` (http://127.0.0.1:8787) or `npm run helvyx` (http://helvyx.localhost:8790)
- build: `npm run build` = `cargo build --release -p helvyx-cli`
- install as service: `./scripts/install.sh` (user service) or `./scripts/install.sh system` (system service, used on the server)
- other scripts: `scripts/update.sh`, `scripts/backup.sh` (local), `scripts/offsite.sh` (restic, root unit `helvyx-offsite`), `scripts/first-run.sh`
- readiness: `helvyx doctor`; CI: `.github/workflows/ci.yml`

## Layout
- `crates/core/` — config (TOML + env), SQLite pool, models, argon2 auth, ICS parser, readiness, `stats.rs` (Statistiques: agrégats de `GET /api/stats`, vue `viewStats` dans `dashboard.js`)
- `crates/core/migrations/` — append-only schema (never edit an applied file); latest: `0023_task_source_due.sql` (`tasks.source_due_at`, #81)
- `crates/ingest/` — sync engine (dedup, blobs, categories); `src/sources/` = one file per source kind + registry (`ics.rs`, `rss.rs`, `caldav.rs`, `webdav.rs`, `local.rs`; `vault_tasks.rs` turns Obsidian « Échéances » tables and `- [ ] … 📅 date` lines into tasks); `src/dav_secret.rs` = CalDAV/WebDAV passwords in private files (ADR-017); `src/scheduler.rs` = automatic sync loop; `src/reminders.rs` = reminders, digest, dispatcher
- `crates/notify/` — ntfy (JSON, action buttons, token) + desktop + quiet hours
- `crates/server/` — axum API, sessions, SSE, ICS export; `src/setup.rs` + `assets/setup.html` (first-run « Créer un compte » `/setup`, `/api/setup/status`, `POST /api/setup`); `src/tasks.rs`, `src/events.rs` (RRULE occurrences), `src/trash.rs` (Corbeille, past-events inbox; also trashed inbox items); `src/inbox.rs` (Boîte de réception triage, `/api/inbox`); `src/quick_add.rs` (ajout rapide : phrase française → tâche ou événement, `POST /api/quick-add`, parseur pur + tests); `src/notes.rs` (Notes: tags, pin, FTS search, `/api/notes/render` preview, section settings; migration 0020; UI = `viewNotes` in `assets/dashboard.js`); `src/dashboard.html` = PWA shell
- `crates/server/assets/` — `css/` (style sources), `dashboard.css` (compiled from them by `scripts/css.sh`, never edited), `dashboard.js`, `engrave.js`, `fonts/` (Playfair, Libre Franklin, with their OFL texts), `sw.js`, `manifest.webmanifest`, icons (embedded in the binary)
- `crates/cli/src/main.rs` — `helvyx` binary (serve, user, source, sync, doctor, notify, connect), agent (lecture seule, #6)
- `scripts/` — install/update/backup/first-run, `npm/` wrappers, `tailscale-account.sh`, `davmail-check.sh` (test DavMail IMAP/CalDAV, #34), `css.sh` (compiles the styles), `test-ux.mjs` (headless Chromium UI check across 7 widths, #94), `test-leave.mjs` / `test-notes.mjs` (nothing typed or ticked is lost), `test-tabs.mjs` (ten tabs over HTTP, #113), `test-filters.mjs`, `test-quick-add.mjs`
- `scripts/widget/helvyx_widget.py` — tâches et agenda du jour dans Waybar ou SwiftBar (#93), lecture seule ; `--self-check` ; guide `docs/guides/WIDGET.md`
- `scripts/widget/noctalia/` — plugin Noctalia (barre, aperçu au survol, panneau au clic) sur `helvyx-widget --panel` ; adresse des liens = réglage `url` du plugin ; test sans Noctalia : `lua scripts/widget/test_noctalia.lua`
- `.greptile/config.json` — revue automatique Greptile : ignore `target/`, `web/node_modules/`, `data/` ; règles = garde-fous de `AGENTS.md` (#31)
- `deploy/` — `helvyx.service` (system), `helvyx-user.service`, `Caddyfile`, `wg0.conf.example`, `davmail.service` + `davmail.properties.example` (DavMail, #34)
- `docs/` — `GLOSSARY.md` (meaning of every domain word)
  - `comprendre/` — ARCHITECTURE (crates, sync flow, schema, API, security)
  - `domain/` — business rules, one file per subject: tasks, events, trash, sync
  - `guides/` — ADDING-A-SOURCE, SOURCES-GUIDE (user guide per provider), ANDROID, OUTLOOK, DAVMAIL (Microsoft 365 gateway, test #34), VERSIONS
  - `exploitation/` — SERVER, NTFY, REMOTE-ACCESS (current Tailscale setup), HARDWARE (Proxmox deployment + Pi plan), MIGRATION-HELVYX, MEMORY
  - `decisions/` — DECISIONS (ADR), DATABASE-CHOICE, SPEC-trash-decide (historical), AUDIT-2026-12-11 (design), NEXT
  - `brand/`, `screenshots/` — images
- `.claude/skills/impeccable/` — design skill (local only, in `.git/info/exclude`)

## Where to change things
- new source kind → `crates/ingest/src/sources/<kind>.rs` + `sources/mod.rs` (recipe: `docs/guides/ADDING-A-SOURCE.md`)
- source settings + test → `crates/ingest/src/manage.rs` (`checked_config`, `test_source`); routes `POST /api/sources`, `POST /api/sources/test`; UI = `openInstallerWizard` in `assets/dashboard.js`
- event ↔ document ↔ note links → `crates/server/src/events.rs` (`POST /api/events/{id}/documents`, `DELETE /api/events/{id}/documents/{doc_id}`), `crates/server/src/notes.rs`
- DB schema → new `crates/core/migrations/000N_*.sql`
- Inbox triage (#24) → `crates/server/src/inbox.rs` + `crates/core/src/inbox.rs` (statuses, auto-archive, migration 0019); UI = `viewInbox` in `assets/dashboard.js`; delay = cleanup key `read_item_days`
- Secrets (#33) → `crates/core/src/config.rs` (env > `secrets/*.env` > config.toml, redacted Debug), `scripts/calendar-token.sh` (migrate/rotate ICS token), `scripts/ntfy-token.sh`; steps in `docs/exploitation/SERVER.md`
- Réglages (#27) → `viewSettings` + `SETTINGS_SECTIONS`, `cleanupBlock` (all `/api/defaults` delays + morning hour), `appearancePane` (per-device prefs in localStorage), `aboutPane` (`/api/config` version + update status), `versionPill` (live version: rail footer, « Plus », Réglages) in `assets/dashboard.js`
- Sync errors in plain French (#28) → `crates/core/src/syncerr.rs` (`explain(raw) -> Friendly{code,message,action,detail}`), used by `core/src/mask.rs` (`mask_urls`, `url_hint`, re-exported by ingest/manage), `ingest/src/manage.rs` (SourceView.last_error_info), `core/src/health.rs` (problem detail + `technical`), `core/src/stats.rs` (errors[].friendly), `server` outcome_json (`error_info`); UI `friendlyError` in `assets/dashboard.js`
- Syntax coloring (#25) → `crates/server/src/highlight.rs` (hand-written tokenizer, `span.tok-*`), used by `documents_view.rs` (text documents, Markdown fences; shared with the notes preview); colors = `.tok-*` in `assets/css/almanach.css`
- API route → `crates/server/src/lib.rs` (trash: `crates/server/src/trash.rs` + `crates/core/src/trash.rs`)
- UI look/behaviour → `crates/server/assets/css/` (then `bash scripts/css.sh`, never edit `dashboard.css`) / `dashboard.js` / `src/dashboard.html`
- PWA cache name → `CACHE` in `assets/sw.js` + `PWA_CACHE_VERSION` in `assets/dashboard.js` (same value, now `helvyx-shell-v31`, checked by a test)
- notifications → `crates/notify/src/lib.rs`, `crates/ingest/src/reminders.rs`
- CLI command → `crates/cli/src/main.rs`
- task statuses and allowed transitions → `crates/core/src/task.rs` (`transition`, snooze presets, `postponed_due`; pure); diagram in `docs/domain/tasks.md`
- task repeat (daily/weekly/monthly, JSON `tasks.recurrence`) → `crates/core/src/recurrence.rs` (`next_after`, table test); French quick-add phrases (« tous les lundis », « le 1er du mois ») → `parseQuickTask` + `repeatLabel` in `assets/dashboard.js`
- config keys → `crates/core/src/config.rs`

## Live deployment
- Proxmox CT `<CT>` `helvyx` (Debian 13 LXC) at `<IP du conteneur>`, on host `<hôte>` (`<IP du conteneur>`). Host docs: private server repo.
- HTTPS: https://<machine>.<tailnet>.ts.net (`tailscale serve` on the Proxmox host, tailnet only). LAN: http://<IP du conteneur>:8787.
- Source `/root/helvyx` (read-only deploy key), binary `/usr/local/bin/helvyx`, unit `helvyx.service`, data + config `/srv/helvyx` (`config.toml`, `data/`).
- Update (in the CT via `pct enter <CT>`):
  1. snapshot first on the host: `pct snapshot <CT> <name>`
  2. push a signed `v*` tag, then `systemctl start helvyx-update.service` (builds and restarts; never `git pull` + build as root)
  3. `systemctl restart helvyx` (install.sh does not restart a running service yet)
- Rollback: `pct rollback <CT> <name>` (clean install snapshot: `helvyx-installed`).
- PC notifications: `~/.local/bin/helvyx-notify` + user service `helvyx-notify` (ntfy subscriber).

## Gotchas
Each one is written in a single place:
- secrets, public exposure, `gh` account → `AGENTS.md`, « Garde-fous »
- env variables, port, password, storage, PWA over HTTPS → `docs/exploitation/SERVER.md`, « Pièges connus »
- ntfy, `notify-send`, action buttons → `docs/exploitation/NTFY.md`, « Pièges connus »

## History & next
- Session history + decisions: Obsidian `~/vault/Work/Helvyx/Helvyx History.md` (this map is linked there as `Helvyx MAP.md`).
- Open work: `docs/decisions/NEXT.md` (same list as `~/vault/Work/Helvyx/Helvyx Next.md`; issues labelled `next-session`).
