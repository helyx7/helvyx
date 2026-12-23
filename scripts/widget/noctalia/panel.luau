-- The panel: the page Aujourd'hui in small, Almanach look (ink, paper, thin rules, one red, square corners).
-- Read only; titles are plain text. Buttons are clickable rows, so that they keep the app's colours.
local common = require("./common.luau")

-- From crates/server/assets/css/almanach.css.
local THEMES = {
  noir = { bg = "#0e0c0c", ink = "#f4eeec", ink2 = "#c2b8b5", line = "#f4eeec33", rub = "#ff6f66", fill = "#c3162c", fillInk = "#ffffff" },
  blanc = { bg = "#ffffff", ink = "#171212", ink2 = "#5d5250", line = "#17121230", rub = "#b90f26", fill = "#b90f26", fillInk = "#ffffff" },
}
local DOCK = {
  { "today", "Aujourd’hui", "calendar-event" },
  { "tasks", "Tâches", "list-check" },
  { "calendar", "Agenda", "calendar" },
  { "inbox", "Boîte", "inbox" },
}
local PARAMS = { task = "task", event = "event" }

-- The app's fonts as TTF, with their licences: Noctalia 5.8 accepts a WOFF2 without an error but does not draw it.
local serif = noctalia.loadFont("fonts/playfair.ttf")
local sans = noctalia.loadFont("fonts/franklin.ttf")

local data = nil
local loading = false
local colors = THEMES.noir
local render

local function theme()
  local choice = noctalia.getConfig("theme")
  if THEMES[choice] then
    return THEMES[choice]
  end
  return noctalia.isDarkMode() and THEMES.noir or THEMES.blanc
end

local function text(value, size, color, props)
  props = props or {}
  props.text = value
  props.fontSize = size
  props.color = color or colors.ink
  props.fontFamily = props.fontFamily or sans
  return ui.label(props)
end

local function title(value, size, color, props)
  props = props or {}
  props.fontFamily = serif
  props.fontWeight = "medium"
  return text(value, size, color, props)
end

local function rule(color)
  return ui.box({ height = 1, fill = color or colors.line })
end

local function open(url)
  noctalia.runAsync({ "xdg-open", url })
  panel.close()
end

local function refresh()
  loading = true
  render()
  common.fetch(function(fresh)
    data = fresh
    loading = false
    render()
  end)
end

-- A clickable row. Without an address it shows the same, and does nothing.
local function link(props, url, children)
  if url then
    props.onClick = function()
      open(url)
    end
  end
  return ui.row(props, children)
end

local function header()
  local again = { key = "refresh", padding = 6, align = "center", opacity = loading and 0.4 or 1, tooltip = "Actualiser" }
  if not loading then
    again.onClick = refresh
  end
  return ui.column({ gap = 8 }, {
    ui.row({ gap = 10, align = "center" }, {
      ui.image({ path = "logo.png", width = 28, height = 28, fit = "contain" }),
      title("Helvyx", 20),
      ui.spacer({ flexGrow = 1 }),
      ui.row(again, { ui.glyph({ name = "refresh", size = 18, color = colors.ink }) }),
    }),
    rule(),
  })
end

local function dateBlock()
  return ui.column({ gap = 8 }, {
    ui.row({ gap = 14, align = "center" }, {
      title(data.day or "", 60),
      ui.column({ gap = 0, flexGrow = 1 }, {
        title(data.weekday or "", 22),
        title(data.month or "", 22),
        text(data.week or "", 12, colors.ink2),
      }),
    }),
    rule(colors.ink),
  })
end

-- The app's rubric: a serif title, the count at the right, a rule below (double and red for « À décider »).
local function rubric(section)
  local red = section.title == "À décider"
  local rules = red and { rule(colors.rub), rule(colors.rub) } or { rule(colors.ink) }
  return ui.column({ gap = 4 }, {
    ui.row({ gap = 8, align = "end" }, {
      title(section.title, 19, red and colors.rub or colors.ink),
      ui.spacer({ flexGrow = 1 }),
      text(section.side or "", 12, colors.ink2),
    }),
    ui.column({ gap = 2 }, rules),
  })
end

