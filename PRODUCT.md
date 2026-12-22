# Product

<!-- impeccable:product-schema 1 -->

> Written without a user interview. The team lead told us to infer it from README.md, AGENTS.md and docs/.
> Every line marked *(inferred)* is a hypothesis to confirm with the owner. Unmarked lines are stated in the repository.

## Platform

web

(Installable PWA on Android/iOS and desktop browsers. No native app exists yet. A native Android APK is planned and not built: see README "État".)

## Users

- One owner: a student who self-hosts Helvyx for personal use. The user is named `admin` in the docs. *(inferred: single user, student. Moodle école, "cours", the training file and the school's Microsoft tenant all point to vocational/college study.)*
- Daily situation: opens Helvyx at the start of the day and between classes to see what's due, what's late and what arrived. Then decides what to do with each item and gets back to work. *(inferred from the Today-first layout and the overdue-decision flow)*
- Devices: a desktop PC (browser, screens up to 4K) and an Android phone with Helvyx installed as a PWA, reached over Tailscale. *(inferred: desktop browser and 4K usage come from the team-lead brief; Android PWA over Tailscale comes from docs/guides/ANDROID.md)*
- Server: Helvyx itself runs on Debian (a Proxmox container; a Raspberry Pi 4 is the documented target). Server-side instructions such as `apt` are correct; only the browser runs on the desktop PC. (Confirmed by the team lead.)

## Product Purpose

Helvyx collects school and personal information that is scattered across Outlook, Teams, SharePoint, Moodle and an Obsidian vault. It turns it into one hub the owner controls: a Today view, tasks with explicit decisions, a calendar, annotatable documents, notes, and push reminders.

Success means the owner never misses a deadline because it was hidden in another app, and never loses data to a third party. Each day starts in Helvyx, not in five separate inboxes. *(inferred)*

## Positioning

- Self-hosted on the owner's own hardware (a Raspberry Pi 4 or a desktop). The data stays at home. Remote access goes through Tailscale/WireGuard, not a cloud service.
- When a date passes, Helvyx asks explicitly what to do: finish, keep as late, postpone, or remove from Helvyx without touching the source. A missed deadline never disappears silently.
- One Rust binary with the web UI embedded. No npm dependencies and no external CDNs or fonts.

## Operating Context

- Sources:
  - local folders and Obsidian vaults: working;
  - ICS feeds (Moodle, Outlook): working;
  - Microsoft Graph: planned; the school tenant may refuse it, and ICS is the fallback.
- Notifications: ntfy push to the phone (reminders 7/3/1 days before a due date, overdue push, quiet hours, optional daily digest, Terminer/Reporter action buttons) and desktop notifications.
- Typical sessions:
  - a quick check on the phone (a glance, then one or two actions);
  - longer review and planning on the desktop.
- The app must stay usable when the home server is unreachable: it shows an offline screen and never shows stale data.

## Capabilities and Constraints

- Views: Aujourd'hui (Today), Tâches, Calendrier, Boîte de réception, Documents, Notes, Réglages.
- Task lifecycle states: open, late (kept), done, dismissed. Reschedule needs a date and time.
- All UI text and user-facing errors are in French. Code identifiers are in English.
- The API stays behind a session login, except `/`, `/healthz`, `/api/login` and the token ICS feed.
- Assets are embedded in the binary. No external fonts, CDNs or npm runtime dependencies.
- Not yet built: Microsoft Graph ingestion, Obsidian export, native APK, SvelteKit PWA (`web/` is reserved for it).

## Brand Commitments

- Name: Helvyx. The mark is an "H" built from two red/orange uprights and a pale crossbar (`crates/server/assets/icon.svg`).
- Identity: red with black or white, in the Almanach look (a printed almanac page: large date, engraving, thin rules). Two themes — Noir et rouge (default) and Blanc et rouge — plus Automatique, which follows the device; chosen by the owner in Réglages > Apparence, kept per device, decided on 2026-12-22. The team lead and AGENTS.md describe this as binding.
- Voice: informal French, addressing the user as "tu". The tone is calm and reassuring about data safety ("rien n'est supprimé", "la source reste intacte").
- Layout commitments: Today-first, and a fixed app shell where only the content area scrolls.

## Evidence on Hand

- Real app UI: `crates/server/src/dashboard.html`, `crates/server/assets/css/` (sources; `dashboard.css` is compiled from them by `scripts/css.sh` and committed), `crates/server/assets/dashboard.js`.
- Icons: `crates/server/assets/icon.svg`, `icon-maskable.svg` and PNG renders.
- No testimonials, users beyond the owner, metrics or marketing material exist. Do not fabricate any.

## Product Principles

1. Today first: the first screen answers "what needs me now?" before anything else.
2. Decide, don't hide: overdue items get an explicit choice. Nothing is deleted from a source without the owner asking.
3. Home-owned data: nothing leaves the owner's hardware except the ntfy push the owner configures.
4. Same app on both devices: the phone and the 4K desktop get the same capabilities, each laid out for its screen.
5. Honest status: sync errors, offline state and failed notifications are shown plainly, not hidden.

## Accessibility & Inclusion

- WCAG 2.1 AA contrast, visible keyboard focus, touch targets of 44px or more, and support for `prefers-reduced-motion`. *(inferred: these were required in the earlier UI brief from the team lead.)*
