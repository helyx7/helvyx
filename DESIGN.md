---
name: Helvyx
description: Self-hosted personal hub, a Pure Signal Red on Obsidian Black Today-first PWA for desktop and Android.
colors:
  bg: "#050506"
  surface: "#0c0c0f"
  surface-raised: "#141418"
  surface-soft: "#09090b"
  surface-sunken: "#070709"
  surface-hover: "#1c1c22"
  surface-active: "#25252d"
  line: "rgba(255, 255, 255, 0.07)"
  line-strong: "rgba(255, 255, 255, 0.14)"
  control-line: "rgba(255, 255, 255, 0.40)"
  field-line: "#767682"
  faint: "#9292a4"
  ink: "#f7f7fa"
  ink-2: "#cfcfe0"
  ink-3: "#9494a6"
  accent: "#ff2e4c"
  accent-hover: "#ff4763"
  accent-deep: "#d91b38"
  accent-grad-start: "#e31e3e"
  accent-grad-end: "#c71633"
  accent-ink: "#ffffff"
  accent-soft: "rgba(255, 46, 76, 0.15)"
  accent-ring: "rgba(255, 46, 76, 0.45)"
  rose: "#ff8a9b"
  ember: "#ff875e"
  danger: "#ff2e4c"
  warning: "#e8b347"
  ok: "#6ee7a8"
  focus: "#ff2e4c"
typography:
  display:
    fontFamily: "ui-sans-serif, system-ui, -apple-system, BlinkMacSystemFont, Segoe UI, Roboto, Noto Sans, sans-serif"
    fontSize: "clamp(26px, 1.6vw + 19px, 42px)"
    fontWeight: 740
    lineHeight: 1.1
    letterSpacing: "-0.04em"
  headline:
    fontFamily: "ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(19px, 0.5vw + 17px, 24px)"
    fontWeight: 720
    lineHeight: 1.2
    letterSpacing: "-0.025em"
  title:
    fontFamily: "ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(15.5px, 0.25vw + 14.6px, 18.5px)"
    fontWeight: 690
    lineHeight: 1.3
    letterSpacing: "-0.015em"
  body:
    fontFamily: "ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(14px, 0.18vw + 13.4px, 16px)"
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: "ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(11px, 0.1vw + 10.6px, 12px)"
    fontWeight: 750
    letterSpacing: "0.12em"
  stat:
    fontFamily: "ui-sans-serif, system-ui, sans-serif"
    fontSize: "clamp(20px, 1vw + 16px, 32px)"
    fontWeight: 760
    lineHeight: 1
    letterSpacing: "-0.045em"
    fontFeature: "tnum"
  mono:
    fontFamily: "ui-monospace, SF Mono, JetBrains Mono, Menlo, Consolas, monospace"
    fontSize: "clamp(11.5px, 0.14vw + 11px, 13px)"
rounded:
  xs: "6px"
  sm: "10px"
  md: "14px"
  base: "16px"
  lg: "24px"
  pill: "999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "6": "24px"
  "7": "32px"
  "8": "48px"
  tap: "44px"
components:
  button-primary:
    backgroundColor: "linear-gradient(180deg, #e31e3e 0%, #c71633 100%)"
    textColor: "{colors.accent-ink}"
    rounded: "{rounded.sm}"
    padding: "9px 16px"
    height: "44px"
  button-primary-hover:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.accent-ink}"
  button-secondary:
    backgroundColor: "{colors.surface-raised}"
    textColor: "{colors.ink}"
    rounded: "{rounded.sm}"
    padding: "9px 16px"
    height: "44px"
  button-secondary-hover:
    backgroundColor: "{colors.surface-hover}"
  button-quiet:
    backgroundColor: "transparent"
    textColor: "{colors.ink-2}"
    rounded: "{rounded.sm}"
  input:
    backgroundColor: "{colors.surface-sunken}"
    textColor: "{colors.ink}"
    rounded: "{rounded.sm}"
    padding: "10px 12px"
    height: "44px"
  panel:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.base}"
    padding: "clamp(16px, 1.3vw, 26px)"
  tag:
    backgroundColor: "{colors.surface-soft}"
    textColor: "{colors.ink-2}"
    rounded: "{rounded.pill}"
    padding: "2px 9px"
  nav-item-active:
    backgroundColor: "linear-gradient(135deg, rgba(255, 46, 76, 0.20) 0%, rgba(217, 27, 56, 0.08) 100%)"
    textColor: "{colors.ink}"
    rounded: "{rounded.sm}"
    height: "44px"
