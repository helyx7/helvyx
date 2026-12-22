# Helvyx — Next work

Updated: 2026-12-11. Same list as the Obsidian note `Work/Helvyx/Helvyx Next.md`.
Open items are GitHub issues: `gh issue list -R helyx7/helvyx --state open`

## Done in the 2026-12-11 round
- #24 Inbox triage · #26 Notes editor · #27 Réglages sections
- #28 État du hub, with sync errors in plain French (`syncerr::explain`)
- #29 Automatic statistics · #32 Password always hashed · #33 Tokens out of config.toml
- #42 Recurring all-day reminders on the first import
- #25 Syntax coloring in the document viewer: done, waiting to be merged
- #30 Design audit: done, the P2 fixes are in progress
- #60 Database: keep SQLite, see `docs/decisions/DATABASE-CHOICE.md` (replaced by ADR-018, PostgreSQL, #91)

## Still open: dev work
- #21 Flaky test `sources_api::local_folder_must_be_inside_allowed_roots_and_syncs`
- #30 Design overhaul: finish the P2 items
- #40 Clean up old worktrees and uncommitted UI work
- #34 Calendar security notes (ICS / CalDAV, DavMail): turn into tasks · DavMail test kit ready (`docs/guides/DAVMAIL.md`), test not run yet

## Still open: waiting on the owner
- Server steps: #44 rewrite Git history and publish the first signed tag ·
  #45 re-clone the PC and the server afterwards · #46 regenerate the Moodle
  export token · #48 grow the CT `<CT>` disk
- #38 off-site backup: PR #61 (vault + documents included, USB drop-in) —
  merge, deploy on `<CT>`, then the vault lands in the next off-site copy
- Older server items: #2 checklist (CT `<CT>`) · #3 ntfy account + Android ·
  #4 Moodle ICS · #5 Microsoft Graph (employer approval) ·
  #13 PC notes/documents copied to the server · #14 off-disk backup, update alerts, ports
- Token migration on the server (see `docs/exploitation/SERVER.md`):
  `./scripts/calendar-token.sh migrate` and `./scripts/ntfy-token.sh migrate`,
  then `status`; rotate the ICS token with `calendar-token.sh rotate`

## Decisions needed
- Notes: should Helvyx write notes back to the vault? Risk of a sync loop, so a design first
- Notification statistics: what to count and show
- État du hub: show the version from the build or compare with the latest GitHub release
- #6 Read-only agent endpoint: decide first
- #31 Greptile on pull requests: yes or no
