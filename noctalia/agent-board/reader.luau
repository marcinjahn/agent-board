--!nonstrict
local view = require("./view.luau")

-- The command gives up by itself after 2 seconds.
local SECONDS_UNTIL_GIVEN_UP = 10

local interval = 0
local going = nil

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

local function publish(document, found, installedVersion)
  local previous = noctalia.state.get("reading")
  noctalia.state.set("reading", view.nextReading(previous, document, found, installedVersion))
end

local function read()
  if going then
    return
  end
  local installation = installed()
  local program = view.program(noctalia.getConfig("command"), installation)
  if not exists(program) then
    publish(nil, false, installation.version)
    return
  end
  local run = {}
  going = run
  local started = noctalia.runAsync(view.command(program), function(result)
    if going ~= run then
      return
    end
    going = nil
    publish(view.document(result), true, installation.version)
  end)
  if not started then
    going = nil
    publish(nil, true, installation.version)
  end
end

local function giveUpAfterTheLimit()
  if not going then
    return
  end
  -- The first update may come sooner than a whole interval after the run or the interval was set.
  going.waited = going.waited and going.waited + interval or 0
  if going.waited >= SECONDS_UNTIL_GIVEN_UP then
    going = nil
    publish(nil, true, installed().version)
  end
end

local function start()
  interval = noctalia.getConfig("interval")
  noctalia.setUpdateInterval(interval * 1000)
  if going then
    going.waited = nil
  end
  read()
end

function update()
  giveUpAfterTheLimit()
  read()
end

function onConfigChanged()
  start()
end

start()
