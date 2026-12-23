---
name: Helvyx
description: Self-hosted personal hub drawn as a page of a printed almanac. Paper, ink, thin rules, one engraving, one red ink.
themes: [noir, blanc]
colors:
  noir: { leaf: "#0e0c0c", raised: "#1c1919", ink: "#f4eeec", ink2: "#c2b8b5", ctl: "#968a87", rub: "#ff6f66", fill: "#c3162c", focus: "#ffb3ae", sun: "#e8323a" }
  blanc: { leaf: "#ffffff", raised: "#f7f3f1", ink: "#171212", ink2: "#5d5250", ctl: "#80736f", rub: "#b90f26", fill: "#b90f26", focus: "#171212", sun: "#cf1730" }
typography: { display: Playfair, body: Libre Franklin }
---

# Design System: Helvyx (Almanach)

The code is the reference: `crates/server/assets/css/almanach.css` (tokens at the top, then one section per page),
`engrave.js` (pictures) and the markup in `dashboard.js`. If this file and the CSS disagree, the CSS is right.

**Tailwind CSS is for new blocks only** (ADR-019). Aujourd'hui was the pilot and stays; the other old screens
keep their hand-written styles and are not converted. The pilot brought no size gain beyond minifying.

- `css/tailwind.css` is the entry. It gives the tokens below their utility names: `text-ink2`, `border-line`, `bg-rub`.
- After a change in `css/` or in a class of `dashboard.js`, run `bash scripts/css.sh`. It writes `dashboard.css`, which is
  committed and never edited by hand. `bash scripts/css.sh --check` fails when that file is stale.
- A new block uses utilities in its markup. A component used by several screens (`.btn`, `.panel-header`) stays a class.
- Widths: `max-narrow:` is under 360 px, `max-tablet:` is 800 px and less, `tablet:max-wide:` is 801 to 1240 px.
- Type: `type-h3`, `type-title` (16/24, 500), `type-body`, `type-small` and `type-meta` are the roles of section 3.

## 1. Idea

A page of a printed almanac, opened at today.

- **Bright element:** the engraved sun, with the large date. One picture per screen at most.
- **Signature:** red ink with a pilcrow (¶) on what needs a decision. Nothing else says "urgent".
- **Quiet part:** everything else is ink on paper. No shadow, no rounded box, no gradient of colour.
- **Agenda:** soft rounded blocks instead of rules, see section 5. It is the first page of the new look; the others follow later.

## 2. Themes

Two themes, Noir (default) and Blanc, plus Automatique, which follows the system: Noir on dark, Blanc on light.
The choice is saved per device (`helvyx-theme`) and set on `<html data-theme>` before the first paint.
Old saved values `dark` and `light` become Noir and Blanc. A theme changes variables only, never markup or rules.

| Variable | Use |
|---|---|
| `--leaf`, `--bg` | the sheet, the table around it |
| `--raised` | sheets from the edge, menus, selects |
| `--ink`, `--ink2` | text and main rules, secondary text |
| `--line` | thin separators, decoration only |
| `--ctl` | edges of controls, 3:1 or more |
| `--rub` | what matters, as text |
| `--fill`, `--fill-ink`, `--fill-up` | main button and current-page rule, text on it, hover |
| `--hover`, `--focus`, `--veil` | hover ground, focus ring, veil behind a dialog |
| `--sun` | the sun and its reflection |
| `--page`, `--card`, `--up` | Agenda: the page, a card, what is raised (today, a task) |
| `--soft` | Agenda: line between two hours |
| `--tint`, `--dot` | Agenda: strength of an event's tint, lightness of its dot |
| `--r-card`, `--r-ctl`, `--r-event`, `--r-small` | Agenda corners: 16, 12, 10, 8 px |

Older names such as `--accent`, `--surface` or `--muted` are aliases of these. Use the names above in new code.

Text reaches 4.5:1 (AA) and control edges 3:1 in both themes. Check a new block in both.

## 3. Type

Both fonts are embedded in the binary, with their OFL texts. No request goes to another site.

| Role | Font | Size / line on PC | Phone |
|---|---|---|---|
| Page title `--h1` | Playfair 500 | 40/44 | 30/36 |
| Rubric `--h2` | Playfair 500 | 28/32 | 26/30 |
| Group or note title `--h3` | Playfair 500 | 20/24 | same |
| Body, list titles, controls | Libre Franklin 400, 500 for titles | 16/24 | same |
| Secondary | Libre Franklin 400 | 14/20 | same |
| Meta, axis labels | Libre Franklin 400 | 13/18, the floor | same |

- Playfair is for titles, dates, large figures and the index line. Never for a control.
- Figures in lists are lining and tabular. Large dates keep the old-style figures.
- 600 is for main buttons, red marks, unread items and the current choice. No italic or capitals for emphasis.
- Reading text stays at 64 characters wide, whatever the width of the sheet.

## 4. Structure

- Steps: 4, 8, 12, 16, 20, 24, 32, 40. Column padding `--col` is 28 on PC and 16 on phone.
- Corners are square, except in the Agenda. Elsewhere only the task circle, dots and the sun are round.
- The sheet grows to 1840 px, with a margin of 16 to 24 px around it. The Agenda has no maximum: it takes the whole width.

