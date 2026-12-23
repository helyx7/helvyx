-- Shows the output of ~/.local/bin/helvyx-widget (Waybar JSON) in the bar. Click: refresh and open the address set in the widget settings.
local COLORS = { late = "error", offline = "outline", auth = "outline", config = "outline", empty = "outline" }

local function plain(markup)
  local text = markup:gsub("<[^>]*>", "")
  text = text:gsub("&lt;", "<"):gsub("&gt;", ">"):gsub("&quot;", '"'):gsub("&#x27;", "'"):gsub("&amp;", "&")
  return text
end

local function show(result)
  local ok, data = pcall(noctalia.json.decode, result.stdout or "")
  if not ok or type(data) ~= "table" then
    barWidget.setText("Helvyx : erreur")
    barWidget.setTooltip("")
    barWidget.setColor("on_surface")
    return
  end
  barWidget.setText(plain(data.text or ""))
  barWidget.setTooltip(plain(data.tooltip or ""))
  barWidget.setColor(COLORS[data.class] or "on_surface")
end

function update()
  noctalia.setUpdateInterval(300000)
  barWidget.setGlyph("calendar")
  noctalia.runAsync('"$HOME/.local/bin/helvyx-widget"', show, 20000)
end

function onClick()
  local url = noctalia.getConfig("url")
  if type(url) == "string" and url:match("^https?://") then
    noctalia.runAsync({ "xdg-open", url })
  end
  update()
end
