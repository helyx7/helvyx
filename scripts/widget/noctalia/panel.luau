-- The panel: the page Aujourd'hui in small, in Retro-futurism: a red shell around a rounded screen, a flap clock, cards.
-- Read only; titles are plain text. Buttons are clickable rows, so that they keep the app's colours.
local common = require("./common.luau")

-- The colours of css/style-retro.css.
local THEMES = {
  noir = {
    shell = "#5e0a17", shellInk = "#f7edea", bg = "#0e0b0b", card = "#1b1515", ink = "#f7edea", ink2 = "#c2aeaa", line = "#3d302f",
    rub = "#ffc45c", mark = "#f4bd3f", fill = "#f0384a", fillInk = "#150c0c", key = "#f0384a", keyInk = "#150c0c", plate = "#8c1022", plateInk = "#fff3da",
  },
  blanc = {
    shell = "#c4122d", shellInk = "#ffffff", bg = "#f3eeeb", card = "#fffdfb", ink = "#1e1212", ink2 = "#65504e", line = "#e3d6d2",
    rub = "#7a4700", mark = "#f2b632", fill = "#c4122d", fillInk = "#ffffff", key = "#fff3da", keyInk = "#1e1212", plate = "#211815", plateInk = "#fff3da",
  },
}
local DOCK = {
  { "today", "Aujourd’hui", "calendar-event" },
  { "tasks", "Tâches", "list-check" },
  { "calendar", "Agenda", "calendar" },
  { "inbox", "Boîte", "inbox" },
}
local PARAMS = { task = "task", event = "event" }

-- The app's fonts as TTF, with their licences: Noctalia 5.8 accepts a WOFF2 without an error but does not draw it.
-- Gugi has no accents, so it writes the name and the day only.
local gugi = noctalia.loadFont("fonts/gugi.ttf")
local sans = noctalia.loadFont("fonts/figtree.ttf")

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
  props.fontWeight = "semibold"
  return text(value, size, color, props)
end

local function rule()
  return ui.box({ height = 1, fill = colors.line })
end

local function card(props, children)
  props.fill = colors.card
  props.radius = 18
  props.padding = 14
  return ui.column(props, children)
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
  return ui.row({ gap = 10, align = "center", paddingH = 8 }, {
    ui.image({ path = "logo.png", width = 28, height = 28, fit = "contain" }),
    text("Helvyx", 20, colors.shellInk, { fontFamily = gugi }),
    ui.spacer({ flexGrow = 1 }),
    ui.row(again, { ui.glyph({ name = "refresh", size = 18, color = colors.shellInk }) }),
  })
end

-- The flap clock of the app: one plate per figure.
local function dateBlock()
  local plates = {}
  for figure in (data.day or ""):gmatch("%d") do
    table.insert(plates, ui.row({ width = 48, height = 64, justify = "center", align = "center", radius = 10, fill = colors.plate }, {
      text(figure, 46, colors.plateInk, { fontFamily = gugi }),
    }))
  end
  return card({}, {
    ui.row({ gap = 14, align = "center" }, {
      ui.row({ gap = 4 }, plates),
      ui.column({ gap = 0, flexGrow = 1 }, {
        title(data.weekday or "", 20),
        title(data.month or "", 20),
        text(data.week or "", 12, colors.ink2),
      }),
    }),
  })
end

local function rubric(section)
  return ui.row({ gap = 8, align = "end" }, {
    title(section.title, 17),
    ui.spacer({ flexGrow = 1 }),
    text(section.side or "", 12, colors.ink2),
  })
end

local function entry(key, row)
  local param = PARAMS[row.kind]
  local url = common.url("/?view=today")
  if param and type(row.id) == "number" then
    url = common.url("/?" .. param .. "=" .. string.format("%d", row.id))
  end
  local about = { text(row.title, 14, colors.ink, { maxWidth = 262, maxLines = 2 }) }
  if row.warn and row.warn ~= "" then
    table.insert(about, text(row.warn, 12, colors.rub, { fontWeight = "semibold" }))
  end
  if row.meta ~= "" then
    table.insert(about, text(row.meta, 12, colors.ink2, { maxWidth = 262, maxLines = 1 }))
  end
  local when = { text(row.time, 13, row.alert and colors.rub or colors.ink) }
  if row.alert then
    table.insert(when, 1, ui.glyph({ name = "alert-triangle", size = 13, color = colors.rub }))
  end
  return ui.column({ key = key, gap = 6 }, {
    rule(),
    link({ key = key .. "-link", gap = 10, align = "start", paddingV = 2 }, url, {
      ui.row({ width = 72, gap = 4, align = "center" }, when),
      ui.column({ gap = 1, flexGrow = 1 }, about),
    }),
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
        table.insert(part, text(section.empty[2], 12, colors.ink2, { maxWidth = 340, maxLines = 2 }))
      end
    end
    -- The first section is always "to decide", in every language.
    local waits = s == 1 and #section.rows > 0
    table.insert(out, card({ key = "section" .. s, gap = 6, border = waits and colors.mark or colors.card, borderWidth = 2 }, part))
  end
  return out
end

local function problem()
  local retry = {
    key = "retry",
    justify = "center",
    paddingV = 10,
    paddingH = 16,
    radius = 22,
    fill = colors.fill,
    opacity = loading and 0.5 or 1,
  }
  if not loading then
    retry.onClick = refresh
  end
  return card({ gap = 10 }, {
    title(data.bar or "Helvyx", 20),
    text(data.message, 13, colors.ink2, { maxWidth = 340, maxLines = 4 }),
    ui.row(retry, { text("Réessayer", 14, colors.fillInk, { fontWeight = "semibold" }) }),
  })
end

-- Like the phone dock of the app: an icon over a word on the shell, the current page on a key.
local function dock()
  local items = {}
  for i, page in ipairs(DOCK) do
    local url = common.url("/?view=" .. page[1])
    local current = i == 1
    local color = current and colors.keyInk or colors.shellInk
    local cell = { key = "dock-" .. page[1], flexGrow = 1, justify = "center", paddingV = 6, radius = 18, opacity = url and 1 or 0.6 }
    if current then
      cell.fill = colors.key
    end
    table.insert(items, link(cell, url, {
      ui.column({ gap = 3, align = "center" }, {
        ui.glyph({ name = page[3], size = 18, color = color }),
        text(page[2], 12, color, { fontWeight = current and "semibold" or "normal" }),
      }),
    }))
  end
  return ui.row({ gap = 4 }, items)
end

render = function()
  colors = theme()
  local kids = {}
  if not data then
    table.insert(kids, text("Chargement…", 13, colors.ink2))
  elseif data.message ~= "" then
    table.insert(kids, problem())
  else
    table.insert(kids, ui.scroll({ flexGrow = 1, gap = 8 }, day()))
  end
  if not common.url("/") then
    table.insert(kids, text("Liens désactivés : mets l’adresse de Helvyx dans les réglages du plugin.", 12, colors.ink2, { maxWidth = 360, maxLines = 3 }))
  end
  local screen = ui.column({ flexGrow = 1, gap = 10, padding = 8, radius = 24, fill = colors.bg, align = "stretch" }, kids)
  panel.render(ui.column({ flexGrow = 1, gap = 10, padding = 10, radius = 0, fill = colors.shell, align = "stretch" }, { header(), screen, dock() }))
end

-- Show what was already read at once, then read again.
function onOpen(_context)
  data = noctalia.state.get(common.KEY)
  refresh()
end
