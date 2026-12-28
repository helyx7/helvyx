-- Shared by the bar widget and the panel: read the day, keep it, build the page's addresses.
local M = {}
M.KEY = "helvyx.data"

local function broken()
  local hint = "Commande helvyx-widget absente ou ancienne : mets helvyx à jour, puis refais l’étape 3 de docs/guides/WIDGET.md."
  return { state = "offline", bar = "Helvyx : erreur", message = hint, tooltip = { { "Helvyx", hint } }, sections = {} }
end

function M.parse(stdout)
  local ok, data = pcall(noctalia.json.decode, stdout or "")
  if ok and type(data) == "table" and type(data.sections) == "table" and type(data.tooltip) == "table" then
    return data
  end
  return broken()
end

function M.fetch(done)
  noctalia.runAsync('"$HOME/.local/bin/helvyx-widget" --panel', function(result)
    local data = M.parse(result.stdout)
    noctalia.state.set(M.KEY, data)
    done(data)
  end, 30000)
end

-- nil when the plugin has no usable address: links are then disabled.
function M.url(path)
  local url = noctalia.getConfig("url")
  if type(url) ~= "string" or not url:match("^https?://[^%s/]") then
    return nil
  end
  return (url:gsub("/+$", "")) .. path
end

return M
