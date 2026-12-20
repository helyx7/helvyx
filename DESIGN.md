---
name: Helvyx
description: Self-hosted personal hub, a dark red/black Today-first PWA for desktop and Android.
colors:
  ink-black: "#000000"
  surface: "#0c0c0c"
  surface-raised: "#141414"
  surface-soft: "#070707"
  surface-sunken: "#000000"
  surface-hover: "#1a1a1a"
  surface-active: "#222222"
  line: "#232323"
  line-strong: "#383838"
  line-active: "#ff5268"
  control-line: "#6a6a6a"
  text: "#f2f2f2"
  text-soft: "#d9d9d9"
  muted: "#a0a0a0"
  faint: "#8a8a8a"
  signal-red: "#ff5268"
  signal-red-hover: "#ff8292"
  accent-ink: "#2a080f"
  rose: "#f2aab4"
  ember: "#ff875e"
  warn: "#ffd166"
  danger: "#ff8585"
  good: "#82dfad"
  focus: "#ff8c9b"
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
  xs: "0"
  sm: "0"
  md: "2px"
  lg: "20px"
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
    backgroundColor: "{colors.signal-red}"
    textColor: "{colors.accent-ink}"
    rounded: "{rounded.sm}"
    padding: "9px 16px"
    height: "44px"
  button-primary-hover:
    backgroundColor: "{colors.signal-red-hover}"
    textColor: "{colors.accent-ink}"
  button-secondary:
    backgroundColor: "{colors.surface-raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    padding: "9px 16px"
    height: "44px"
  button-secondary-hover:
    backgroundColor: "{colors.surface-hover}"
  button-quiet:
    backgroundColor: "transparent"
    textColor: "{colors.text-soft}"
    rounded: "{rounded.sm}"
  input:
    backgroundColor: "{colors.surface-sunken}"
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    padding: "10px 12px"
    height: "44px"
  panel:
    backgroundColor: "{colors.surface}"
    rounded: "{rounded.md}"
    padding: "clamp(16px, 1.3vw, 26px)"
  tag:
    backgroundColor: "{colors.surface-soft}"
    textColor: "{colors.text-soft}"
    rounded: "{rounded.pill}"
    padding: "2px 9px"
  nav-item-active:
    backgroundColor: "{colors.surface-active}"
    textColor: "{colors.text}"
    rounded: "{rounded.sm}"
    height: "44px"
---

<!-- Documented in scan mode from crates/server/assets/dashboard.css. The user was not interviewed for the North Star or the color names, as the team lead instructed; those names are proposals to confirm. -->

# Design System: Helvyx

## Overview

**Creative North Star: "The Night Desk"**

Helvyx is the desk lamp left on at home. It is a dark, black workspace where one signal red marks what needs a decision. The surface is quiet so the urgent things read at a glance: overdue counts, the primary action, the active place in the navigation. Density is moderate. Panels hold short scannable rows rather than cards of prose, and the shell stays fixed like an app while only the content scrolls.

The mood is calm, private and direct. Its blacks are neutral, so the red is the only colour that calls. Depth comes from tonal steps between surfaces and hairline borders, not from big shadows. The system scales from a 390px phone to native 4K by growing type, gaps and column counts, never by stretching a phone layout.

**Key Characteristics:**
- Neutral black surfaces in small tonal steps; one red accent.
- System UI type with tight negative tracking on headings and tabular numbers on every count.
- Hairline borders: 1px everywhere, 0.5px row dividers on 2x screens.
- Fixed shell: side rail on desktop, top bar plus bottom tab bar on phone.
- Status color is semantic only: amber for late, salmon for overdue or error, mint for done or healthy.

## Colors

A monochrome black ground with a single signal red. Amber, salmon and mint are reserved for status.