---

<!-- Documented in scan mode from crates/server/assets/dashboard.css. The user was not interviewed for the North Star or the color names, as the team lead instructed; those names are proposals to confirm. -->

<!-- v3.1: Pure Signal Red on Obsidian Black replaces the Heat (red, orange, yellow) accents. Token values match the `:root` block of crates/server/assets/dashboard.css. -->

# Design System: Helvyx

## Overview

**Creative North Star: "The Night Desk"**

Helvyx is the desk lamp left on at home. It is an obsidian-black, soft-rounded (Linear / Apple Dark) workspace (Pure Signal Red theme) where one signal-red accent marks what needs a decision. The surface is quiet so the urgent things read at a glance: overdue counts, the primary action, the active place in the navigation. Density is moderate. Panels hold short scannable rows rather than cards of prose, and the shell stays fixed like an app while only the content scrolls.

The mood is calm, private and direct. Its blacks are neutral obsidian, so the signal red is the only colour that calls. Depth comes from tonal steps between surfaces and translucent hairline borders, not from big shadows. The system scales from a 390px phone to native 4K by growing type, gaps and column counts, never by stretching a phone layout.

**Key Characteristics:**
- Obsidian-black surfaces in small tonal steps; one signal-red accent (#ff2e4c, gradient #e31e3e to #c71633).
- Soft-rounded shapes everywhere; no square corners.
- Fluid, tactile motion: sliding active pill, press scale, checkbox pop.
- System UI type with tight negative tracking on headings and tabular numbers on every count.
- Hairline borders: 1px everywhere, 0.5px row dividers on 2x screens.
- Fixed shell: side rail on desktop, top bar plus floating bottom dock on phone.
- Status colors: yellow for late, red for overdue or error, mint for done or healthy. They are semantic only, never brand. State always has text too.

## Colors

An obsidian-black ground with a single signal-red accent (Pure Signal Red on Obsidian Black). All values are `:root` tokens. The v3 Heat orange and yellow accents (`--heat-orange` #ff7a1a, `--heat-yellow` #ffc933) are gone from the stylesheet.

### Signal Red
- **Accent** (`--accent` #ff2e4c): the active nav icon, the checked switch, the focus glow on inputs, section icons in panel titles, links on hover and the selection highlight.
- **Accent Gradient** (`--accent-grad`, `linear-gradient(180deg, #e31e3e 0%, #c71633 100%)`): the primary button and `#mobileAddBtn`. White text on it is 4.6:1 to 5.9:1 (AA).
- **Accent Gradient Subtle** (`--accent-grad-subtle`, red at 20% to 8%): the active rail item, the current settings section, gliders and selected palette rows.
- **Accent Hover** (`--accent-hover` #ff4763) and **Accent Deep** (`--accent-deep` #d91b38): hover and the deep end of tints.
- **Accent Ink** (`--accent-ink` #ffffff): bold white text on red fills.
- **Accent Soft** (`--accent-soft`, rgb 255 46 76 at 15%) and **Accent Ring** (`--accent-ring`, rgb 255 46 76 at 45%): tints, glider pills and rings.
- **Focus** (`--focus` #ff2e4c): the 2px focus ring.

### Secondary
- **Rose** (`--rose` #ff8a9b, 7.6:1 on Surface): soft emphasis on the Today date, week dates on desktop, event times, calendar day headings and the account avatar letter. Task card dates are Ink 3.
- **Ember** (#ff875e): the second upright of the brand mark only.

### Neutral
- **Background** (`--bg` #050506): the page.
- **Surface** (`--surface` #0c0c0f), **Surface Raised** (#141418), **Surface Soft** (#09090b), **Surface Sunken** (#070709): panels, raised elements, tags and counters, and input wells.
- **Surface Hover** (#1c1c22) and **Surface Active** (#25252d): hover and the selected item.
- **Line** (`--line`, a white hairline at 7%) and **Line Strong** (`--line-strong`, a white hairline at 14%): panel borders and stronger separators.
- **Control Line** (`--control-line`, rgb 255 255 255 at 40%): control outlines other than form fields; at least 3:1 on Surface.
- **Field Line** (`--field-line` #767682): the outline of inputs, selects, switches and the task checkbox; at least 3:1 on these surfaces (WCAG 1.4.11, 3:1 minimum).
- **Faint** (`--faint` #9292a4): the lowest level for readable text; at least 4.5:1 on every surface, Surface Active included (AA, 4.5:1 minimum).
- **Ink** (`--ink` #f7f7fa), **Ink 2** (`--ink-2` #cfcfe0), **Ink 3** (`--ink-3` #9494a6): primary, secondary and muted text.

### Status (semantic only)
- **Warning** (`--warning` #e8b347): late or kept tasks, scheduled reminders, readiness warnings.
- **Danger** (`--danger` #ff2e4c): overdue counts, errors, failed sends.
- **OK** (`--ok` #6ee7a8): done tasks, healthy sources, sent reminders.

### Legacy aliases
Old names point to the current tokens: `--text` to `--ink`, `--text-soft` to `--ink-2`, `--muted` to `--ink-3`, `--warn` to `--warning`, `--good` to `--ok`.

### Data palette (events)
- Six muted hues (185, 22, 42, 285, 205, 150) tint calendar cards by source, one hue per calendar; a calendar's chosen swatch wins, and an old saved colour maps to the nearest swatch. Manual events keep category hues (350, 12, 28, 42, 318, 285). A manual event's own colour wins over both. Cards use the hue at low saturation for the fill (12% lightness) and border (34%), and a light tint (82%) for the time. They are data, never decoration, and never replace a status colour.

### Named Rules
**The One Signal Rule.** Signal red (`--accent`, `--accent-grad`) is the only brand accent. It marks actions, active places and selection. Keep one red primary button per view; if two compete, one becomes a quiet button.

**The Status Text Rule.** State is always carried by words, a label or an icon, not by color alone. `--warning` yellow and `--ok` mint are for status only, never decoration: the Ctrl K keycap and the selected `.palette-kind` badge use red or neutral tones, not yellow.

## Typography

**Display Font:** the system UI stack (ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, Noto Sans).
**Label/Mono Font:** ui-monospace stack, for the ICS link, inline commands and technical details.

**Character:** a native, no-download sans. Weight and negative tracking give the headings their voice, not the typeface. No external fonts, ever.

### Hierarchy
- **Display** (740, clamp 26–42px, 1.1): one per page, the greeting on Today or the page title.
- **Headline** (720, clamp 19–24px): dialog and form titles.
- **Title** (690, clamp 15.5–18.5px, 1.3): panel titles, sometimes with an 18px accent icon.
- **Body** (400–640, clamp 14–16px, 1.5): task titles at 640, descriptions at 400 in Ink 3. Keep to 68ch.
- **Stat** (760, clamp 20–32px, tabular): the overview counters.
- **Label** (750, 11–12px, 0.12em, uppercase): phone tab captions only. Rail section labels are sentence case, 600, in Ink 3.
- **Page title** (650, clamp 20–24px): the heading of every view except Today, which uses Display.
- **Small** (12–13px): the floor for every other text (tags, times, hints, meta). Nothing readable goes below 12px.

At 2560px and wider, every step is fixed one size up, for example body 19px and display 50px, so native 4K at 100% scale stays readable.

### Named Rules
**The Tabular Count Rule.** Every number that can change (counts, times, dates in rows) uses tabular figures.

## Layout

- **Desktop:** a fixed 220px side rail and a scrolling main column. Content fills the main column; there is no max-width cap in the code. The side gutter is clamp(16px, 3.2vw, 56px).
- **Today grid:** a primary column and a secondary column (1.45fr / 0.85fr) up to 2199px; the side panels split into two columns from 2200px. Calendar days flow in 2, 3 or 4 columns, and Réglages in 2, 3 or 4.
- **Board (Tâches, Tableau):** five columns from 1200px, with cards and labels that wrap. From 801px to 1199px it scrolls sideways at 260px per column, with a right-edge fade that disappears at the end of the scroll.
- **Phone (800px and narrower):** a compact sticky top bar and a floating 5-tab bottom dock. Both are blurred and inset for safe areas. A single column with 16px gutters (12px at 480px and narrower). Cards are spacious, with 16px padding.
- **Phone Today:** Today-first. The Aujourd'hui tasks and « À décider » sit above « 7 derniers jours ». The next-event band hides « Voir l’agenda » to stay compact above the fold.
- **Rhythm:** a 4px spacing scale. Panel and grid gaps are clamp(12px, 1.1vw, 22px).

### Phone architecture
- **Top bar:** compact. In order: `.brand`, the `#mobileSearchBtn` pill (see Search button), the icon-only `#mobileSyncBtn`, then the red `--accent-grad` `#mobileAddBtn` pill (« Nouveau », 44px minimum). At 430px and narrower the brand name hides. At 395px and narrower the add button hides its `span` and becomes a 44×44 orb. There is no floating add button and no full-width red button.
- **Dock:** `.mobile-nav` floats 12px from each side and 10px above the safe area: a 22px radius, frosted dark glass (`rgba(18, 18, 22, .86)`, `blur(22px) saturate(160%)`), a 1px white 10% border and a `0 12px 36px` black 55% shadow. A glider pill slides behind the active tab.
- **Panel counters:** they sit beside the panel title, not on the right.
- **More menu:** `#moreDialog` is a bottom sheet with a grab handle. Pages sit in a grouped `.more-grid` of icon tiles; actions (sync, Assistant, logout and the like) sit below as full-width `.more-actions` rows.
- **PWA:** the `theme-color` meta in `dashboard.html` is `#050506`; `manifest.webmanifest` keeps `#000000` and has app shortcuts, and the shell cache is `helvyx-shell-v25`, the same value in `sw.js` and `dashboard.js`.

## Elevation & Depth

The system is mostly flat with tonal layering. Panels are separated from the ground by a flat Surface fill and a 1px Line border. Real shadows are rare and have a purpose:
- **Edge** (`inset 0 1px 0 rgba(255,255,255,.035)`): the lit top edge of panels and cards. It lifts a surface without blur.
- **Lifted** (`0 16px 38px rgba(0,0,0,.32)`): the login and offline panels.
- **Dialog** (`0 24px 60px rgba(0,0,0,.5)`) with a blurred backdrop at 74% black.
- **Frosted popover:** `···` menus use dark glass (`backdrop-filter: blur() saturate()`), a 1px white hairline and a dialog-like shadow.
- **Glow** (a soft red shadow, on hover): only under the primary button. The brand mark has no glow.

### Named Rules
**The Tonal Step Rule.** Show hierarchy with a lighter surface first, a border second, and a shadow last.

## Shapes

Soft-rounded everywhere; no square corners. Radii do not grow at 4K; only type and spacing do.

| Token | Value | Use |
| --- | --- | --- |
| `--radius-xs` | 6px | checkbox, small chips |
| `--radius-sm` | 10px | buttons, inputs, filters, nav items |
| `--radius-md` | 14px | callouts, code blocks, list cards |
| `--radius` | 16px | panels, cards |
| `--radius-lg` | 24px | dialogs, sheets, login panel |
| `--radius-pill` | 999px | tags, counters, `#mobileAddBtn` |

The task checkbox is a 24px rounded squircle with a larger invisible hit area. Dividers between rows are hairlines and are never doubled.

## Motion

One motion system: fluid and tactile, no overshoot, no stagger. Motion explains where something came from or went, or confirms a touch. It never decorates. Colours use `--dur-fast`, movement `--dur`, surfaces `--dur-slow`.

### Tokens
| Token | Value |
| --- | --- |
| `--dur-fast` | 160ms |
| `--dur` | 250ms |
| `--dur-slow` | 300ms |
| `--dur-exit` | 210ms |
| `--ease-standard`, `--ease-move` | `cubic-bezier(0.22, 1, 0.36, 1)` |
| `--ease-entrance` | `cubic-bezier(0.16, 1, 0.3, 1)` |
| `--ease-exit` | `cubic-bezier(0.4, 0, 1, 1)` |

### Where Motion Helps
- Opening and closing dialogs and sheets, using `@starting-style` and `allow-discrete` so both directions animate.
- A phone sheet follows the finger and dismisses on swipe down.
- A phone sheet stays above the keyboard: `visualViewport` sets `--kb-offset`.
- View changes started by the user (a smooth slide with 16px of travel), task completion, and the undo countdown.
- **Glider:** `.segmented`, `.mobile-nav`, `.installer-tabs`, `.palette-filters` and the phone `.settings-nav` (class `.has-glider`) slide one `.glider` pill under the active item. `syncGliders()` sets `--glider-x`, `--glider-w` and `--glider-o`; the pill has an `--accent-soft` red fill and a 1px red `--accent-ring` border. It moves in `--dur` and fades in `--dur-fast`.
- **Press:** buttons lift on hover and scale to 0.965 when pressed.
- **Checkbox pop:** `.task-mark.is-popping` pulses in scale on check.
- **Menus and accordions:** menus, `···` popovers, sheets, dialogs and `.rollmenu` panels open and close smoothly. The rail collapse (`.is-rail-compact`) animates its width in `--dur`.

### Where Motion Hurts
- Zero bounce or spring overshoot.
- Zero list stagger.
- Zero row hover lag.
- No transition on silent refreshes (live events, timers).

### Reduce Motion
Follows the Astryx rules, under `prefers-reduced-motion: reduce` and `html.reduce-motion`. Animated surfaces do not move, the glider jumps, and press scale and checkbox pop are off. With a mouse, changes are instant. On coarse touch, dialogs, sheets and views use an opacity-only cross-fade of 200ms or less.

## Components

### Buttons
Four tiers, all with a 10px radius (`#mobileAddBtn` is a pill). The minimum height is 44px, or 36px for small buttons (44px on touch screens).
- **Primary (`.btn-primary`):** an `--accent-grad` fill (#e31e3e to #c71633, 4.6:1 to 5.9:1 with white text, AA), bold white Accent Ink (#ffffff) text, and a lift with a soft red glow on hover.
- **Secondary (`.btn`):** a dark obsidian tonal fill.
- **Quiet (`.btn-quiet`):** a ghost: no fill and no border, a soft tint on hover.
- **Icon (`.btn-icon`):** a rounded 44px square with a hidden text label.
- **States:** hover lifts, pressing scales to 0.965; a disabled button drops to 58% opacity with a wait cursor. `:focus-visible` shows a 2px #ff2e4c ring offset by 2px.

### Panels
- **Corner style:** 16px. **Background:** flat Surface. **Border:** 1px Line.
- **Header:** a title and an Ink 3 description on the left, a round counter pill on the right (beside the title on phone). The counter turns red or yellow when it carries status.

### Rows (tasks, events, reminders)
- Hairline dividers between rows and none above the first.
- A task row has a check box on the left; its title is bold; tags and the time follow in Ink 3, then the action buttons.
- A reminder row has a status icon, the title, the body, tags for status, urgency, type and channel, and a right-aligned time. Skipped reminders are muted to 62%.
- Overdue = a 3px `--danger` bar on the left edge, drawn as an inset shadow so it follows the card's radius, full height, on task rows, board cards, agenda chips, event cards and past-event rows. It and the selected command palette row are the only exceptions to the no-one-sided-bar rule. It is never the only cue: the row also shows the « À décider » tag or the red date (`--danger-text`).

- In the ranked Tâches list, only late, priority and done states keep a pill; the normal status is plain Ink 3 text.

### Tags and Counters
- Pill shape, 12px text (the floor), a Line Strong border on Surface Soft. Status variants use a tinted fill with a matching border (overdue/error, late/pending, done/good).

### Inputs
- A Surface Sunken well, a Field Line border and a 10px radius. Text is at least 16px so iOS does not zoom.
- Focus: the border turns Accent with a 3px red glow.
- Selects use an inline SVG chevron. Time and date inputs follow the dark color scheme.

### Switches
- A 44×26px track. When on, the track is Accent with a white knob. When off, the track is Surface Raised with an Ink 3 knob.

### Toast
- Bottom-right on desktop, above the dock on phone. A task decision (Terminée, Garder en retard, Retirer de Helvyx) shows the toast with an "Annuler" button for 5 seconds before it is sent.

### Disclosure
- Secondary detail (passed checks, older reminders, technical diagnostics, note settings) sits behind a `.rollmenu` accordion, drawn as a refined card (Surface fill, 1px Line border, `--radius-md`): a full-width trigger with `aria-expanded` and a rotating `.rollmenu-chev`. The panel height animates (`grid-template-rows: 0fr → 1fr`) and is `inert` when closed. Open state survives re-renders.

### Notes & Documents workspace
- One Obsidian-style view (`#knowledgeView`, `.knowledge-shell`) lists notes and documents together and shares one surface and hover with event cards.
- Markdown renders frontmatter, callouts, wikilinks, tables and code blocks; each code block has a header with its language and a copy button.
- Event, document and note link to each other; links show as `.link-chip`.

### Category patterns
- `[data-pattern]` adds a faint CSS geometric texture (about 3–4% white) to event, note and document surfaces: `meeting`, `note`, `doc`, `study`, `work`, `personal`, `feed`. A category that says something (study, work, personal) wins over the object type. It is never the only cue.

### Reload cooldown
- One 30 second window covers every « reload the sources » gesture (sync button, phone button, pull to refresh). It shows the seconds left (`.sync-cooldown`, `.is-cooldown`) and a toast.

### Installer Wizard
- `dialog.installer-dialog`: tabs, a provider grid, method pills with a reliability badge (« Fiable », « À héberger toi-même », « Solution de repli »), numbered steps, then « Tester la connexion » before « Ajouter et synchroniser ».

### Navigation
- **Rail:** 44px items with an 18px stroke icon and the label. The active item is an `--accent-grad-subtle` pill with Ink text and a red icon, and no 2px left bar. Section labels are sentence case in Ink 3, 600.
- **Collapsible rail (PC):** `#sidebarToggle` toggles `.is-rail-compact` on the shell: the rail shrinks to an icon-only column, labels and section captions hide, each item keeps its accessible name and a tooltip, and the choice persists. The rail also holds an « Assistant » link that opens the sources installer wizard.
- **Bottom dock (phone):** 54px tabs, a 22px icon above a small label. The active tab has an accent icon over the sliding glider pill.
- **Segmented controls and installer tabs:** the selected one sits on the sliding glider pill. **Filter tabs:** the selected one has a Surface Active fill. On a phone the task filters scroll on one line.
- **Version pill:** `v` plus the version of the running binary (`/api/config`), in mono 12px Ink 3. It sits in the rail footer, the phone « Plus » menu and Réglages. Never write a version in the interface.

### Settings navigation
- `.settings-nav` lists the Réglages sections, each with an 18px stroke icon, the label and a one-line summary.
- **PC:** a vertical list beside the content; the current section has a Surface Active fill and a red icon.
- **Phone:** one horizontal, scrollable row of icon chips with a sliding `.glider` under the current one; it never causes page overflow.

### Menus (`···` popovers)
- A `···` button opens a frosted popover (see Elevation) with 44px rows, an icon per row and a red-tinted danger row last.
- It opens inside the viewport: it flips up or left near an edge. Escape, an outside click or a choice closes it.

### Task cards and board
- Five columns: À décider, Aujourd’hui, Cette semaine, Plus tard, Fait. The "À décider" heading is red, and the Aujourd’hui heading has an accent underline.
- A card shows its title, then one meta line: priority marks (!!! / !! / ↓), the date in Ink 3, and tags as neutral pills, and checklist progress as "2/5". Titles break at spaces and at existing hyphens only, never mid-word. A compact "···" button opens the move menu (a frosted popover), which also works by touch and keyboard. Drag and drop works on desktop.

### Detail sheet
- A right-hand drawer on desktop and a bottom sheet on phone. The title is editable in place. Every field saves on change, and an inline status reads "Enregistré.". Overdue tasks keep their decision buttons in the sheet footer.

### Search button (signature)
- **Desktop:** `.palette-trigger` sits at the top of the rail, directly under `.brand`: 42px tall, 12px radius, a red-rimmed border, a #ff2e4c search icon and a neutral Ctrl K keycap pill. In `.is-rail-compact` it becomes an icon-only button.
- **Phone:** `#mobileSearchBtn` (`.mobile-search-btn`) is a 999px red-rimmed pill in `.mobile-topbar`, 44px tall.

### Command palette
- `dialog.palette`, on every screen size: 22px rounded obsidian glass with a 2px `--accent-grad` bar on top. Ctrl+K or "/" opens it from anywhere, and "n" opens a new task.
- A `.palette-clear` button empties the query. `.palette-filters.has-glider` offers Tout, Tâches, Notes & Docs, Agenda, Pages & Actions.
- It searches tasks, notes, documents, events, views and actions.
- The selected row has a red `--accent-soft` tint, a 3px red bar on the left and a red-tinted `.palette-kind` badge.

### Overview strip (signature)
- One bordered band split into three cells: À décider, Aujourd'hui, Agenda. Each cell has a label on the left and a big tabular count on the right. Counts turn red for overdue and yellow (status) for today. On a phone, the count sits above the label.

### Inbox sheet
- A right-hand drawer from 801px, a bottom sheet on phone (800px and narrower).

### Markdown
- Task and event descriptions that use Markdown render through `.doc-rendered`. Collapsed previews strip the raw Markdown syntax.
- The task detail sheet has a sober « Lire » / « Modifier » preview toggle.
- On phone, wide tables scroll horizontally.

## Do's and Don'ts

### Do:
- **Do** use SVG stroke icons (24-unit viewBox, 1.7 stroke, currentColor). Never use emoji or bitmaps in the UI.
- **Do** keep every interactive target 44px or larger on touch screens.
- **Do** respect safe-area insets on every fixed edge.
- **Do** use the motion tokens and follow the Reduce Motion rules (see Motion).
- **Do** write all UI text in French and address the user as "tu".

### Don't:
- **Don't** add web fonts, CDNs or icon fonts. Everything is embedded in the binary.
- **Don't** introduce a light theme or a second brand accent. The identity is signal red on obsidian black; no orange or yellow accents.
- **Don't** use blue or teal neutrals. Neutrals are obsidian grey (at most a faint cool cast, like `--field-line` #767682).
- **Don't** hide a failed state (sync error, failed send, offline). Show it in its status color, with text, never color alone.
- **Don't** put a colored bar down one side of a row or card. Only the overdue mark (3px, see Rows) and the selected command palette row (3px red) carry one; today in the Agenda carries a 2px line on its edge; other highlights use a tint plus a full 1px border.
- **Don't** show more than one red primary button in the same view of a screen.
- **Don't** let a decorative shape look like a control. Status marks (the overdue clock) must not look like checkboxes.
