-- The bar: the H and "Helvyx", with a count only when something waits. Hover: preview. Click: open or close the panel.
local common = require("./common.luau")

local function show(data)
  if type(data) ~= "table" then
    return
  end
  local broken = data.message ~= nil and data.message ~= ""
  local waiting = type(data.waiting) == "number" and data.waiting or 0
  local vertical = barWidget.isVertical()
  local kids = { ui.image({ path = "logo.png", width = 20, height = 20, fit = "contain" }) }
  if not vertical then
    local name = { text = "Helvyx" }
    if broken then
      name.color = "outline"
    elseif waiting > 0 then
      name.color = "error"
    end
    table.insert(kids, ui.label(name))
  end
  if waiting > 0 then
    local count = string.format("%d", waiting)
    table.insert(kids, ui.label({ text = vertical and count or ("· " .. count), color = "error" }))
  end
  barWidget.render((vertical and ui.column or ui.row)({ gap = vertical and 2 or 6, align = "center" }, kids))
  local rows = {}
  for _, row in ipairs(data.tooltip or {}) do
    table.insert(rows, { key = row[1], value = row[2] })
  end
  barWidget.setTooltip(rows)
end

noctalia.state.watch(common.KEY, show)

function update()
  noctalia.setUpdateInterval(300000)
  show(noctalia.state.get(common.KEY) or { tooltip = { { "Helvyx", "Chargement…" } } })
  common.fetch(show)
end

function onClick()
  noctalia.togglePanel("local/helvyx:panel")
end
