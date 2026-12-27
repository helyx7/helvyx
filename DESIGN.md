---
name: Helvyx
description: Self-hosted personal hub drawn as a page of a printed almanac. Paper, ink, thin rules, one engraving, one red ink.
themes: [noir, blanc]
colors:
  noir: { leaf: "#0e0c0c", raised: "#1c1919", ink: "#f4eeec", ink2: "#c2b8b5", ctl: "#968a87", rub: "#ff6f66", fill: "#c3162c", focus: "#ffb3ae", sun: "#e8323a" }
  blanc: { leaf: "#f5f2f0", raised: "#ffffff", ink: "#171212", ink2: "#5d5250", ctl: "#80736f", rub: "#b90f26", fill: "#b90f26", focus: "#171212", sun: "#cf1730" }
typography: { display: Playfair, body: Libre Franklin }
---

# Design System: Helvyx (Almanach)

The code is the reference: `crates/server/assets/css/almanach.css` (tokens at the top, then one section per page),
`css/responsive.css` (the shape of blocks and the four screens),
`engrave.js` (pictures) and the markup in `js/*.js`. If this file and the CSS disagree, the CSS is right.

**Tailwind CSS is for new blocks only** (ADR-019). Aujourd'hui was the pilot and stays; the other old screens
keep their hand-written styles and are not converted. The pilot brought no size gain beyond minifying.

- `css/tailwind.css` is the entry. It gives the tokens below their utility names: `text-ink2`, `border-line`, `bg-rub`.
- After a change in `css/` or in a class of `js/*.js`, run `bash scripts/css.sh`. It writes `dashboard.css`, which is
  committed and never edited by hand. `bash scripts/css.sh --check` fails when that file is stale.
- A new block uses utilities in its markup. A component used by several screens (`.btn`, `.panel-header`) stays a class.
- Widths: `max-narrow:` is under 360 px, `max-tablet:` is the phone, `tablet:max-wide:` the tablet, `wide:` 1200 px and up,
  `cockpit:` 1800 px and up (section 4). JavaScript asks `PHONE` and `COCKPIT`, never a number of its own.
- Type: `type-h3`, `type-title` (16/24, 500), `type-body`, `type-small` and `type-meta` are the roles of section 3.

## 1. Idea

A page of a printed almanac, opened at today.

- **Bright element:** the engraved sun, with the large date. One picture per screen at most.
- **Signature:** red ink with a pilcrow (¶) on what needs a decision. Nothing else says "urgent".
- **Quiet part:** everything else is ink on paper. No shadow, no gradient of colour.
- **Square and soft together:** the structure is square, what you press or what is laid on the page is soft (section 4).

## 2. Themes

Two themes, Noir (default) and Blanc, plus Automatique, which follows the system: Noir on dark, Blanc on light.
The choice is saved per device (`helvyx-theme`) and set on `<html data-theme>` before the first paint.
Old saved values `dark` and `light` become Noir and Blanc. A theme changes variables only, never markup or rules.

| Variable | Use |
|---|---|
| `--leaf`, `--bg` | the sheet (`#0e0c0c` on Noir, warm `#f5f2f0` on Blanc), the table around it |
| `--raised` | sheets from the edge, menus, selects, dialogs (`#1c1919` on Noir, `#ffffff` on Blanc) |
| `--ink`, `--ink2` | text and main rules, secondary text |
| `--line` | thin separators, decoration only |
| `--ctl` | edges of controls, 3:1 or more |
| `--rub` | what matters, as text |
| `--fill`, `--fill-ink`, `--fill-up` | main button and current-page rule, text on it, hover |
| `--hover`, `--focus`, `--veil` | hover ground, focus ring, veil behind a dialog |
| `--sun` | the sun and its reflection |
| `--page`, `--card`, `--up` | page ground, soft cards (`--card` + `1px solid var(--line)` on panes, board cards, document heads, Today groups, Agenda days), and raised elements |
| `--soft` | Agenda: line between two hours |
| `--tint`, `--dot` | Agenda: strength of an event's tint, lightness of its dot |
| `--r-card`, `--r-ctl`, `--r-event`, `--r-small` | soft corners: 16 a pane or a dialog, 12 a card or a menu, 10 an event, 8 a button or a field |

Older names such as `--accent`, `--surface` or `--muted` are aliases of these. Use the names above in new code.

Text reaches 4.5:1 (AA) and control edges 3:1 in both themes. Check a new block in both.

## 3. Type

Both fonts are embedded in the binary, with their OFL texts. No request goes to another site.

