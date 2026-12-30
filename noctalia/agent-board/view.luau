--!nonstrict
-- What the widget shows for what was read. Nothing here starts a program or changes the shared state.

local view = {}

local AMBER = "#f0a020"
local AMBER_INK = "#1a1205"

local MARK = "layout-list"
local MARK_OFF = "layout-off"
local COUNT_COLOR = "primary"

local DIMMED = 0.45

local FAILURES_UNTIL_TROUBLE = 2
local QUIET_ROWS_SHOWN = 5
local LARGEST_COUNT_ON_BAR = 99
local ACCOUNT_LABEL_WIDTH = 260
local WINDOW_NAME_WIDTH = 56
local WINDOW_FIGURE_WIDTH = 44

local STATES = { ["ok"] = true, ["unreachable"] = true, ["older board"] = true }

local function text(value)
  if type(value) == "string" or type(value) == "number" then
    return tostring(value)
  end
  return ""
end

local function list(value)
  return type(value) == "table" and value or {}
end

function view.program(configured, installed)
  local chosen = noctalia.string.trim(text(configured))
  if chosen:sub(1, 1) == "~" then
    return noctalia.expandPath(chosen)
  end
  if chosen ~= "" then
    return chosen
  end
  local binary = text(list(installed).binary)
  return binary ~= "" and binary or "agent-board"
end

function view.command(program)
  return { program, "waiting", "--json" }
end

-- The document a finished run printed, or nil where the run counts as a failed reading. The exit
-- code is not looked at: the command prints a document for a board it cannot reach as well.
function view.document(result)
  if result.timedOut then
    return nil
  end
  local document = noctalia.json.decode(result.stdout)
  if type(document) ~= "table" or not STATES[document.state] then
    return nil
  end
  if document.state == "ok" and type(document.total) ~= "number" then
    return nil
  end
  return document
end

-- A failed reading keeps the last document, so that one miss changes nothing on the bar.
function view.nextReading(previous, document, found, installedVersion)
  previous = list(previous)
  return {
    document = document or previous.document,
    failures = document and 0 or (previous.failures or 0) + 1,
    found = found,
    installedVersion = installedVersion,
  }
end

local function condition(reading)
  if reading == nil then
    return "unread"
  end
  if reading.failures >= FAILURES_UNTIL_TROUBLE then
    return reading.found and "unreachable" or "not found"
  end
  if reading.document == nil then
    return "unread"
  end
  return reading.document.state
end

local function address(value)
  if type(value) == "string" and (value:find("^http://") or value:find("^https://")) then
    return value
  end
  return nil
end

function view.boardAddress(reading)
  return address(list(list(reading).document).boardUrl)
end

-- The figures the bar holds, in the form that is set, or nil where none stand there.
local function figures(bar, form)
  local fiveHour, sevenDay = text(bar.fiveHour), text(bar.sevenDay)
  if form == "off" or fiveHour == "" or sevenDay == "" then
    return nil
  end
  local key = form == "short" and "usage.bar.short" or "usage.bar.full"
  return {
    words = noctalia.tr(key, { fiveHour = fiveHour, sevenDay = sevenDay }),
    fiveHour = fiveHour,
    sevenDay = sevenDay,
    opacity = bar.dimmed == true and DIMMED or 1,
  }
end

local function withUsage(tooltip, bar)
  local words = text(bar.words)
  return words ~= "" and `{tooltip}. {words}` or tooltip
end

function view.mark(reading, hideAtZero, countColor, usageOnBar)
  local now = condition(reading)
  if now == "unread" then
    return { visible = true, glyph = MARK, opacity = DIMMED, tooltip = noctalia.tr("reading") }
  end
  if now ~= "ok" then
    return {
      visible = true,
      glyph = MARK_OFF,
      opacity = DIMMED,
      tooltip = noctalia.tr(now == "older board" and "older_board" or "unreachable"),
    }
  end

  local total = reading.document.total
  local bar = list(list(reading.document.usage).bar)
  local usage = figures(bar, usageOnBar)
  if total <= 0 then
    local hidden = hideAtZero == true
    return {
      visible = not hidden or usage ~= nil,
      glyph = not hidden and MARK or nil,
      opacity = 1,
      tooltip = withUsage(noctalia.tr("nothing"), bar),
      usage = usage,
    }
  end
  return {
    visible = true,
    glyph = MARK,
    opacity = 1,
    tooltip = withUsage(noctalia.tr("waiting", { count = tostring(total) }), bar),
    count = total > LARGEST_COUNT_ON_BAR and `{LARGEST_COUNT_ON_BAR}+` or tostring(total),
    countColor = countColor ~= "plain" and COUNT_COLOR or nil,
    usage = usage,
  }
