--!nonstrict
local view = require("./view.luau")

local function draw(reading)
  local mark = view.mark(
    reading,
    noctalia.getConfig("hide_at_zero"),
    noctalia.getConfig("count_color"),
    noctalia.getConfig("usage_on_bar")
  )
  barWidget.setVisible(mark.visible)
  barWidget.setTooltip(mark.tooltip)
  barWidget.render(view.markTree(mark, barWidget.isVertical()))
end

function onClick()
  noctalia.togglePanel("marcinjahn/agent-board:sessions")
end

function onRightClick()
  local board = view.boardAddress(noctalia.state.get("reading"))
  if board then
    noctalia.runAsync({ "xdg-open", board })
  end
end

noctalia.state.watch("reading", draw)
draw(noctalia.state.get("reading"))