| Role | Font | Size / line on PC | Phone |
|---|---|---|---|
| Page title `--h1` | Playfair 500 | `clamp()`, 41 at 1440, 48 at most | 30 |
| Rubric `--h2` | Playfair 500 | `clamp()`, 27 at 1440, 28 at most | 24 |
| Group or note title `--h3` | Playfair 500 | 20/24 | same |
| Body, list titles, controls | Libre Franklin 400, 500 for titles | 16/24 | same |
| Secondary | Libre Franklin 400 | 14/20 | same |
| Meta, axis labels | Libre Franklin 400 | 13/18, the floor | same |

- Playfair is for titles, dates, large figures and the index line. Never for a control.
- Figures in lists are lining and tabular. Large dates keep the old-style figures.
- 600 is for main buttons, red marks, unread items and the current choice. No italic or capitals for emphasis.
- Only the two title roles are fluid. Everything from 20 px down has a fixed size.
- Reading text stays at 65 characters wide, whatever the width of the sheet.

## 4. Structure

- Steps: `--space-1..8` (4, 8, 12, 16, 20, 24, 32, 40 px). Column padding `--col` is 28 on PC and 16 on phone. No new raw off-4 px spacing values; 1–2 px stays for hairlines and centering nudges only.
- The page takes the whole width of the screen. Lines and the header touch both edges; text keeps a gutter of `--gutter` (16 to 48 px).

| Square: the structure | Soft: a selection |
|---|---|
| the header lines, rules, the index line, rows, tables, charts, checkboxes, the side sheet | buttons and fields (8), choice strips, menus, board cards, messages (12), the pane beside a list, Today's rubric groups, dialogs (16), the small squares of Régularité (4) |

A soft block never holds another one of the same kind. Today's top-level rubric groups are soft `--card` blocks with 1 px `--line` dividers between rows inside; list pages stay ruled beside one soft `.pane`. There are no pills.

| Rule | Meaning |
|---|---|
| 3px + 1px | under the header, once per screen, edge to edge |
| 3px double | under a page title |
| 1px `--ink` | under a rubric or a group |
| 1px `--line` | between rows and columns |
| 3px `--fill` | the current page, on the index line and the bottom bar |

Four screens. A wider one shows more panes, never longer lines of text.

| | Phone, up to 767 | Tablet, 768 to 1199 | Desktop, 1200 to 1799 | Cockpit, 1800 and up |
|---|---|---|---|---|
| Navigation | bar at the bottom, five entries, "Plus" | index line, Corbeille and Réglages as icons | index line | same |
| Aujourd'hui | one column, the last rubrics folded | date and Agenda, then two columns | three columns | four columns |
| Tâches | list, a task opens as a sheet | list and inspector | same, inspector of 420 px | filters, list, then the inspector above the day; side by side from 2400 px |
| Boîte | list, an item opens as a sheet | list and reader | same, wider reader | list, reader, the day |
| Notes & Docs | list, then the item with a way back | list and item | list, item, its facts or contents | filters, list, item, its facts or contents |
| Statistiques | one column | the lead chart, then two columns | three columns, the lead chart takes two | four columns, the lead chart takes two |
| Sheet | from the bottom | from the right | same | same |

- The facts of a task line up in columns by the width of its list (`@container tasks`), not of the screen.
- Limits under 768 px (640, 480, 400, 380, 359) only fix one component that runs out of room. Do not add another.

Nothing scrolls sideways from 320 to 3840 px, except the board, the filters and the week inside their own area.

## 5. Components

- **Index line** (`nav.index`): under the header, from edge to edge; Corbeille and Réglages at the far end. The current page has more ink weight and the red rule, with `aria-current="page"`. There are no side tabs.
- **One control system:** every button, chip and choice strip is at least 44 px high (`--tap`) on every screen.
  Buttons and chips have corners of 8, a choice strip 12.
  Primary: red fill. Secondary: outlined, the default. Quiet: underlined text, also for what goes to the Corbeille.
  Destructive (`.btn-danger`, red edge): only what cannot be undone. No screen restyles a button.
  Hover and choice change over `--t-touch`; reduced motion removes it.
- **Badge** (`.badge`): a short fact in a small frame with rounded corners (8), words first.
- **Overlap** (`.conflict-mark`): two timed events that share time get the badge « Chevauchement » and a red outline (`.is-conflict`) without hiding the calendar's left colour rail, in Jour,
  Semaine (wrapping below the time when narrow) and Liste. A block of Jour under 130 px (about 2 h 20) or in a narrow column keeps the sign and the outline; its label and tooltip say the word.