local function entry(key, row)
  local param = PARAMS[row.kind]
  local url = common.url("/?view=today")
  if param and type(row.id) == "number" then
    url = common.url("/?" .. param .. "=" .. string.format("%d", row.id))
  end
  local about = { text(row.title, 14, colors.ink, { maxWidth = 290, maxLines = 2 }) }
  if row.warn and row.warn ~= "" then
    table.insert(about, text(row.warn, 12, colors.rub, { fontWeight = "semibold" }))
  end
  if row.meta ~= "" then
    table.insert(about, text(row.meta, 12, colors.ink2, { maxWidth = 290, maxLines = 1 }))
  end
  return ui.column({ key = key, gap = 6 }, {
    link({ key = key .. "-link", gap = 10, align = "start", paddingV = 2 }, url, {
      text((row.alert and "¶ " or "") .. row.time, 13, row.alert and colors.rub or colors.ink, { width = 68 }),
      ui.column({ gap = 1, flexGrow = 1 }, about),
    }),
    rule(),
  })
end

local function day()
  local out = { dateBlock() }
  for s, section in ipairs(data.sections) do
    local part = { rubric(section) }
    for r, row in ipairs(section.rows) do
      table.insert(part, entry(s .. "-" .. r, row))
    end
    if section.more > 0 then
      table.insert(part, text("et " .. section.more .. (section.more > 1 and " autres" or " autre"), 12, colors.ink2))
    end
    if #section.rows == 0 and section.empty then
      table.insert(part, title(section.empty[1], 15))
      if section.empty[2] ~= "" then
        table.insert(part, text(section.empty[2], 12, colors.ink2, { maxWidth = 370, maxLines = 2 }))
      end
    end
    table.insert(out, ui.column({ key = "section" .. s, gap = 6 }, part))
  end
  return out
end

local function problem()
  local retry = {
    key = "retry",
    justify = "center",
    paddingV = 10,
    paddingH = 16,
    radius = 0,
    fill = colors.fill,
    opacity = loading and 0.5 or 1,
  }
  if not loading then
    retry.onClick = refresh
  end
  return ui.column({ gap = 10, paddingV = 12 }, {
    title(data.bar or "Helvyx", 20),
    text(data.message, 13, colors.ink2, { maxWidth = 370, maxLines = 4 }),
    ui.row(retry, { text("Réessayer", 14, colors.fillInk, { fontWeight = "semibold" }) }),
  })
end

-- Like the phone dock of the app: an icon over a word, the current page under a red bar.
local function dock()
  local items = {}
  for i, page in ipairs(DOCK) do
    local url = common.url("/?view=" .. page[1])
    local current = i == 1
    local color = current and colors.ink or colors.ink2
    local cell = { key = "dock-" .. page[1], flexGrow = 1, justify = "center", opacity = url and 1 or 0.4 }
    table.insert(items, link(cell, url, {
      ui.column({ gap = 3, align = "center" }, {
        ui.box({ width = 64, height = 3, fill = current and colors.fill or colors.bg }),
        ui.glyph({ name = page[3], size = 18, color = color }),
        text(page[2], 12, color, { fontWeight = current and "semibold" or "normal" }),
      }),
    }))
  end
  return ui.column({ gap = 0 }, { rule(colors.ink), ui.row({ gap = 4 }, items) })
end

render = function()
  colors = theme()
  local kids = { header() }
  if not data then
    table.insert(kids, text("Chargement…", 13, colors.ink2))
  elseif data.message ~= "" then
    table.insert(kids, problem())
  else
    table.insert(kids, ui.scroll({ flexGrow = 1, gap = 18 }, day()))
  end
  if not common.url("/") then
    table.insert(kids, text("Liens désactivés : mets l’adresse de Helvyx dans les réglages du plugin.", 12, colors.ink2, { maxWidth = 370, maxLines = 3 }))
  end
  table.insert(kids, dock())
  panel.render(ui.column({ flexGrow = 1, gap = 12, padding = 14, radius = 0, fill = colors.bg, align = "stretch" }, kids))
end

-- Show what was already read at once, then read again.
function onOpen(_context)
  data = noctalia.state.get(common.KEY)
  refresh()
end
