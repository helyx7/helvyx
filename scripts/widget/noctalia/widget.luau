-- The bar: today in one line, a preview on hover. Click: refresh and open Helvyx.
local common = require("./common.luau")
local COLORS = { late = "error", offline = "outline", auth = "outline", config = "outline", empty = "outline" }

local function show(data)
  if type(data) ~= "table" then
    return
  end
  barWidget.setText(data.bar or "")
  barWidget.setColor(COLORS[data.state] or "on_surface")
  local rows = {}
  for _, row in ipairs(data.tooltip or {}) do
    table.insert(rows, { key = row[1], value = row[2] })
  end
  barWidget.setTooltip(rows)
end

noctalia.state.watch(common.KEY, show)

function update()
  noctalia.setUpdateInterval(300000)
  barWidget.setGlyph("calendar")
  common.fetch(show)
end

function onClick()
  local url = common.url("/?view=today")
  if url then
    noctalia.runAsync({ "xdg-open", url })
  end
  update()
end