end

local function badge(count, fill, ink)
  return ui.row({ key = "count", fill = fill, radius = 8, paddingH = 5, align = "center", justify = "center" }, {
    ui.label({ text = count, color = ink, fontSize = 11, fontWeight = "bold" }),
  })
end

-- A size or a color that is not named here is the bar's own.
function view.markTree(mark, vertical)
  local children = {}
  if mark.glyph then
    table.insert(children, ui.glyph({ key = "mark", name = mark.glyph, opacity = mark.opacity }))
  end
  if mark.count then
    table.insert(children, ui.label({ key = "count", text = mark.count, color = mark.countColor, fontWeight = "bold" }))
  end
  local usage = mark.usage
  if usage then
    local function add(key, words)
      table.insert(children, ui.label({ key = key, text = words, opacity = usage.opacity }))
    end
    if vertical then
      add("five-hour", usage.fiveHour)
      add("seven-day", usage.sevenDay)
    else
      add("usage", usage.words)
    end
  end
  local container = vertical and ui.column or ui.row
  return container({ gap = 5, align = "center", justify = "center" }, children)
end

local function line(key, words)
  return ui.label({ key = key, text = words, fontSize = 13, color = "on_surface_variant", maxLines = 3 })
end

local function countOf(session)
  return type(session.count) == "number" and session.count or 0
end

local function sessionRow(key, session, open)
  local count = countOf(session)
  local quiet = count <= 0 or session.silenced == true
  local children = {
    ui.column({ gap = 2, flexGrow = 1 }, {
      ui.label({
        text = text(session.title),
        fontSize = 13,
        fontWeight = not quiet and "semibold" or nil,
        color = quiet and "on_surface_variant" or "on_surface",
        maxLines = 1,
      }),
      ui.label({ text = text(session.state), fontSize = 11, color = "on_surface_variant", maxLines = 2 }),
    }),
  }
  if count > 0 then
    local fill = quiet and "on_surface_variant/0.2" or AMBER
    table.insert(children, badge(tostring(count), fill, quiet and "on_surface_variant" or AMBER_INK))
  end

  local url = address(session.url)
  return ui.row({
    key = key,
    gap = 8,
    align = "center",
    paddingH = 10,
    paddingV = quiet and 4 or 8,
    radius = 8,
    fill = not quiet and "on_surface/0.07" or nil,
    onClick = url and function()
      open(url)
    end or nil,
  }, children)
end

local function heading(words)
  return ui.label({ text = words, fontSize = 12, fontWeight = "bold", color = "on_surface_variant" })
end

local function detail(words, color, width)
  return ui.label({ text = words, fontSize = 11, color = color or "on_surface_variant", width = width, maxLines = 2 })
end

local function sorted(document)
  local groups, quietTotal, quietGroups = {}, 0, {}
  for index, group in ipairs(list(document.groups)) do
    local entry = { key = text(group.key), title = text(group.title), loud = {}, quiet = {} }
    if entry.key == "" then
      entry.key = tostring(index)
    end
    for _, session in ipairs(list(group.sessions)) do
      table.insert(countOf(session) > 0 and entry.loud or entry.quiet, session)
    end
    if #entry.quiet > 0 then
      quietTotal += #entry.quiet
      table.insert(quietGroups, entry.key)
    end
    table.insert(groups, entry)
  end
  return groups, quietTotal, quietGroups
end

local function foldedWords(count, groups)
  local only = #groups == 1 and groups[1]
  local key = (only == "running" or only == "paused") and `more.{only}` or "more.sessions"
  return noctalia.tr(key, { count = tostring(count) })
end

local function sessionGroups(document, unfolded, actions)
  local groups, quietTotal, quietGroups = sorted(document)
  local folded = quietTotal > QUIET_ROWS_SHOWN and not unfolded
  local children = {}
  for _, group in ipairs(groups) do
    local rows = {}
    local function add(sessions)
      for _, session in ipairs(sessions) do
        local key = `session-{group.key}-{#rows + 1}-{text(session.id)}`
        table.insert(rows, sessionRow(key, session, actions.open))
      end
    end
    add(group.loud)
    if not folded then
      add(group.quiet)
    end
    if #rows > 0 then
      table.insert(rows, 1, heading(group.title))
      table.insert(children, ui.column({ key = `group-{group.key}`, gap = 4 }, rows))
    end
  end
  if folded then
    table.insert(
      children,
      ui.row({ key = "more", paddingH = 10, paddingV = 6, radius = 8, onClick = actions.unfold }, {
        line("more-words", foldedWords(quietTotal, quietGroups)),
      })
    )
  end
  return children
