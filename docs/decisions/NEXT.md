# Helvyx — Next work

Updated: 2026-12-11.
Open items are GitHub issues: `gh issue list -R helyx7/helvyx --state open`

## Done in the 2026-12-11 round
- #24 Inbox triage · #26 Notes editor · #27 Réglages sections
- #28 État du hub, with sync errors in plain French (`syncerr::explain`)
- #29 Automatic statistics · #32 Password always hashed · Tokens out of config.toml
- #42 Recurring all-day reminders on the first import
- #25 Syntax coloring in the document viewer: done, waiting to be merged
- #30 Design audit: done, the P2 fixes are in progress
- #60 Database: keep SQLite, see `docs/decisions/DATABASE-CHOICE.md` (replaced by ADR-018, PostgreSQL, #91)

## Still open: dev work
- #21 Flaky test `sources_api::local_folder_must_be_inside_allowed_roots_and_syncs`
- #30 Design overhaul: finish the P2 items
- #40 Clean up old worktrees and uncommitted UI work
- Calendar security notes (ICS / CalDAV, DavMail): turn into tasks · DavMail test kit ready (`docs/guides/DAVMAIL.md`), test not run yet

## Still open: release and server guide
- #44 rewrite Git history and publish the first signed tag
- Off-site backup: PR #61 (vault + documents included, USB drop-in), to merge
- Microsoft Graph as a source: needs the approval of the organisation that owns the account
- Any server that still has tokens in `config.toml` (see `docs/exploitation/SERVER.md`):
  `./scripts/calendar-token.sh migrate` and `./scripts/ntfy-token.sh migrate`,
  then `status`; rotate the ICS token with `calendar-token.sh rotate`

## Decisions needed
- Notes: should Helvyx write notes back to the vault? Risk of a sync loop, so a design first
- Notification statistics: what to count and show
- État du hub: show the version from the build or compare with the latest GitHub release
- #6 Read-only agent endpoint: decide first
- #31 Greptile on pull requests: yes or no
