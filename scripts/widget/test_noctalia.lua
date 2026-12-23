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
  togglePanel = function(id) table.insert(ran, "toggle " .. id) end,
  runAsync = function(command, done)
    table.insert(ran, command)
    if done then pending = done end
  end,
}
barWidget = {
  setText = function(v) bar.text = v end,
  setColor = function(v) bar.color = v end,
  setTooltip = function(v) bar.tooltip = v end,
  render = function(v) bar.tree = v end,
  isVertical = function() return false end,
  setGlyph = function() end,
}

ui = setmetatable({}, { __index = function(_, kind)
  return function(props, children) return { type = kind, props = props or {}, children = children or {} } end
end })
local function barText()
  local out = {}
  for _, node in ipairs(bar.tree.children) do
    if node.type == "label" then table.insert(out, node.props.text .. "/" .. tostring(node.props.color)) end
  end
  assert(bar.tree.children[1].type == "image" and bar.tree.children[1].props.path == "logo.png")
  return table.concat(out, " ")
end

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
  state = "late", bar = "1 en retard", waiting = 1, date = "Mardi 22 décembre 2026", message = "",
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
assert(barText() == "Helvyx/error · 1/error", barText())
assert(#bar.tooltip == 2 and bar.tooltip[2].value == "20.12 <b>x</b>")
update()
answer("quiet", { state = "normal", waiting = 0, message = "", tooltip = {}, sections = {} })
assert(barText() == "Helvyx/nil", barText())
update()
answer("garbage", nil)
assert(barText() == "Helvyx/outline" and bar.tooltip[1].value:match("ancien"), barText())
-- Click: opens and closes the panel, runs nothing else.
local before = #ran
onClick()
onClick()
assert(#ran == before + 2 and ran[#ran] == "toggle local/helvyx:panel")

-- Panel.
local tree, closed = nil, 0
panel = { render = function(t) tree = t end, close = function() closed = closed + 1 end }
local function find(node, match, found)
  found = found or {}
  if match(node) then table.insert(found, node) end
  for _, child in ipairs(node.children) do find(child, match, found) end
  return found
end
local function button(text)
  return find(tree, function(n) return n.type == "button" and (n.props.text == text or n.props.glyph == text) end)[1]
end
local function says(text)
  return #find(tree, function(n) return n.props.text == text end) > 0
end

assert(loadfile(dir .. "panel.luau"))()
state["helvyx.data"] = nil
onOpen()
assert(says("Chargement…") and ran[#ran]:match("%-%-panel$"))
answer("day", day)
assert(says("Mardi 22 décembre 2026") and says("À décider (1)") and says("et 2 autres"))
-- No address: every link is disabled and the panel says where to set it.
assert(says("Liens désactivés : mets l’adresse de Helvyx dans les réglages du plugin."))
assert(button("20.12  <b>x</b>").props.enabled == false and button("Tâches").props.enabled == false)
before = #ran
button("Tâches").props.onClick()
assert(#ran == before and closed == 0)

-- Opened again: the data already read shows at once, then refreshes.
config.url = "https://helvyx.example.org/"
onOpen()
assert(says("À décider (1)") and button("refresh").props.enabled == false)
answer("day", day)
local function opened(text)
  button(text).props.onClick()
  local argv = ran[#ran]
  assert(type(argv) == "table" and argv[1] == "xdg-open" and #argv == 2)
  return argv[2]
end
assert(opened("20.12  <b>x</b>") == "https://helvyx.example.org/?task=7")
assert(opened("15:00  cours · terminé") == "https://helvyx.example.org/?event=9")
assert(opened("Aujourd’hui") == "https://helvyx.example.org/?view=today")
assert(opened("Tâches") == "https://helvyx.example.org/?view=tasks")
assert(opened("Agenda") == "https://helvyx.example.org/?view=calendar")
assert(opened("Boîte de réception") == "https://helvyx.example.org/?view=inbox")
assert(closed == 6)
config.url = "file:///etc/passwd"
button("refresh").props.onClick()
answer("day", day)
assert(button("Tâches").props.enabled == false)

local empty = { state = "empty", bar = "Rien de prévu", date = "d", message = "", tooltip = {}, sections = {} }
onOpen()
answer("empty", empty)
assert(says("Rien de prévu aujourd’hui"))
for _, problem in ipairs({ "offline", "auth", "config" }) do
  onOpen()
  answer(problem, { state = problem, bar = "Helvyx : " .. problem, date = "d", message = "aide " .. problem, tooltip = {}, sections = {} })
  assert(says("aide " .. problem) and button("Réessayer"), problem)
  button("Réessayer").props.onClick()
  answer("empty", empty)
  assert(says("Rien de prévu aujourd’hui") and not button("Réessayer"), problem)
end
print("noctalia: ok")
