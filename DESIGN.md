---
name: Helvyx
description: Self-hosted personal hub in two styles, Retro-futurism and Acid graphics, each in Black and in White.
styles: [retro, acid]
themes: [noir, blanc]
colors: at the top of css/style-retro.css and css/style-acid.css
---

# Design System: Helvyx

The code is the reference: `crates/server/assets/css/base.css` (tokens, then one section per page, in plain shapes),
`css/responsive.css` (the four screens), `css/style-panels.css` (what the styles share), `css/style-retro.css` and `css/style-acid.css`,
and the markup in `js/*.js`. If this file and the CSS disagree, the CSS is right.

**Tailwind CSS is for new blocks only** (ADR-019). Aujourd'hui was the pilot and stays; the other old screens
keep their hand-written styles and are not converted. The pilot brought no size gain beyond minifying.

- `css/tailwind.css` is the entry. It gives the tokens below their utility names: `text-ink2`, `border-line`, `bg-rub`.
- After a change in `css/` or in a class of `js/*.js`, run `bash scripts/css.sh`. It writes `dashboard.css`, which is
  committed and never edited by hand. `bash scripts/css.sh --check` fails when that file is stale.
- A new block uses utilities in its markup. A component used by several screens (`.btn`, `.panel-header`) stays a class.
- Widths: `max-narrow:` is under 360 px, `max-tablet:` is the phone, `tablet:max-wide:` the tablet, `wide:` 1200 px and up,
  `cockpit:` 1800 px and up (section 3). JavaScript asks `PHONE` and `COCKPIT`, never a number of its own.
- Type: `type-h3`, `type-title` (16/24, 500), `type-body`, `type-small` and `type-meta` are the roles of section 2.

## The styles

A person chooses a style and a theme, on each device: header button beside « Nouveau », « Plus » on the phone, Réglages › Apparence.
Without a choice: Rétro-futurisme, and the theme of the system.

| `data-skin` | Idea | Fonts: titles, text | Files |
|---|---|---|---|
| `retro` | The optimistic future of the seventies: red enamel around a rounded screen, a flap clock, a city on a hill. Amber means « à décider », red is a danger | Gugi, Figtree | `css/style-retro.css`, `css/style-panels.css` |
| `acid` | A flyer of the late 2010s: black, silver, one hot red, cast chrome figures, hard rules | Syne, Archivo, Martian Mono for hours and counts | `css/style-acid.css`, `css/style-panels.css` |

How it works:

- `<html data-skin data-theme>` is set by the small script at the top of `dashboard.html` and `setup.html`, before the first paint. It also gives the colour of the browser bar and preloads the fonts of that style only. `js/look.js` changes both later.
- An unknown style kept on a device, such as `almanach` of older versions, becomes `retro`; the theme stays.
- The markup and the scripts never ask which style is on. They give places that a style fills or leaves empty: `.art[data-art="top|hero|empty"]`, `.digit[data-d]`, `.hero-clock`, `[data-cal="0..8"]`, `.look-pic[data-skin]`.
- `base.css`, `responsive.css` and the `w6-*.css` files hold the layout of the app for every style. The style files come in the last CSS layer (`styles`), so they win without `!important`.
- `style-panels.css` is what the styles share: pages made of panels, the shapes of the calendars, the date as a picture.
- Each style has the same functions, words, order of reading and targets of 44 px. The movements of section 6 are the same.

Variables a style gives, besides those of section 1:

| Variable | Use |
|---|---|
| `--rule` | structural lines (`--line` stays the thin separator) |
| `--error`, `--now` | danger and errors, the line of the present hour (`--rub` is what waits for a decision) |
| `--mark`, `--mark-ink`, `--fill-edge` | ground of a warning and its text, edge of the main button |
| `--font`, `--font-display`, `--h1` `--h2` `--h3` | text, titles, the three title roles |
| `--frame`, `--pad`, `--gutter`, `--head`, `--stick`, `--nav-w` | edge and padding of a panel, page gutter, height of the header, where sticky parts stop, width of a side menu |
| `--rail`, `--rail-r`, `--rail-inset`, `--rail-room` | the bar of a calendar on an event |
| `--small`, `--hero` | pictures from `/art/` |

A calendar is never told by colour alone. In Rétro-futurisme each of the nine marks has its own shape and hue; in Graphisme acide the
hue gives a pattern in ink. The name is always written too.

**Add a style**

1. `css/style-<name>.css`: the two colour lists, fonts, radii and sizes at the top, then the shapes, and its `.look-pic`. Import it in `css/tailwind.css` in `layer(styles)`.
2. Its line in `STYLES` (`js/look.js`), and its line in the script of `dashboard.html` and `setup.html` (two bar colours, fonts to preload).
3. Fonts and pictures in `assets/fonts/` (with the licence) and `assets/art/`, then in `src/style_files.rs` and `SHELL` of `sw.js`. A test compares the two lists.
4. Its French name with a line in `js/i18n.js`, its two looks in `LOOKS` of `scripts/test-styles.mjs`, then run that test.

## 1. Themes