- **Page titles** carry no explaining sentence. A subtitle is for a fact (the counts of the Boîte), else it is empty.
- **Buttons** (`.btn`): outlined by default. `.btn-primary` is red: "Nouveau" in the header, the first decision of Aujourd'hui, and the main action of a dialog. Buttons in page titles are outlined. `.btn-quiet` is underlined text.
- **Red mark**: late, passed, error. Always with words. Never for a category or for a number that is fine.
- **Choice strip** (`.segmented`): two to four exclusive choices. The chosen one is inked.
- **Toggle** (`.agenda-toggle`): shows or hides a calendar. On: solid dot and a check. Off: hollow dot.
- **Chips** (`.pick-chip`): one or several choices in the event and task panel and in Notifications. Chosen: inked, with a check when several.
- **Search list** (`.pick-search`): a field and its results. Arrows move, Enter picks, Escape closes the list only.
- **Title of a note**: no box. A line under it when it is being written, pointed at or focused. Its pin and « Supprimer » are beside Lire and Modifier.
- **Text filters** (`.filter-tab`): underline on the current one, count beside it.
- **Selected row**: hover ground and a 3 px ink bar on the left, in Tâches, Boîte and Notes. The row is square. (In the Agenda, a 3 px coloured left bar marks the calendar, not selection.)
- **Pane** (`.pane`): the one soft block of a list page. It shows the chosen row and stays in view. It is not modal: a click on
  a title fills it, « Modifier… » opens the sheet. When its row leaves, it shows the next first row.
- **Current settings section**: hover ground and a 3 px ink bar, like the selected row. Settings have no icons, and no boxes but the hub state.
- **Hub state** (`.health-state`, `.health-problem`): a soft card with a frame. Its edge is red for an error only, beside the words.
- **Board card**: the title, then two lines: the date, then the priority and the labels. The origin is in the task itself. The circle of a done card is quiet.
- **Priority**: the words Très importante, Importante and Basse, in the list and on the board.
- **Agenda blocks**: a day is a card. An event has the soft tint, 3 px left colour rail (`.cal-rail`), round dot (`.dot`), and calendar name in normal `--ink` (from `--hue`),
  its hours, a bold title, and its place. In Jour, blocks under 74 px keep one title line (dot except in a narrow column, where the rail has the colour; calendar name inline where width allows and always in `aria-label`/`title`), while blocks of 74 px or more wrap up to 2–3 lines. A block with little room gives its start only, and ¶ for « à décider » in a narrow column. Empty days in Semaine stay quiet visually (screen-reader text kept) except today. A past event has half the tint and softer ink, never transparency.
  A task has a dashed outline, no fill, and a circle to tick (22 px, 44 px to touch). With an hour, it ends at that hour in Jour. Late is the red text **and** the words « à décider » (¶ in Mois, ! on the phone).
- **Calendar colour**: one hue per calendar, manual events are one calendar. The filter is the legend. Automatic hues keep
  30 degrees apart while there is room; a chosen colour never moves. Text reaches 4.5:1 on every tint, a dot 3:1.
- **Mois below 1200 px** shows no hour for tasks, as for events.
- **Agenda widths**: Semaine is 7 cards in a row from 1200 px, 4 + 3 from 768 px, one per line below. Liste fills columns of 380 px
  or more. Beside the hours of Jour, 300 to 360 px hold whole days, tasks due without an hour and what comes next. On the phone whole days and due tasks are above, and what comes next is only in the hours.
- **Dialogs and sheets**: native `<dialog>`. Focus stays in, Escape and the phone Back close it, focus goes back.
- **Permanent removal** always asks first.
- **Words**: "Reporter" moves the due date. "Me rappeler" moves only the reminder (see `docs/GLOSSARY.md`).

**Icons** are one set, written with `icon()` in `core.js`: a 24 x 24 grid, one stroke of 1.75, round ends and joins, no fill.
Only the brand mark and solid dots (`more`, the point of `alert`) differ. CSS sets the size, never the stroke.

**Charts** use one ink, and the state is in the texture.

- Statistiques has one lead chart, the 14 days: two columns wide or more, a counted axis, the day under each bar, and the totals in words below.
  The other charts are smaller, one column each. On a desktop, Imports takes two to close its row.
- One band of key figures (`.stats-band`) sits above them: the last 14 days, then the tasks as they are now. A figure appears in it once.
- Days: upright bars on a rule. Solid is done, engraved hatching is planned, slanted red hatching with an outline is late.
- The number done is above the bar. Today has a thicker rule and a bold day name. An empty day is only the rule.
- Other bar charts: the current period is solid, the others are engraved.
- Regularity: one square per day, with denser hatching for more tasks. Its small squares have corners of 4, the one soft part of a chart.
- Every chart has a text for screen readers and a `data-chart` name, the hook for motion.

