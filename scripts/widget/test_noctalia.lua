-- Runs the Noctalia plugin against a fake host: lua scripts/widget/test_noctalia.lua (from the repository root).
local dir = "scripts/widget/noctalia/"
local answers, config, state, ran, pending, bar = {}, { url = "" }, {}, {}, nil, {}

noctalia = {
  json = { decode = function(text) return answers[text] end },
  state = {
    set = function(key, value) state[key] = value end,
    get = function(key) return state[key] end,
    watch = function() end,
  },
  getConfig = function(key) return config[key] end,
  setUpdateInterval = function() end,
  runAsync = function(command, done)
    table.insert(ran, command)
    if done then pending = done end
  end,
}
barWidget = {
  setText = function(v) bar.text = v end,
  setColor = function(v) bar.color = v end,
  setTooltip = function(v) bar.tooltip = v end,
  setGlyph = function() end,
}

local loaded = {}
function require(path)
  local name = path:gsub("^%./", "")
  loaded[name] = loaded[name] or assert(loadfile(dir .. name))()
  return loaded[name]
end

local function answer(name, data)
  answers[name] = data
  local done = pending
  pending = nil
  done({ stdout = name })
end

local day = {
  state = "late", bar = "1 en retard", date = "Mardi 22 décembre 2026", message = "",
  tooltip = { { "Prochain", "15:00 cours" }, { "À décider", "20.12 <b>x</b>" } },
  sections = {
    { title = "À décider", count = 1, more = 0, rows = { { kind = "task", id = 7, time = "20.12", title = "<b>x</b>", note = "" } } },
    { title = "Agenda", count = 32, more = 2, rows = { { kind = "event", id = 9, time = "15:00", title = "cours", note = "terminé" } } },
  },
}

-- Hover.
assert(loadfile(dir .. "widget.luau"))()
update()
assert(ran[#ran]:match("%-%-panel$"))
answer("day", day)
assert(bar.text == "1 en retard" and bar.color == "error")
assert(#bar.tooltip == 2 and bar.tooltip[2].value == "20.12 <b>x</b>")
update()
answer("garbage", nil)
assert(bar.text == "Helvyx : erreur" and bar.color == "outline" and bar.tooltip[1].value:match("ancien"))
print("noctalia: ok")