Black (`noir`), White (`blanc`) and Automatic (default), which follows the system.
The choice is saved per device (`helvyx-theme`) and set on `<html data-theme>` before the first paint.
Old saved values `dark` and `light` become Black and White. A theme changes variables only, never markup or rules.

| Variable | Use |
|---|---|
| `--page`, `--bg`, `--leaf` | the ground of a page |
| `--card`, `--raised`, `--up` | panels; dialogs, menus and fields; what is raised on a panel (events, the chosen row) |
| `--ink`, `--ink2` | text, secondary text |
| `--line`, `--soft` | thin separators, the line between two hours: decoration only |
| `--ctl` | edges of controls, 3:1 or more |
| `--rub` | what waits for a decision, as text |
| `--fill`, `--fill-ink`, `--fill-up` | main button, text on it, hover |
| `--hover`, `--focus`, `--veil` | hover ground, focus ring, veil behind a dialog |
| `--chrome` | the bar of the browser |
| `--dot` | lightness of the mark of a calendar |
| `--r-card`, `--r-ctl`, `--r-event`, `--r-small` | corners of a panel, a control, an event, a small part |

Older names such as `--accent`, `--surface` or `--muted` are aliases of these. Use the names above in new code.

Text reaches 4.5:1 (AA) and control edges 3:1 in every style and theme. `scripts/test-styles.mjs` measures the text.

## 2. Type

The fonts are embedded in the binary, with their OFL texts. No request goes to another site.

| Role | Size / line |
|---|---|
| `--h1`, `--h2`, `--h3` | each style gives them, with a smaller set for the phone |
| Body, list titles, controls | 16/24, 500 or 600 for titles |
| Secondary | 14/20 |
| Meta, axis labels | 13/18, the floor |

- The display font is for page titles, panel titles, dates and large figures. Never for a control.
- Figures in lists are lining and tabular. 600 is for main buttons, marks, unread items and the current choice. No italic or capitals for emphasis.
- Reading text stays at 65 characters wide, whatever the width of the sheet.

## 3. Structure

- Steps: `--space-1..8` (4, 8, 12, 16, 20, 24, 32, 40 px). Column padding `--col` is 28 on PC and 16 on phone. No new raw off-4 px spacing values; 1–2 px stays for hairlines and centering nudges only.
- The page takes the whole width of the screen. Text keeps a gutter of `--gutter`.

A page is a head and panels. A panel never holds another panel; its rows are separated by a thin `--line`. The corners, the edge and the ground of a panel are those of the style.

Four screens. A wider one shows more panes, never longer lines of text.

| | Phone, up to 767 | Tablet, 768 to 1199 | Desktop, 1200 to 1799 | Cockpit, 1800 and up |
|---|---|---|---|---|
| Navigation | bar at the bottom, five entries, "Plus" | Retro: a narrow side menu with icons over words. Acid: a ruled strip under the header | Retro: a side menu. Acid: the strip | same |
| Aujourd'hui | one column, the last rubrics folded | the date, then two columns | Retro: the date over three columns. Acid: the date in the first of three | four columns |
| Tâches | list, a task opens as a sheet | list and inspector | same, inspector of 420 px | filters, list, then the inspector above the day; side by side from 2400 px |
| Boîte | list, an item opens as a sheet | list and reader | same, wider reader | list, reader, the day |
| Notes & Docs | list, then the item with a way back | list and item | list, item, its facts or contents | filters, list, item, its facts or contents |
| Statistiques | one column | the lead chart, then two columns | three columns, the lead chart takes two | four columns, the lead chart takes two |
| Sheet | from the bottom | from the right | same | same |

- The facts of a task line up in columns by the width of its list (`@container tasks`), not of the screen.
- Limits under 768 px (640, 480, 400, 380, 359) only fix one component that runs out of room. Do not add another.

Nothing scrolls sideways from 320 to 3840 px, except the board, the filters and the week inside their own area.

## 4. Components

- **Menu** (`nav.index`, `.mobile-nav`): the current page is filled, with `aria-current="page"`. The count of a page is beside its name.
- **One control system:** every button, chip and choice strip is at least 44 px high (`--tap`) on every screen.
  Primary: red fill. Secondary: outlined, the default. Quiet: underlined text, also for what goes to the Corbeille.
  Destructive (`.btn-danger`, edge and text in `--error`): only what cannot be undone. No screen restyles a button.
  Hover and choice change over `--t-touch`; reduced motion removes it.
- **Badge** (`.badge`): a short fact in a small frame, words first.
- **Overlap** (`.conflict-mark`): two timed events that share time get the badge « Chevauchement » and an outline in `--rub` (`.is-conflict`) without hiding the bar of the calendar, in Jour,
  Semaine (wrapping below the time when narrow) and Liste. A block of Jour under 130 px (about 2 h 20) or in a narrow column keeps the sign and the outline; its label and tooltip say the word.
