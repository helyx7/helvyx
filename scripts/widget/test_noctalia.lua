-- Runs the Noctalia plugin against a fake host: lua scripts/widget/test_noctalia.lua (from the repository root).
-- The last part reads what `helvyx widget --panel` really prints: it needs cargo.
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

local dark, fonts = true, {}
noctalia.isDarkMode = function() return dark end
noctalia.loadFont = function(path)
  assert(io.open(dir .. path), path)
  fonts[path] = true
  return path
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
  day = "22", weekday = "Mardi", month = "décembre 2026", week = "Semaine 52",
  sections = {
    { title = "À décider", side = "1 date passée", more = 0, rows = { { kind = "task", id = 7, time = "20 déc.", title = "<b>x</b>", meta = "", alert = true, warn = "" } } },
    { title = "À faire", side = "0 restante", more = 0, rows = {}, empty = { "Rien de prévu aujourd’hui", "" } },
    { title = "Agenda", side = "32 événements", more = 2, rows = { { kind = "event", id = 9, time = "15:00", title = "cours", meta = "terminé", alert = false, warn = "" } } },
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
assert(barText() == "Helvyx/outline" and bar.tooltip[1].value:match("mets helvyx à jour, puis refais l’étape 3"), barText())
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
local function label(text)
  return find(tree, function(n) return n.type == "label" and n.props.text == text end)[1]
end
local function says(text) return label(text) ~= nil end
-- The clickable row with this key, or around this text.
local function row(name)
  return find(tree, function(n)
    if n.type ~= "row" then return false end
    if n.props.key == name then return true end
    return (n.props.key or ""):match("%-link$") ~= nil and #find(n, function(c) return c.props.text == name end) > 0
  end)[1]
end

-- Noctalia 5.8.0 skips an unknown property with only a warning: its lists, from ui_tree_reconciler.cpp.
local KNOWN = {
  column = "gap padding paddingH paddingV align justify fill radius border borderWidth minWidth minHeight onClick onHover tooltip",
  box = "fill radius border borderWidth softness onClick onHover tooltip",
  label = "text fontSize color fontWeight maxWidth maxLines textAlign fontFamily baseline shadow",
  glyph = "name size color",
  image = "path radius fit border borderWidth colorize onClick onHover tooltip",
  scroll = "gap padding paddingH paddingV align justify fill radius border borderWidth stickToBottom onScroll",
  spacer = "",
}
KNOWN.row = KNOWN.column
local function checkProps(node)
  local known = " key width height flexGrow opacity visible " .. assert(KNOWN[node.type], node.type) .. " "
  for name in pairs(node.props) do
    assert(known:find(" " .. name .. " ", 1, true), node.type .. "." .. name)
  end
  for _, child in ipairs(node.children) do checkProps(child) end
end
checkProps(bar.tree)
local function checkGugi(node)
  -- Gugi has no accents: a word with one would be drawn in two fonts.
  if node.props.fontFamily == "fonts/gugi.ttf" then assert(not node.props.text:find("[\128-\255]"), node.props.text) end
  for _, child in ipairs(node.children) do checkGugi(child) end
end
panel.render = function(t) checkProps(t) checkGugi(t) tree = t end

assert(loadfile(dir .. "panel.luau"))()
assert(fonts["fonts/gugi.ttf"] and fonts["fonts/figtree.ttf"])
state["helvyx.data"] = nil
onOpen()
assert(says("Chargement…") and ran[#ran]:match("%-%-panel$"))
answer("day", day)
-- One plate per figure of the date.
assert(#find(tree, function(n) return n.type == "label" and n.props.text == "2" end) == 2 and says("Mardi") and says("À décider") and says("1 date passée") and says("et 2 autres"))
assert(says("Rien de prévu aujourd’hui") and says("20 déc.") and #find(tree, function(n) return n.props.name == "alert-triangle" end) == 1 and says("<b>x</b>"))
-- No address: nothing opens and the panel says where to set it.
assert(says("Liens désactivés : mets l’adresse de Helvyx dans les réglages du plugin."))
assert(row("<b>x</b>").props.onClick == nil and row("dock-tasks").props.onClick == nil)

-- Themes: automatic follows the shell, the setting wins.
local function looks(bg, rub)
  onOpen()
  answer("day", day)
  assert(tree.props.fill == bg and label("20 déc.").props.color == rub, tree.props.fill)
end
config.theme = "auto"
looks("#5e0a17", "#ffc45c")
dark = false
looks("#c4122d", "#7a4700")
config.theme = "noir"
looks("#5e0a17", "#ffc45c")
config.theme, dark = "blanc", true
looks("#c4122d", "#7a4700")

-- Opened again: the data already read shows at once, then refreshes.
config.url = "https://helvyx.example.org/"
onOpen()
assert(says("À décider") and row("refresh").props.onClick == nil)
answer("day", day)
local function opened(name)
  row(name).props.onClick()
  local argv = ran[#ran]
  assert(type(argv) == "table" and argv[1] == "xdg-open" and #argv == 2)
  return argv[2]
end
assert(opened("<b>x</b>") == "https://helvyx.example.org/?task=7")
assert(opened("cours") == "https://helvyx.example.org/?event=9")
for _, view in ipairs({ "today", "tasks", "calendar", "inbox" }) do
  assert(opened("dock-" .. view) == "https://helvyx.example.org/?view=" .. view)
end
assert(closed == 6)
config.url = "file:///etc/passwd"
row("refresh").props.onClick()
answer("day", day)
assert(row("dock-tasks").props.onClick == nil)

local empty = { state = "empty", bar = "Rien de prévu", day = "1", message = "", tooltip = {}, sections = {
  { title = "À décider", side = "0 date passée", more = 0, rows = {}, empty = { "Rien à rattraper", "Toutes tes échéances passées ont une suite." } },
} }
onOpen()
answer("empty", empty)
assert(says("Rien à rattraper") and says("Toutes tes échéances passées ont une suite."))
for _, problem in ipairs({ "offline", "auth", "config" }) do
  onOpen()
  answer(problem, { state = problem, bar = "Helvyx : " .. problem, message = "aide " .. problem, tooltip = {}, sections = {} })
  assert(says("aide " .. problem) and says("Réessayer"), problem)
  row("retry").props.onClick()
  answer("empty", empty)
  assert(says("Rien à rattraper") and not says("Réessayer"), problem)
end

-- The real output of the program, so a field renamed on one side only fails here.
local function decode(text)
  local at, value = 1, nil
  local function next_char()
    at = text:find("%S", at)
    return text:sub(at, at)
  end
  local function string()
    local out = {}
    at = at + 1
    while text:sub(at, at) ~= '"' do
      local plain = text:match('^[^"\\]+', at)
      if plain then
        at = at + #plain
      else
        plain = assert(({ ['"'] = '"', ["\\"] = "\\", ["/"] = "/", n = "\n", t = "\t" })[text:sub(at + 1, at + 1)], "escape")
        at = at + 2
      end
      table.insert(out, plain)
    end
    at = at + 1
    return table.concat(out)
  end
  function value()
    local first = next_char()
    if first == '"' then return string() end
    if first == "{" or first == "[" then
      local out, close, index = {}, first == "{" and "}" or "]", 0
      at = at + 1
      while next_char() ~= close do
        if first == "{" then
          index = string()
          assert(next_char() == ":")
          at = at + 1
        else
          index = index + 1
        end
        out[index] = value()
        if next_char() == "," then at = at + 1 end
      end
      at = at + 1
      return out
    end
    local word = text:match("^[%w%.%+%-]+", at)
    at = at + #word
    if word == "true" then return true elseif word == "false" then return false elseif word == "null" then return nil end
    return assert(tonumber(word), word)
  end
  return value()
end

local run = assert(io.popen("cargo test -q -p helvyx-cli --test widget the_noctalia_plugin -- --nocapture"))
local real = {}
for line in run:lines() do
  local text = line:match("^panel: (.*)$")
  if text then table.insert(real, decode(text)) end
end
assert(run:close() and #real == 2, "helvyx widget --panel gave no output")
local today, wrong = real[1], real[2]
-- The plugin does not read these two; they are part of the output all the same.
assert(today.state == "late" and wrong.state == "config" and today.date:match("^%u%l+day %d"))

config.url, config.theme = "https://helvyx.example.org", "noir"
update()
answer("real", today)
assert(barText() == "Helvyx/error · 2/error", barText())
assert(bar.tooltip[1].key == "Helvyx" and bar.tooltip[2].key == "To decide" and bar.tooltip[2].value == "2 Jan <b>x</b>")
onOpen()
answer("real", today)
for _, text in ipairs({
  "To decide", "1 date passed", "2 Jan", "<b>x</b>", "School", "Kept overdue", "kept", "To do", "0 left", "Nothing planned today",
  "Calendar", "32 events", "All day", "course 100", "Room · all day", "et 2 autres",
}) do
  assert(says(text), text)
end
for _, key in ipairs({ "weekday", "month", "week" }) do
  assert(type(today[key]) == "string" and says(today[key]), key)
end
assert(today.day:match("^%d%d?$") and says(today.day:sub(1, 1)))
assert(#find(tree, function(n) return n.type == "label" and n.props.text == "Kept overdue" end) == 2, "title and warning")
assert(#find(tree, function(n) return n.props.name == "alert-triangle" end) == 1)
assert(opened("<b>x</b>") == "https://helvyx.example.org/?task=7" and opened("course 100") == "https://helvyx.example.org/?event=100")
-- Only the first section has the mark, whatever the language of its title.
local cards = find(tree, function(n) return (n.props.key or ""):match("^section%d$") end)
assert(#cards == 4)
for index, node in ipairs(cards) do
  assert((node.props.border ~= node.props.fill) == (index == 1), "mark of section " .. index)
end
onOpen()
answer("wrong", wrong)
assert(says("Helvyx: setting") and says("The file widget.conf is missing or cannot be read.") and says("Réessayer"))
print("noctalia: ok")
