--!nonstrict
local view = require("./view.luau")

local running = false

local function installed()
  local content = noctalia.readFile("installed.json")
  local decoded = content and noctalia.json.decode(content)
  return type(decoded) == "table" and decoded or {}
end

local function exists(program)
  if program:find("/", 1, true) then
    return noctalia.fileExists(program)
  end
  return noctalia.commandExists(program)
end

local function read()
  if running then
    return
  end
  local installation = installed()
  local function publish(document, found)
    local previous = noctalia.state.get("reading")
    noctalia.state.set("reading", view.nextReading(previous, document, found, installation.version))
  end

  local program = view.program(noctalia.getConfig("command"), installation)
  if not exists(program) then
    publish(nil, false)
    return
  end
  running = true
  local started = noctalia.runAsync(view.command(program), function(result)
    running = false
    publish(view.document(result), true)
  end)
  if not started then
    running = false
    publish(nil, true)
  end
end

local function start()
  noctalia.setUpdateInterval(noctalia.getConfig("interval") * 1000)
  read()
end

function update()
  read()
end

function onConfigChanged()
  start()
end

start()