### Primary
- **Signal Red** (#ff5268): the primary button, the active nav icon and its accent bar, the checked switch, the focus glow on inputs, section icons in panel titles, and the selection highlight. It is the only saturated hue that is not a status color.
- **Signal Red Hover** (#ff8292): the hover state of the primary button and of links.
- **Accent Ink** (#2a080f): text on red fills. It is dark, not white, so contrast clears AA on the bright red.

### Secondary
- **Rose** (#f2aab4): soft emphasis on the Today date, week dates on desktop, event times, calendar day headings and the account avatar letter. Task card dates are Muted.
- **Ember** (#ff875e): the second upright of the brand mark only.

### Neutral
- **Ink Black** (#000000): the page background.
- **Surface** (#0c0c0c), **Surface Raised** (#141414), **Surface Soft** (#070707), **Surface Sunken** (#000000): panels, secondary buttons, tags and counters, and input wells, from mid to darkest.
- **Surface Hover** (#1a1a1a) and **Surface Active** (#222222): hover and the selected nav item or filter.
- **Line** (#232323), **Line Strong** (#383838), **Line Active** (#ff5268): panel borders, button borders, and selected-state borders.
- **Control Line** (#6a6a6a): the outline of inputs, selects, switches and the task checkbox. It is at least 3:1 on every surface (WCAG 1.4.11).
- **Text** (#f2f2f2), **Text Soft** (#d9d9d9), **Muted** (#a0a0a0), **Faint** (#8a8a8a): four text levels. Faint is the lowest level allowed for readable text (at least 4.5:1 on Surface).

### Status
- **Warn** (#ffd166): late or kept tasks, scheduled reminders, readiness warnings.
- **Danger** (#ff8585): overdue counts, errors, failed sends.
- **Good** (#82dfad): done tasks, healthy sources, sent reminders.

### Data palette (events)
- Six muted hues (185, 22, 42, 285, 205, 150) tint calendar cards by source, one hue per calendar; a calendar's chosen swatch wins, and an old saved colour maps to the nearest swatch. Manual events keep category hues (350, 12, 28, 42, 318, 285). A manual event's own colour wins over both. Cards use the hue at low saturation for the fill (12% lightness) and border (34%), and a light tint (82%) for the time. They are data, never decoration, and never replace a status colour.

### Named Rules
**The One Red Rule.** Signal Red marks the single most important action or place on a screen. If two reds compete, one becomes a quiet button.

**The Status-Only Rule.** Amber, salmon and mint carry state. They never decorate.

## Typography

**Display Font:** the system UI stack (ui-sans-serif, system-ui, -apple-system, Segoe UI, Roboto, Noto Sans).
**Label/Mono Font:** ui-monospace stack, for the ICS link, inline commands and technical details.

**Character:** a native, no-download sans. Weight and negative tracking give the headings their voice, not the typeface. No external fonts, ever.

### Hierarchy
- **Display** (740, clamp 26–42px, 1.1): one per page, the greeting on Today or the page title.
- **Headline** (720, clamp 19–24px): dialog and form titles.
- **Title** (690, clamp 15.5–18.5px, 1.3): panel titles, sometimes with an 18px red icon.
- **Body** (400–640, clamp 14–16px, 1.5): task titles at 640, descriptions at 400 in Muted. Keep to 68ch.
- **Stat** (760, clamp 20–32px, tabular): the overview counters.
- **Label** (750, 11–12px, 0.12em, uppercase): phone tab captions only. Rail section labels are sentence case, 600, in Faint.
- **Page title** (650, clamp 20–24px): the heading of every view except Today, which uses Display.
- **Small** (12–13px): the floor for every other text (tags, times, hints, meta). Nothing readable goes below 12px.

At 2560px and wider, every step is fixed one size up, for example body 19px and display 50px, so native 4K at 100% scale stays readable.

### Named Rules
**The Tabular Count Rule.** Every number that can change (counts, times, dates in rows) uses tabular figures.

## Layout

- **Desktop:** a fixed 220px side rail and a scrolling main column. Content fills the main column; there is no max-width cap in the code. The side gutter is clamp(16px, 3.2vw, 56px).
- **Today grid:** a primary column and a secondary column (1.45fr / 0.85fr) up to 2199px; the side panels split into two columns from 2200px. Calendar days flow in 2, 3 or 4 columns, and Réglages in 2, 3 or 4.
- **Board (Tâches, Tableau):** five columns from 1200px, with cards and labels that wrap. From 801px to 1199px it scrolls sideways at 260px per column, with a right-edge fade that disappears at the end of the scroll.
- **Phone (800px and narrower):** a sticky top bar and a fixed 5-tab bottom bar. Both are blurred and inset for safe areas. A single column with 16px gutters (12px at 480px and narrower).
- **Phone Today:** Today-first. The Aujourd'hui tasks and « À décider » sit above « 7 derniers jours ». The next-event band hides « Voir l’agenda » to stay compact above the fold.
- **Rhythm:** a 4px spacing scale. Panel and grid gaps are clamp(12px, 1.1vw, 22px).

### Phone architecture
- **Panel counters:** they sit beside the panel title, not on the right, to stay clear of the FAB.
- **More menu:** `#moreDialog` is a bottom sheet with a grab handle.
- **Tab bar:** in `.mobile-nav`, the active tab has a 2px Signal Red line on top and no grey box.
- **FAB:** a 52px rounded square (14px radius) that tucks away on scroll.
- **Top bar:** a quick-sync button.
- **PWA:** theme and background colours are `#000000`, the manifest has app shortcuts, and the shell cache is `v23`.

## Elevation & Depth

The system is mostly flat with tonal layering. Panels are separated from the ground by a flat Surface fill and a 1px Line border. Real shadows are rare and have a purpose:
- **Edge** (`inset 0 1px 0 rgba(255,255,255,.035)`): the lit top edge of panels and cards. It lifts a surface without blur.
- **Lifted** (`0 16px 38px rgba(0,0,0,.32)`): the login and offline panels.
- **Dialog** (`0 24px 60px rgba(0,0,0,.5)`) with a blurred backdrop at 74% black.
- **Glow** (`0 4px 14px rgba(255,82,104,.22)`): only under the primary red button. The brand mark has no glow.

### Named Rules
**The Tonal Step Rule.** Show hierarchy with a lighter surface first, a border second, and a shadow last.

## Shapes

Square corners on buttons, inputs, filters and task cards, 2px on panels, 20px on dialogs and the login panel, and fully round pills for tags and counters. Radii do not grow at 4K; only type and spacing do. The task checkbox is a 24px rounded square (7px radius) with a larger invisible hit area. Dividers between rows are hairlines and are never doubled.

## Motion

One motion system: calm and perceptible, no overshoot, no stagger. Motion explains where something came from or went. It never decorates. Colours use `--dur-fast`, movement `--dur`, surfaces `--dur-slow`.

### Tokens
| Token | Value |
| --- | --- |
| `--dur-fast` | 150ms |
| `--dur` | 230ms |
| `--dur-slow` | 280ms |
| `--dur-exit` | 190ms |
| `--ease-standard`, `--ease-entrance`, `--ease-move` | `cubic-bezier(0.22, 1, 0.36, 1)` |
| `--ease-exit` | `cubic-bezier(0.4, 0, 1, 1)` |

### Where Motion Helps
- Opening and closing dialogs and sheets, using `@starting-style` and `allow-discrete` so both directions animate.
- A phone sheet follows the finger and dismisses on swipe down.
- A phone sheet stays above the keyboard: `visualViewport` sets `--kb-offset`.
- View changes started by the user (a quiet fade with 14–16px of travel), task completion, and the undo countdown.

### Where Motion Hurts
- Zero bounce or spring overshoot.
- Zero list stagger.
- Zero row hover lag.
- No transition on silent refreshes (live events, timers).

### Reduce Motion
Follows the Astryx rules, under `prefers-reduced-motion: reduce` and `html.reduce-motion`. Animated surfaces do not move. With a mouse, changes are instant. On coarse touch, dialogs, sheets and views use an opacity-only cross-fade of 200ms or less.

## Components

### Buttons
- **Shape:** square corners. The minimum height is 44px, or 36px for small buttons (44px on touch screens).
- **Primary:** a Signal Red fill, Accent Ink text, and a soft red glow.
- **Secondary:** a Surface Raised fill with a Line Strong border. Hover moves to Surface Hover.
- **Quiet:** no fill and no border. Hover shows the fill.
- **States:** pressing nudges the button down 1px; a disabled button drops to 58% opacity with a wait cursor. Focus shows a 2px Focus outline offset by 2px.

### Panels
- **Corner style:** 2px. **Background:** flat Surface. **Border:** 1px Line.
- **Header:** a title and a Muted description on the left, a round counter pill on the right (beside the title on phone). The counter turns salmon or amber when it carries status.

### Rows (tasks, events, reminders)
- Hairline dividers between rows and none above the first.
- A task row has a check box on the left; its title is bold; tags and the time follow in Muted, then the action buttons.
- A reminder row has a status icon, the title, the body, tags for status, urgency, type and channel, and a right-aligned time. Skipped reminders are muted to 62%.
- Overdue = a 3px `--danger` bar on the left edge, drawn as an inset shadow so it follows the card's radius, full height, on task rows, board cards, agenda chips, event cards and past-event rows. This is the one exception to the no-one-sided-bar rule. It is never the only cue: the row also shows the « À décider » tag or the red date (`--danger-text`).

- In the ranked Tâches list, only late, priority and done states keep a pill; the normal status is plain Muted text.

### Tags and Counters
- Pill shape, 12px text (the floor), a Line Strong border on Surface Soft. Status variants use a tinted fill with a matching border (overdue/error, late/pending, done/good).

### Inputs
- A Surface Sunken well, a Control Line border and square corners. Text is at least 16px so iOS does not zoom.
- Focus: the border turns Signal Red with a 3px red glow at 22% opacity.
- Selects use an inline SVG chevron. Time and date inputs follow the dark color scheme.

### Switches
- A 44×26px track. When on, the track is Signal Red with a white knob. When off, the track is Surface Raised with a Muted knob.

### Toast
- Bottom-right on desktop, above the tab bar on phone. A task decision (Terminée, Garder en retard, Retirer de Helvyx) shows the toast with an "Annuler" button for 5 seconds before it is sent.

### Disclosure
- Secondary detail (passed checks, older reminders, technical diagnostics, note settings) sits behind a `.rollmenu` accordion: a full-width trigger with `aria-expanded` and a rotating `.rollmenu-chev`. The panel height animates (`grid-template-rows: 0fr → 1fr`) and is `inert` when closed. Open state survives re-renders.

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
- **Rail:** 44px items with an 18px stroke icon and the label. The active item has an Accent Soft fill (12% Signal Red) that fades to the right, Text colour #fff2f4, no border, and a 2px Signal Red bar inset 8px from the top and bottom on its left edge. Section labels are sentence case in Faint, 600.
- **Bottom tabs (phone):** 54px tall, a 22px icon above a small label. The active tab has no fill, a red icon and a 2px Signal Red line on its top edge.
- **Segmented controls and filter tabs:** the selected one has a Surface Active fill and a 2px Signal Red line on its bottom edge. On a phone the task filters scroll on one line.
- **Version pill:** `v` plus the version of the running binary (`/api/config`), in mono 12px Muted. It sits in the rail footer, the phone « Plus » menu and Réglages. Never write a version in the interface.

### Task cards and board
- Five columns: À décider, Aujourd’hui, Cette semaine, Plus tard, Fait. The "À décider" heading is salmon, and the Aujourd’hui heading has a Signal Red underline.
- A card shows its title, then one meta line: priority marks (!!! / !! / ↓), the date in Muted, and tags as neutral pills, and checklist progress as "2/5". Titles break at spaces and at existing hyphens only, never mid-word. A compact "⋯" button opens the move menu, which also works by touch and keyboard. Drag and drop works on desktop.

### Detail sheet
- A right-hand drawer on desktop and a bottom sheet on phone. The title is editable in place. Every field saves on change, and an inline status reads "Enregistré.". Overdue tasks keep their decision buttons in the sheet footer.

### Command palette
- Ctrl+K or "/" opens it from anywhere, and "n" opens a new task. It searches views, actions and tasks. The selected row uses the active-nav treatment: Surface Active fill and a Line Active ring.

### Overview strip (signature)
- One bordered band split into three cells: À décider, Aujourd'hui, Agenda. Each cell has a label on the left and a big tabular count on the right. Counts turn salmon for overdue and amber for today. On a phone, the count sits above the label.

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
- **Don't** introduce a light theme or a second accent hue. The identity is red/black.
- **Don't** use blue or teal neutrals. The greys are neutral.
- **Don't** hide a failed state (sync error, failed send, offline). Show it in its status color, with text, never color alone.
- **Don't** put a red bar down one side of a row or card. Only the active menu item (2px) and the overdue mark (3px, see Rows) carry a red bar on the side; selected tabs and today in the Agenda carry a 2px line on the top or bottom edge; other highlights use a tint plus a full 1px border.
- **Don't** show more than one red primary button in the same view of a screen.
- **Don't** let a decorative shape look like a control. Status marks (the overdue clock) must not look like checkboxes.
