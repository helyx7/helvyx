-- The panel: today as the page Aujourd'hui says it. Read only; titles are plain text.
local common = require("./common.luau")
local PAGES = { { "today", "Aujourd’hui" }, { "tasks", "Tâches" }, { "calendar", "Agenda" }, { "inbox", "Boîte de réception" } }
local PARAMS = { task = "task", event = "event" }

local data = nil
local loading = false
local render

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

local function link(props, url)
  props.enabled = url ~= nil
  props.onClick = function()
    if url then
      open(url)
    end
  end
  return ui.button(props)
end

local function note(text, color)
  return ui.label({ text = text, color = color or "on_surface_variant", fontSize = 13, maxLines = 4 })
end

local function lines()
  local out = {}
  for s, section in ipairs(data.sections) do
    table.insert(out, ui.label({
      key = "title" .. s,
      text = section.title .. " (" .. section.count .. ")",
      fontWeight = "bold",
      color = section.title == "À décider" and "error" or "on_surface",
    }))
    for r, row in ipairs(section.rows) do
      local param = PARAMS[row.kind]
      local url = nil
      if param and type(row.id) == "number" then
        url = common.url("/?" .. param .. "=" .. string.format("%d", row.id))
      else
        url = common.url("/?view=today")
      end
      local text = row.time == "" and row.title or (row.time .. "  " .. row.title)
      if row.note ~= "" then
        text = text .. " · " .. row.note
      end
      table.insert(out, link({ key = s .. "-" .. r, text = text, variant = "ghost", contentAlign = "start" }, url))
    end
    if section.more > 0 then
      table.insert(out, note("et " .. section.more .. (section.more > 1 and " autres" or " autre")))
    end
  end
  if #out == 0 then
    table.insert(out, note("Rien de prévu aujourd’hui"))
  end
  return out
end

local function pageButton(page)
  local props = { text = page[2], variant = "outline", flexGrow = 1 }
  return link(props, common.url("/?view=" .. page[1]))
end

render = function()
  local kids = {
    ui.row({ gap = 8, align = "center" }, {
      ui.label({ text = data and data.date or "Helvyx", fontWeight = "bold", color = "on_surface", flexGrow = 1 }),
      ui.button({ glyph = "refresh", tooltip = "Actualiser", variant = "ghost", enabled = not loading, onClick = refresh }),
    }),
  }
  if not data then
    table.insert(kids, note("Chargement…"))
  elseif data.message ~= "" then
    table.insert(kids, ui.column({ flexGrow = 1, gap = 10 }, {
      ui.label({ text = data.bar, color = "on_surface", fontWeight = "bold" }),
      note(data.message),
      ui.button({ text = "Réessayer", variant = "primary", enabled = not loading, onClick = refresh }),
    }))
  else
    table.insert(kids, ui.scroll({ flexGrow = 1, gap = 4 }, lines()))
  end
  if not common.url("/") then
    table.insert(kids, note("Liens désactivés : mets l’adresse de Helvyx dans les réglages du plugin."))
  end
  table.insert(kids, ui.row({ gap = 6 }, { pageButton(PAGES[1]), pageButton(PAGES[2]) }))
  table.insert(kids, ui.row({ gap = 6 }, { pageButton(PAGES[3]), pageButton(PAGES[4]) }))
  panel.render(ui.column({ flexGrow = 1, gap = 10, align = "stretch" }, kids))
end

-- Show what was already read at once, then read again.
function onOpen(_context)
  data = noctalia.state.get(common.KEY)
  refresh()
end
