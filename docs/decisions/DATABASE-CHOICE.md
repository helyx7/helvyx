# SQLite or PostgreSQL? (issue #60)

> Superseded by ADR-018 in [`DECISIONS.md`](DECISIONS.md) (#91): Helvyx moves to PostgreSQL. Kept for the reasons and the costs.

Short answer: **stay on SQLite for now.** Switching costs about 8 to 12 working
days, adds a second service to look after, and fixes no problem Helvyx has today.
This page explains why, and gives a plan in case you still want PostgreSQL.

## What Helvyx uses today

- **Driver**: `sqlx` 0.8 with the `sqlite` feature (not rusqlite). Already async.
- **One file**: `helvyx.db` in `/srv/helvyx/data`, in WAL mode, `synchronous=NORMAL`,
  foreign keys on, 10 s busy timeout, pool of 8 connections (`crates/core/src/db.rs`).
- **18 migrations**, 395 lines of SQL, run at start-up by `sqlx::migrate!`.
- **404 `sqlx::query` call sites** in 21 Rust files (about 310 in app code, the
  rest in tests). All queries are hand-written SQL strings with `?` placeholders.
- **No server to run**: the database lives inside the Helvyx process.

### SQLite-specific features used (counted with `rg`)

| Feature | Where | Count | Postgres equivalent |
|---|---|---|---|
| `strftime`, `julianday`, `date()`, `datetime()` | 18 files | ~150 lines | `to_char`, `date_trunc`, `AT TIME ZONE`, interval maths; needs real thought |
| `?` placeholders | every query | ~400 | `$1, $2...` (must be rewritten) |
| `INSERT OR IGNORE / OR REPLACE` | reminders, tasks, migration 0011 | 11 | `ON CONFLICT DO NOTHING` |
| `AUTOINCREMENT`, `last_insert_rowid()` | schema, 5 files | 12 + 10 | `GENERATED ... AS IDENTITY`, `RETURNING id` |
| FTS5 full-text search (`items_fts`, `MATCH`) | migration 0001, `server/src/lib.rs:752` | 1 table | `tsvector` + GIN index, different query syntax |
| `json_each`, `json_extract`, `json_valid` | tasks labels, sources config, ingest | 5 | `jsonb_array_elements`, `->>`; text columns must become `jsonb` |
| `PRAGMA quick_check` | `core/src/health.rs:292` | 1 | no direct equivalent |
| `COLLATE NOCASE`, `LIKE` | a few | 14 | `citext` or `lower()`, `ILIKE` |
| `sqlite::memory:` test databases | 7 files | 7 | a real Postgres per test run |

Other things that matter:

- **Concurrency**: one process, one writer at a time. Sync is guarded by an
  in-process lock (`try_lock_sync`), and live updates use an in-process
  `broadcast` channel (SSE). Neither needs the database to coordinate anything.
- **Tests**: 271 test functions in 28 files. Many open a fresh in-memory SQLite
  (instant, no setup). Integration tests in `crates/server/tests/` (8 files) do the same.
- **Backups** all assume a single file:
  - `scripts/backup.sh` runs `sqlite3 .backup` and copies blobs and config.
  - `scripts/offsite.sh` sends `data/backups` to restic.
  - `scripts/self-update.sh` copies `helvyx.db` before an update and puts it back on failure.
  - `scripts/test-backup.sh` and `scripts/test-self-update.sh` test those with a fake `sqlite3`.
  - Health checks in `core/src/health.rs` use `PRAGMA quick_check`.

## What PostgreSQL would bring

- Many writers at once, row-level locks, no "database is locked" waits.
- Several app servers or remote agents talking to one database over the network.
- Roles and permissions per user, finer access control.
- Better tools for very large tables (partitions, parallel queries, rich indexes).
- Point-in-time recovery (restore to "yesterday 14:32") with WAL archiving.
- A stronger date and time type system (`timestamptz`).

None of these is a problem for Helvyx today: one user, one process, a small
database, one writer at a time.

## What it would cost

**Operations on the server**
- A second service to install, patch, monitor and restart (`postgresql-17` on Debian 13).
- Roughly 100 to 250 MB RAM at idle with a small config. It fits on a small server,
  but SQLite uses almost nothing.
- Need a user, a password (a new secret), `pg_hba.conf`, and a localhost-only listener.
- Start-up order: `helvyx.service` must wait for PostgreSQL.
- Major version upgrades of PostgreSQL need `pg_upgrade` or dump and restore.

**Backups and restore**
- `sqlite3 .backup` becomes `pg_dump` (or `pg_basebackup` + WAL archive).
- The restic off-site copy keeps working, but must take the dump file.
- `self-update.sh` rollback of the database must be rewritten (restore a dump, slower).
- The simple "copy one file to restore" story is gone. A snapshot of the whole
  machine still works if it holds the data directory, but a snapshot of a running Postgres is
  only crash-safe, not clean.
- Both backup test scripts must be rewritten.

**Code**
- Every query: placeholders, date functions, `INSERT OR`, `RETURNING`.
- All 18 migrations rewritten (or squashed into one new baseline), plus a one-off
  data migration tool for the existing SQLite data.
- FTS5 search rewritten with `tsvector`.
- Dates are mostly stored as text in SQLite. Postgres wants real timestamps, and
  the time-zone logic in reminders and recurrence is the riskiest part.

**Tests**
- No more in-memory databases. Each test needs a Postgres (a container or a
  temporary database), so CI needs a service and `cargo test` gets slower and
  needs setup on every dev machine. `#[sqlx::test]` helps, but all 7 files with
  in-memory pools change.

### Effort estimate (one developer)

| Step | Days |
|---|---|
| Postgres schema and migrations, jsonb, tsvector search | 2 |
| Port ~400 queries (placeholders, dates, upserts, returning) | 3 to 4 |
| Test setup (CI service, helpers) and fixing ~270 tests | 2 |
| Data migration tool SQLite to Postgres and a dry run | 1 |
| Backup, restore, self-update, health scripts and docs | 1 to 2 |
| Server install, hardening, cut-over and rollback rehearsal | 1 |
| **Total** | **about 8 to 12 days** |

Plus a risk window after the cut-over: subtle date and time-zone bugs would
only show up in daily use.

## When switching WOULD make sense

Move to PostgreSQL if any of these becomes true:

1. **Several users** write at the same time (family, team) and busy waits show up in the logs.
2. **More than one writer process**: remote agents or a second Helvyx server writing to the same data.
3. **The database moves to another machine** from the app (SQLite must not be used over a network share).
4. **Size**: the database reaches tens of GB or search gets slow even after tuning.
5. **You need point-in-time recovery** or per-user permissions in the database.
6. **A feature needs it**: for example vector search (`pgvector`) or advanced reporting.

Watch signals before deciding: "database is locked" errors, requests slower than
a second under normal use, `helvyx.db` over about 5 GB.

## Recommendation

1. **Keep SQLite.** It matches the real use (single user, one process, one machine).
   It is already tuned (WAL, busy timeout), cheap on RAM, and backup and restore
   are one file.
2. **Spend the time on what protects the data**: restore drills from the restic copy,
   `PRAGMA quick_check` alerts, and machine snapshots.
3. **Revisit** when one of the triggers above happens. Until then a migration
   is cost with no visible benefit.

To make a later switch cheaper, avoid adding new SQLite-only tricks: prefer plain
SQL, use `ON CONFLICT` instead of `INSERT OR`, and keep date maths in Rust where
easy.

## If you still want PostgreSQL: the plan

Do it in small, safe steps, on a branch, with the SQLite version still deployed.

1. **Isolate the database**: add a small `Repository` layer in `helvyx-core` so
   handlers stop writing raw SQL. Do this on SQLite first (it ships value alone,
   about 3 days) and keep all tests green.
2. **Do not use sqlx `Any`**: it does not translate `?` to `$1` or date functions,
   so it would hide, not remove, the differences. Prefer one backend at a time
   (a feature flag or a type alias for `Pool`), with the SQL kept in the repository.
3. **Write the Postgres baseline schema** as one new migration set (timestamptz,
   jsonb, identity columns, tsvector + GIN for search).
4. **Port queries module by module**, starting with the simple ones (auth, categories,
   notifications), then tasks and events, and last reminders and recurrence.
5. **Tests on a real Postgres**: a service container in CI and `#[sqlx::test]` locally.
6. **Write the SQLite-to-Postgres copy tool** (`helvyx db migrate`), run it on a copy of
   the real data and compare row counts and a few screens.
7. **Update ops**: install Postgres on the server, `pg_dump` in `backup.sh`, restic of the
   dump, rewritten `self-update.sh` rollback, `helvyx doctor` checks.
8. **Cut-over**: snapshot the machine if it can, stop Helvyx, final copy, start on
   Postgres, keep the old `helvyx.db` for 30 days. Rollback is that snapshot, or the old
   version with the old file.