- **Page titles** carry no explaining sentence. A subtitle is for a fact (the counts of the Boîte), else it is empty.
- **Buttons** (`.btn`): outlined by default. `.btn-primary` is filled: "Nouveau" in the header, the first decision of Aujourd'hui, and the main action of a dialog. Buttons in page titles are outlined. `.btn-quiet` is underlined text.
- **Mark** (`--rub`, with a triangle): late, passed. Errors take `--error`. Always with words. Never for a category or for a number that is fine.
- **Choice strip** (`.segmented`): two to four exclusive choices. The chosen one is inked.
- **Toggle** (`.agenda-toggle`): shows or hides a calendar. On: a check. Off: a dashed edge and a pale mark.
- **Chips** (`.pick-chip`): one or several choices in the event and task panel and in Notifications. Chosen: inked, with a check when several.
- **Search list** (`.pick-search`): a field and its results. Arrows move, Enter picks, Escape closes the list only.
- **Title of a note**: no box. A line under it when it is being written, pointed at or focused. Its pin and « Supprimer » are beside Lire and Modifier.
- **Text filters** (`.filter-tab`): the current one is inked, count beside it.
- **Selected row** in Tâches, Boîte and Notes: `--up` as ground, with an outline in Retro and a thick ink bar in Acid. (In the Agenda a bar at the left marks the calendar, not the selection.)
- **Pane** (`.pane`): the panel beside a list. It shows the chosen row and stays in view. It is not modal: a click on
  a title fills it, « Modifier… » opens the sheet. When its row leaves, it shows the next first row.
- **Current settings section**: inked. Settings have no icons.
- **Hub state** (`.health-state`, `.health-problem`): a card with a frame. Its edge takes `--error` for an error only, beside the words.
- **Board card**: the title, then two lines: the date, then the priority and the labels. The origin is in the task itself. The circle of a done card is quiet.
- **Priority**: the words Très importante, Importante and Basse, in the list and on the board.
- **Agenda blocks**: a day is a card. An event has the bar of its calendar (`.cal-rail`), its mark (`.dot`), and the calendar name in normal `--ink`,
  its hours, a bold title, and its place. In Jour, blocks under 74 px keep one title line (dot except in a narrow column, where the rail has the colour; calendar name inline where width allows and always in `aria-label`/`title`), while blocks of 74 px or more wrap up to 2–3 lines. A block with little room gives its start only, and ¶ for « à décider » in a narrow column. Empty days in Semaine stay quiet visually (screen-reader text kept) except today. A past event has softer ink, never transparency.
  A task has a dashed outline, no fill, and a circle to tick (22 px, 44 px to touch). With an hour, it ends at that hour in Jour. Late is the text in `--rub` **and** the words « à décider » (¶ in Mois, ! on the phone).
- **Calendar colour**: one hue per calendar, manual events are one calendar. The filter is the legend. Automatic hues keep
  30 degrees apart while there is room; a chosen colour never moves. A mark reaches 3:1 on its ground.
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
- Days: upright bars on a rule. Solid is on time, slanted hatching with an outline is after the due date, an outline alone has no due date.
- The number done is above the bar. Today has a thicker rule and a bold day name. An empty day is only the rule.
- Other bar charts: the current period is solid, the others are hatched.
- Regularity: one square per day, with denser hatching for more tasks. Its small squares have corners of 4.
- Every chart has a text for screen readers and a `data-chart` name, the hook for motion.

**States**: an empty page says what will appear and offers one action, under one drawing of the style (`.art[data-art="empty"]`). An error says what to do. The offline banner sits
above the page, which stays readable. A state is always written in words, never shown by colour alone.

## 5. Pictures and brand

- The date is the picture of Aujourd'hui and of the sign-in page: `.digit[data-d]` holds one figure, which a style draws as a flap (Retro) or in cast chrome (Acid).
- `.art` boxes are empty in the markup and filled by CSS from `/art/`. They are decoration, never information. One picture per screen.
- `.brand-mark` is drawn by the style. The files (`icon*`, the favicons, `docs/brand/`) show one mark for both: the two posts and the dot of the Retro H, cream on red.

## 6. Motion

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
- The blur behind a dialog stays. After three slow openings in a row on a device (`helvyx-slow-openings`) only the veil is left; one normal opening sets the count back to 0.
- A change of style or theme fades over `--t-theme` (240 ms) without a blank, white or red wipe.
- Animate only `transform`, `opacity` and `clip-path`. Nothing loops or bounces. Background refreshes never animate.
- `prefers-reduced-motion` and the switch in Réglages set every `--t-*` token to 0 s via `prefersReduced()` in `motion.js`, and everything still works. So a duration is always a token, never a number.

## 7. Do and do not

| Do | Do not |
|---|---|
| Give what waits, a danger and the main action their own variable | Use their colours for anything else |
| Separate rows with a thin line or with space | Cut a list's rows into individual cards, or nest a panel in another |
| Write the state in words, then mark it | Rely on colour alone |
| Let a long title wrap, whole words | Cut it in a list or a sheet |
| Keep touch targets at 44 x 44 or more, and respect safe areas | Shrink a target to fit a row |
| Reuse a token | Add a colour, a size or a duration for one screen |
| Write French text, with "tu" | Use emoji, a CDN or an icon font |