**States**: an empty page says what will appear and offers one action, under one engraved vignette (section 6). An error says what to do. The offline banner sits
above the page, which stays readable. A state is always written in words, never shown by colour alone.

## 6. Engraving and brand

`HelvyxEngrave.engrave({ date, hour, mode, W, H })` returns an SVG string. Same options, same picture, no image file.

- `mode` is `white` on Noir (lines carry light) and `black` on Blanc (lines carry shade). Draw again after a theme change.
- The season follows the month and the sun follows the hour. After sunset there are stars and the moon in its real phase, clear of the mountains.
- It is decoration: `aria-hidden`, and it never carries information alone.

The pages without a session show it on wide screens, under the day and the month, beside the form.

`HelvyxEngrave.vignette({ kind, mode, W, H })` returns a small drawing for an empty page, 96 x 96 px by default and crisp from 64 to 120.

- `kind` is `sun`, `book`, `inbox`, `check`, `calendar`, `chart` or `trash`. Another one returns an empty string.
- Same light as the large engraving, with a contour. Lines stay 4 px apart, so give `W` and `H` in the pixels shown, do not scale it in CSS.
- It takes the ink of the theme (`.engrave-vignette`), never red. One per screen, never beside the large engraving.
- The empty lists of Tâches (`check`), Boîte (`inbox`), Notes & docs (`book`) and Corbeille (`trash`) show it at 96 x 64. The sides are cut at the contour, so the drawing starts in line with its text.

The mark is a slab H on an ink square, with a red sun on its bar. The app, `crates/server/assets/icon*`, the favicons and
`docs/brand/` show the same drawing. In the app the mark takes the colours of the theme; in files it is black on paper white.

## 7. Motion

All motion tokens and styles live in `crates/server/assets/css/w6-motion.css`, and `crates/server/assets/js/motion.js` is the single module that starts, ends or cancels a movement.

| Movement | In | Out | Used for |
|---|---|---|---|
| `press` (`--t-press-in` / `--t-press-out`) | 90 ms | 160 ms | every button, tab, row and tick at pointer down, Enter or Space (`scale(.97)` or 1–2 px) |
| `stretch` (`--t-stretch-in` / `--t-stretch-out`) | 200 ms | 140 ms | icon-only button reveals its accessible name after 80 ms hover, at once on focus, or for 900 ms on touch |
| `page` (`--t-page-in` / `--t-page-out`) | 260 ms | 120 ms | screen content fades and slides 12 px on an opaque surface; header and menu stand still |
| `panel` (`--t-panel-in` / `--t-panel-out`) | 280 ms | 200 ms | menu, folding panel and details |
| `sheet` (`--t-sheet-in` / `--t-sheet-out`) | 280 ms | 180 ms | centered modal rectangle (480 px short, 720 px form/detail) with fixed 12 px blurred backdrop |
| `whoosh` (`--t-whoosh`) | 320 ms | 320 ms | Agenda day/period strip and layout morph (Month, Week, Day, List) |
| `row` (`--t-row-in` / `--t-row-out`) | 240 ms | 200 ms | a line added, finished, removed or undone |

- Curves: arrive `--e-in: cubic-bezier(.22, 1, .36, 1)`, leave `--e-out: cubic-bezier(.4, 0, 1, 1)`, move `--e-move: cubic-bezier(.65, 0, .35, 1)`.
- Theme change fades over `--t-theme` (240 ms) without a blank, white or red wipe.
- Animate only `transform`, `opacity` and `clip-path`. Nothing loops or bounces. Background refreshes never animate.
- `prefers-reduced-motion` and the switch in Réglages set every `--t-*` token to 0 s via `prefersReduced()` in `motion.js`, and everything still works. So a duration is always a token, never a number.

## 8. Do and do not

| Do | Do not |
|---|---|
| Keep red for a decision, an error or the main action | Decorate with red |
| Separate with a rule or with space | Cut a list's rows into individual cards, nest a soft block inside another, or round a rule, a row or a table |
| Write the state in words, then mark it | Rely on colour alone |
| Let a long title wrap, whole words | Cut it in a list or a sheet |
| Keep touch targets at 44 x 44 or more, and respect safe areas | Shrink a target to fit a row |
| Reuse a token | Add a colour, a size or a duration for one screen |
| Write French text, with "tu" | Use emoji, a CDN or an icon font |