end

local function windowRow(name, window)
  local children = {
    detail(name, nil, WINDOW_NAME_WIDTH),
    detail(text(window.figure), "on_surface", WINDOW_FIGURE_WIDTH),
  }
  local resets = text(window.resets)
  if resets ~= "" then
    table.insert(children, detail(resets))
  end
  return ui.row({ gap = 8 }, children)
end

local function accountBlock(key, account)
  local name = {
    ui.label({
      text = text(account.label),
      fontSize = 13,
      fontWeight = account.onBar == true and "semibold" or nil,
      color = "on_surface",
      maxWidth = ACCOUNT_LABEL_WIDTH,
      maxLines = 1,
    }),
  }
  if account.active == true then
    table.insert(name, detail(noctalia.tr("usage.active"), "primary"))
  end

  local children = { ui.row({ gap = 8, align = "center" }, name) }
  if type(account.fiveHour) == "table" or type(account.sevenDay) == "table" then
    table.insert(children, windowRow(noctalia.tr("usage.five_hour"), list(account.fiveHour)))
    table.insert(children, windowRow(noctalia.tr("usage.seven_day"), list(account.sevenDay)))
  end
  local words = text(account.words)
  if words ~= "" then
    table.insert(children, detail(words))
  end
  return ui.column({ key = key, gap = 2, paddingH = 10 }, children)
end

local function subscriptions(usage)
  local children = { heading(noctalia.tr("usage.title")), line("usage-words", text(usage.words)) }
  for index, account in ipairs(list(usage.accounts)) do
    table.insert(children, accountBlock(`account-{index}`, list(account)))
  end
  local leftOut = usage.accountsLeftOut
  if type(leftOut) == "number" and leftOut > 0 then
    table.insert(children, line("left-out", noctalia.tr("usage.left_out", { count = tostring(leftOut) })))
  end
  return ui.column({ key = "usage", gap = 8 }, children)
end

local function content(document, unfolded, actions)
  local children = sessionGroups(document, unfolded, actions)
  local usage = type(document.usage) == "table" and subscriptions(document.usage) or nil
  if #children == 0 then
    local none = line("line", noctalia.tr("no_sessions"))
    if not usage then
      return none
    end
    children = { none }
  end
  if usage then
    table.insert(children, usage)
  end
  return ui.scroll({ key = "sessions", flexGrow = 1, gap = 12 }, children)
end

local LINES = {
  ["unread"] = "reading",
  ["unreachable"] = "unreachable",
  ["not found"] = "not_found",
  ["older board"] = "older_board",
}

function view.panel(reading, unfolded, actions)
  local now = condition(reading)
  local document = list(list(reading).document)

  local head = {
    ui.label({
      text = noctalia.tr("name"),
      fontSize = 16,
      fontWeight = "bold",
      color = "on_surface",
      flexGrow = 1,
    }),
  }
  if now == "ok" then
    local waiting = document.total > 0
    table.insert(
      head,
      badge(
        tostring(document.total),
        waiting and AMBER or "on_surface_variant/0.2",
        waiting and AMBER_INK or "on_surface_variant"
      )
    )
  end

  local children = { ui.row({ key = "head", gap = 8, align = "center" }, head) }
  local installedVersion = list(reading).installedVersion
  if installedVersion and document.widgetVersion and document.widgetVersion ~= installedVersion then
    table.insert(children, line("older-widget", noctalia.tr("older_widget")))
  end
  if now == "ok" then
    table.insert(children, content(document, unfolded, actions))
  else
    table.insert(children, line("line", noctalia.tr(LINES[now])))
  end

  local board = view.boardAddress(reading)
  if board then
    table.insert(
      children,
      ui.button({
        key = "open-board",
        text = noctalia.tr("open_board"),
        variant = "primary",
        onClick = function()
          actions.open(board)
        end,
      })
    )
  end
  return ui.column({ gap = 12, flexGrow = 1 }, children)
end

return view
