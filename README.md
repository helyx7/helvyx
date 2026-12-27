<p align="center">
  <img src="docs/brand/banner.svg" alt="Helvyx — Your deadlines, your classes, your notes" width="100%">
</p>

<p align="center">
  <a href="LICENSE"><img alt="License AGPL-3.0-or-later" src="https://img.shields.io/badge/license-AGPL--3.0--or--later-ff5268"></a>
  <a href="https://github.com/helyx7/helvyx/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/helyx7/helvyx?label=version&color=ff5268"></a>
  <a href="https://github.com/helyx7/helvyx/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/helyx7/helvyx/actions/workflows/ci.yml/badge.svg"></a>
</p>

**Helvyx** brings your deadlines, classes, documents, and notes together into a single self-hosted dashboard.

## What this is / TL;DR

- Self-hosted personal hub (single Rust binary + PostgreSQL, tested on 17 and 18 + PWA with no front-end build to run) in English, with French one click away.
- Pulls calendars, tasks, files, feeds, and issues from ICS, CalDAV, WebDAV, RSS, GitHub, GitLab, and local folders (e.g., Obsidian vaults). Sources are read, never written back to.
- Keeps your notes linked to events and documents, with accent-insensitive search (notes, tasks, Markdown/plain text files, Word (.docx), and spreadsheets (.xlsx, .ods), labelled "Found in the text"; PDF and legacy .xls by title only, #128), overlap badges in Agenda, and phone reminders via ntfy.
- Runs privately on your own server under AGPL-3.0-or-later — inspectable and customizable.

## Why Helvyx?

Student deadlines are scattered across portals, calendars, meeting apps, and notes. Helvyx pulls everything into one calm **Today** view. Reminders arrive on your phone, notes link directly to classes and documents, and every byte stays on your own server inside your private network.

<p align="center"><img src="docs/screenshots/today-retro-black.png" alt="Today in the Retro-futurism style, Black: the date, late tasks waiting for a decision, and the plan of the day" width="100%"></p>

<table><tr><td width="50%"><img src="docs/screenshots/today-acid-black.png" alt="The same Today page in the Acid graphics style, Black" width="100%"></td>
<td width="50%"><img src="docs/screenshots/agenda-retro-white.png" alt="The week in the Calendar, Retro-futurism style, White" width="100%"></td></tr></table>

<table><tr><td width="39%"><img src="docs/screenshots/notes-retro-black.png" alt="Notes & Docs: the list, the text and the details side by side" width="100%"></td>
<td width="39%"><img src="docs/screenshots/stats-acid-white.png" alt="Statistics of the last 30 days in the Acid graphics style, White" width="100%"></td>
<td width="11%"><img src="docs/screenshots/today-phone-retro.png" alt="Today on a phone, Retro-futurism style" width="100%"></td>
<td width="11%"><img src="docs/screenshots/today-phone-acid.png" alt="Today on a phone, Acid graphics style" width="100%"></td></tr></table>

## Features

**Look and movement**
- **Two styles**: **Retro-futurism** (default) and **Acid graphics**, both red, each in Black, White, or Automatic. Change them in the header (**More** on a phone) or in Settings
- **Calm movement**: days and weeks slide, buttons press and stretch to show their name, panels open in the middle over a blurred page. No red flash, and your system's "reduce motion" setting is respected
- **Undo**: one compact bar for the last action, also with `Ctrl+Z`. It waits while your pointer is on it

**Organize**
- **Today**: decisions waiting on you, today's tasks, multi-day and daily agenda, and **Close the day** to carry leftovers to tomorrow
- **Tasks**: list or board view, live-counted filters, checklists, duration estimates, **Remind me** without changing the due date, **Reschedule**, and recurrences (daily, weekly, weekdays, 1st of month, every N weeks)
- **Quick add**: one line in English or French, for example `Presentation tomorrow 4:30pm #class !2` or `Payer le loyer urgent`, with a live preview before saving
- **Calendar**: Day, Week, Month, and List views, per-calendar colors, imported (ICS, CalDAV) or manual events including multi-day spans, recurrences, reminders, and **Overlap** badges on timed events that share time

**Read and write**
- **Notes & Docs**: three panels (the list, the text, the details); the side panels roll away and filters sit behind one button. It has clean human-readable document titles (raw filenames kept quietly underneath), raised reader header panels, type/size/date/folder metadata, and previews for PDF, images, CSV, spreadsheets (XLSX, XLS, ODS), Word (DOCX), text, and Markdown
- **Notes**: Markdown, `[[wikilinks]]` to notes and documents (including frontmatter links), backlinks, pinning, tags, and local draft recovery with conflict resolution across devices
- **Clean titles everywhere**: the `Ctrl K` palette and dialogs show the same readable document titles, with the file type beside them
- **Full-text search**: PostgreSQL GIN indexes, accent-insensitive prefix matching and French stemming. Documents are found by title first, then by the text of text files (Markdown, plain text, CSV), Word (.docx), and spreadsheets (.xlsx, .ods) (labelled "Found in the text"). PDF and legacy .xls files are still found by title only (#128). Notes, tasks, and documents can be ordered by relevance, title matches first (the Notes page keeps its usual order)
- **Inbox**: triage imported items — read, turn into a task, schedule, or archive

**Stay notified**
- **ntfy**: phone push reminders with buttons to finish a task or move it
- **Desktop**: local desktop notifications
- **Digest & quiet hours**: daily morning summary with silence during chosen hours

**Everywhere**
- **PWA & Android APK**: installable on Chrome, Android, Safari, and iOS with offline view; you can also build your own signed TWA APK ([ANDROID.md](docs/guides/ANDROID.md)), which shares the PWA's data
- **Desktop widget**: today's tasks and agenda in Noctalia (hover preview + click panel), Waybar, or SwiftBar (macOS) — see [docs/guides/WIDGET.md](docs/guides/WIDGET.md)
- **Mobile-first ergonomics**: bottom navigation bar, **More** menu, dedicated search button, and a unified 44 px control system in every style
- **English and French**: the page is in English by default; change it on the sign-in page or in Settings. Reminders, `doctor` and other server messages follow `lang = "fr"` in `config.toml`
- **`Ctrl K` palette & shortcuts**: search tasks, events, notes, and documents or create a task; `?` opens the shortcut sheet, `g` + letter jumps between pages

**Stay in control**
- **Backups & Trash**: local `pg_dump` backup script plus encrypted off-site copy; restore, permanent delete, and configurable auto-cleanup
- **Self-maintaining database**: a sync of all sources deletes sync history older than 90 days (keeping the last success and last error of each source); event time spans are stored and indexed for Calendar queries
- **Signed updates**: the server's automatic update installs only four-digit signed release tags (the desktop `update.sh` pulls and builds without a signature check)
- **Statistics**: finished, late, and planned work over 7 days, 30 days, or 12 weeks. Each figure belongs to the chosen period, and [statistics.md](docs/domain/statistics.md) says exactly how it is counted
- **Agent tokens**: read-only token for local AI assistants

## Status

**Working**
- **Core & sources**: config, PostgreSQL database (16 or later; 17 and 18 tested in CI) with relevance-ranked search, argon2 auth, ICS, CalDAV (with calendar discovery), WebDAV, RSS, GitHub and GitLab (assigned issues and pull/merge requests, read-only), and local folders; manual or scheduled sync; exported ICS calendar feed
- **Server**: login, dashboard, tasks, notes, documents, calendar, stats, inbox, trash; create, filter, remind, reschedule, complete, keep overdue, flag overlapping events
- **Notifications**: ntfy and desktop with action buttons, daily digest, quiet hours
- **Interface & Android**: responsive PWA with unified 44 px control system, English and French, two red styles in Black / White / Automatic, clean document reader panels, Calendar overlap badges, offline screen, and a guide to build a signed TWA APK (since v0.3.1.0)

**Not yet**
- Microsoft Graph (Outlook, Teams, SharePoint) — ICS fallback is already supported
- Direct mail reading (IMAP)
- Obsidian write-back export

## Installation

```bash
./scripts/install.sh          # desktop: binary + user service
./scripts/install.sh system   # server (Proxmox LXC, Pi): system service (sudo)
```

PostgreSQL must exist beforehand: see **Base de données** in [SERVER.md](docs/exploitation/SERVER.md) (16 or later; CI tests 17 and 18). The script builds in release mode, installs the binary, creates the config, starts the service, and prints readiness status. With Docker, PostgreSQL is included: [DOCKER.md](docs/exploitation/DOCKER.md).

```bash
./scripts/first-run.sh                # account + first sync + status
./scripts/first-run.sh admin ~/vault  # same, with a local folder (Obsidian)
# or step by step:
~/.local/bin/helvyx user add admin     # create account (password ≥ 8 chars)
~/.local/bin/helvyx doctor             # what works, what is missing, what to do
~/.local/bin/helvyx connect            # URL + ntfy topic + QR code for your phone
```

Update: `./scripts/update.sh`. Local backup: `./scripts/backup.sh` (followed by off-site copy).

<details>
<summary>npm (local shortcuts)</summary>

The backend stays Rust: npm is only a convenient runner. No packages are installed (`npm install` is unnecessary).

```bash
cp .env.example .env.local     # once
npm run helvyx                  # dev → http://helvyx.localhost:8790
npm start                      # installed service → URL from config.toml (HTTPS)
npm run open                   # open the URL in your browser
npm run doctor                 # status / what is missing
npm run sync                   # sync immediately
npm run connect                # phone: URL, ntfy, QR code
npm run backup                 # snapshot database + blobs
./scripts/install-alias.sh     # shell alias: helvyx-run (once)
```

`helvyx-run` opens the dev server while `helvyx` remains the CLI; enable it with `source ~/.zshrc`, then `helvyx-run`. If the dev port is already bound by Helvyx, the alias opens the running instance.

`helvyx.localhost` is an alias: browsers (Chrome, Firefox) resolve every `*.localhost` host to `127.0.0.1` without touching `/etc/hosts`. The port comes from `config.toml` for the service and `.env.local` for dev mode.

</details>

<details>
<summary>Manual start (development)</summary>

```bash
cargo build --release
./target/release/helvyx user add admin        # password ≥ 8 chars
./target/release/helvyx source add-local "Notes" ~/Notes --category Personnel
./target/release/helvyx sync
./target/release/helvyx serve                 # http://127.0.0.1:8787
```

Config: `~/.config/helvyx/config.toml` (created on first launch, calendar token generated automatically). Database: PostgreSQL 16 or later (17 and 18 tested in CI), created beforehand (steps: [SERVER.md](docs/exploitation/SERVER.md), **Base de données**); its URL is read from `HELVYX_DATABASE_URL`, or `~/.config/helvyx/secrets/database.env`. Files: `~/.local/share/helvyx/` (`blobs/`). Useful env vars: `HELVYX_DATABASE_URL`, `HELVYX_CONFIG`, `HELVYX_DATA_DIR`, `HELVYX_BIND`, `HELVYX_PORT`, `HELVYX_BASE_URL`, `HELVYX_NTFY_URL`, `HELVYX_NTFY_TOPIC`, `HELVYX_SECURE_COOKIES=1`, `HELVYX_LANG=fr` (server texts are in English by default).

</details>

<details>
<summary>CLI</summary>

```bash
helvyx doctor                 # checklist: ready / to check / missing + actions
helvyx doctor --json          # same report as JSON
helvyx connect                # phone setup: URL, ntfy, QR code
helvyx user list
helvyx source list
helvyx source remove 2        # removes the source and its imported items
helvyx source kinds          # supported source kinds
helvyx source add-ics "Moodle école" "https://…/calendar.ics" --category École
helvyx sync [--source ID] [--quiet]
helvyx notify test            # test notification (ntfy + desktop)
helvyx notify digest          # send today's digest now
helvyx notify history         # last 20 notifications
```

</details>

<details>
<summary>Tests</summary>

```bash
./scripts/test-db.sh start         # throwaway PostgreSQL (Docker), needed by cargo test
cargo test --workspace            # Rust unit & integration tests (PG 17/18)
node scripts/test-quick-add.mjs   # quick add, no browser
cargo build -p helvyx-cli         # needed by test-ux.mjs, with Chromium installed
node scripts/test-ux.mjs          # pages in Chromium, throwaway server
node scripts/test-styles.mjs      # both styles on every page and width
node scripts/test-motion.mjs      # smooth movement, no flash
```

</details>

## Documentation

- `MAP.md`: short repository map, commands, and current layout
- `AGENTS.md`: how to work in this repo, guardrails, and which doc to read first (humans and AI agents)
- `docs/GLOSSARY.md`: exact meanings of Helvyx terms
- `docs/comprendre/` & `docs/domain/`: architecture, sync flow, schema, API, security; domain rules (tasks, events, trash, sync)
- `docs/guides/` & `docs/exploitation/`: adding a source, connecting a phone, Outlook, DavMail, widgets, releases; server, ntfy, remote access, hardware, migration
- `docs/decisions/`: decision log (ADRs), research notes, and upcoming work
- `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`: releases, contributing, private vulnerability reporting
- `deploy/`: systemd units, Caddyfile, WireGuard template

## License

Code licensed under **GNU AGPL-3.0-or-later** (`LICENSE`): if you modify Helvyx and run it for others — even only on a server — you must publish your changes.
The name and logo are not covered by the license: see `TRADEMARKS.md`.
Fonts and design method: see [docs/CREDITS.md](docs/CREDITS.md).
