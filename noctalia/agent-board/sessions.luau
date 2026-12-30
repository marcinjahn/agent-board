--!nonstrict
local view = require("./view.luau")

local opened = false
local unfolded = false
local actions = {}

local function draw()
  panel.render(view.panel(noctalia.state.get("reading"), unfolded, actions))
end

function actions.open(url)
  noctalia.runAsync({ "xdg-open", url })
  panel.close()
end

function actions.unfold()
  unfolded = true
  draw()
end

function onOpen()
  opened = true
  unfolded = false
  draw()
end

function onClose()
  opened = false
end

noctalia.state.watch("reading", function()
  if opened then
    draw()
  end
end)