| Rule | Meaning |
|---|---|
| 3px + 1px double frame | the sheet, once per screen |
| 3px double | under a page title |
| 1px `--ink` | under a rubric or a group |
| 1px `--line` | between rows and columns |
| 3px `--fill` | the current page, on the index line and the bottom bar |

| Region | 1101 and up | 801 to 1100 | 800 and less |
|---|---|---|---|
| Navigation | index line under the header, stays at the top | same, Corbeille and Réglages as icons | flat bar at the bottom, five entries, "Plus" sheet |
| Lists with a page | side by side | side by side, narrower list | list, then page with a way back |
| Sheet | from the right | same | from the bottom |

Nothing scrolls sideways at 320, 390, 768, 1440 or 1920 px, except the board and the week inside their own area.

## 5. Components

- **Index line** (`nav.index`): inside the frame, under the header. The current page has more ink weight and the red rule, with `aria-current="page"`. There are no side tabs.
- **Buttons** (`.btn`): outlined by default. `.btn-primary` is red: "Nouveau" in the header, the first decision of Aujourd'hui, and the main action of a dialog. Buttons in page titles are outlined. `.btn-quiet` is underlined text.
- **Red mark**: late, passed, error. Always with words. Never for a category or for a number that is fine.
- **Choice strip** (`.segmented`): two to four exclusive choices. The chosen one is inked.
- **Text filters** (`.filter-tab`): underline on the current one, count beside it.
- **Selected row**: hover ground and a 3 px ink bar on the left, in Boîte and Notes only.
- **Current settings section**: inverted ink on PC. Settings have no boxes and no icons.
- **Priority**: the words Très importante, Importante and Basse, in the list and on the board.
- **Agenda blocks**: a day is a card. An event has the soft tint and the round dot of its calendar (`tint`, `dot`, from `--hue`),
  its hours, a bold title, its place. A past event has half the tint and softer ink, never transparency.
  A task is neutral grey with a ring (`ring-dot`). Late is the red text **and** the words « à décider » (¶ in Mois, ! on the phone).
- **Calendar colour**: one hue per calendar, manual events are one calendar. The filter is the legend. Automatic hues keep
  30 degrees apart while there is room; a chosen colour never moves. Text reaches 4.5:1 on every tint, a dot 3:1.
- **Agenda widths**: Semaine is 7 cards in a row from 1241 px, 4 + 3 from 801 px, one per line below. Liste fills columns of 380 px
  or more. Beside the hours of Jour, 300 to 360 px hold whole days, due tasks and what comes next; on the phone they are above.
- **Dialogs and sheets**: native `<dialog>`. Focus stays in, Escape and the phone Back close it, focus goes back.
- **Permanent removal** always asks first.
- **Words**: "Reporter" moves the due date. "Me rappeler" moves only the reminder (see `docs/GLOSSARY.md`).

**Charts** use one ink, and the state is in the texture.

- Seven days: upright bars on a rule. Solid is done, engraved hatching is planned, red is late.
- The number done is above the bar. Today has a thicker rule and a bold day name. An empty day is only the rule.
- Other bar charts: the current period is solid, the others are engraved.
- Regularity: one square per day, with denser hatching for more tasks.
- Every chart has a text for screen readers.

**States**: an empty page says what will appear and offers one action. An error says what to do. The offline banner sits
above the page, which stays readable. A state is always written in words, never shown by colour alone.

## 6. Engraving and brand

`HelvyxEngrave.engrave({ date, hour, mode, W, H })` returns an SVG string. Same options, same picture, no image file.

- `mode` is `white` on Noir (lines carry light) and `black` on Blanc (lines carry shade). Draw again after a theme change.
- The season follows the month and the sun follows the hour. After sunset there are stars and the moon in its real phase, clear of the mountains.
- It is decoration: `aria-hidden`, and it never carries information alone.

The mark is a slab H on an ink square, with a red sun on its bar. The app, `crates/server/assets/icon*`, the favicons and
`docs/brand/` show the same drawing. In the app the mark takes the colours of the theme; in files it is black on paper white.

## 7. Motion

| Token | Value | Used for |
|---|---|---|
| `--t-touch` | 120 ms | hover, press, tick |
| `--t-out` | 180 ms | anything that leaves |
| `--t-in` | 320 ms | anything that arrives |
| `--t-ink` | 520 ms | ink stroke, theme change |

- A page change follows the order of the index: to the right for a later page, to the left for an earlier one.
- Animate only `transform`, `opacity` and `clip-path`. Nothing loops or bounces. Background refreshes never animate.
- `prefers-reduced-motion` and the switch in Réglages remove the movement. Everything still works.

## 8. Do and do not

| Do | Do not |
|---|---|
| Keep red for a decision, an error or the main action | Decorate with red |
| Separate with a rule or with space | Put blocks in cards with a background, outside the Agenda |
| Write the state in words, then mark it | Rely on colour alone |
| Let a long title wrap, whole words | Cut it in a list or a sheet |
| Keep touch targets at 44 x 44 or more, and respect safe areas | Shrink a target to fit a row |
| Reuse a token | Add a colour, a size or a duration for one screen |
| Write French text, with "tu" | Use emoji, a CDN or an icon font |
