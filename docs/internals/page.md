# Page and assets

## The files of the page and its stores

- `web/` holds the page and its npm package. `web/index.html` holds the head and one empty element,
  `.wrap`, in which `web/src/page.tsx` mounts the page. `web/src/main.ts` is the page's entry,
  `web/src/components/` holds the page's Preact components, `web/src/rules/` the modules of rules,
  `web/src/views/` the view modules, `web/src/stores/` the page's state, `web/src/styles/` the styles,
  `web/public/` the files that are served under their own names with their bytes unchanged,
  `web/build/` the Vite plugins and the licence check, and `web/tests/` the tests. The modules named
  below without a directory are in `web/src/rules/`.
- The head of `web/index.html` has one script written into it, which sets `data-theme` and
  `data-corners` on `<html>` from `agent-board.theme` and `agent-board.corners`, so that the choice
  is there before the first paint. The page's modules are not loaded yet at that point, so it reads
  the browser's storage itself.
- The modules of `web/src/` are TypeScript, `strict`, and an import names a file with its ending
  (`./rules/page-layout.ts`). `web/src/payloads.ts` has the types of what the server sends. A field of
  a session or an item is `unknown` when it is passed on as a board file holds it, so the code that
  reads it checks it. `web/src/server.ts` has what the page asks of the server.
- To add to the page: a component is a file of `components/` that `Page` or a component below it
  renders, from props unless it stands outside the lists and subscribes (see "The frame and how the
  page is drawn"); a store is a
  module of `stores/` with its signals, and a row in the table below; a rule module, which needs no
  DOM or network, goes into `rules/` with its test in `web/tests/unit/`; `docs/custom-views.md` says
  how to add a view. The tests are run in `web/`: `npm ci --ignore-scripts`, then `npm run check`,
  `npm run build`, `npm test` and `npm run test:browser`.
- A store is a module of `web/src/stores/` whose signals own one part of the page's state:

  | Store                 | What it owns                                                                    |
  | --------------------- | ------------------------------------------------------------------------------- |
  | `addresses.ts`        | the board's addresses and the panel that brings one to a phone                  |
  | `appearance.ts`       | the chosen theme and corners                                                    |
  | `board.ts`            | what was last read from the server about its sessions, and how the reading goes |
  | `drawing.ts`          | what was drawn last, which only the page's own drawing reads                    |
  | `ending.ts`           | ending a session: the confirmation, requests and each session's last failure    |
  | `images.ts`           | the images given to the shown session that are not in its prompt yet            |
  | `kept-board.ts`       | the kept board: the last board read, held on the device, and when it was read   |
  | `layout.ts`           | arrangement, keyboard, panes, handles, the open menu and what lies over it      |
  | `machine.ts`          | the CPU and memory of the server's machine, as the server last told them        |
  | `notifications.ts`    | the notification switches and the subscription to push notifications            |
  | `remembered.ts`       | what the browser remembers from one visit to the next, and its storage          |
  | `opened.ts`           | the row that is open by itself                                                  |
  | `rows.ts`             | what the user has begun, changed or copied in the rows, and what is asked again |
  | `selection.ts`        | the selected session and what of it is shown                                    |
  | `session-controls.ts` | what can be done with sessions, presses, Pause all, its target and resuming     |
  | `start-form.ts`       | the form that starts a session, and the starts this page made                   |
  | `step-work.ts`        | what the server has told of the work on the step whose sheet is open            |
  | `tap.ts`              | a tap on a notification: awaited, where it lands and the row it points at       |
  | `terminal.ts`         | the terminal of the open Control view and its connection                        |
  | `usage.ts`            | the usage of the subscriptions, as the server last told it                      |

  `stores/keyed.ts` is no store: its `put()` and `drop()` change a signal that holds a record by
  key. Keep these rules:
  - Each value has one owner, the store that holds its signal.
  - Plain data is replaced: the signal gets a new value. An opaque record (the open terminal, the
    pending images, the drawn lists and the like, as the store's comment says) is changed in place
    by the modules that work with it, and some are known by their identity.
  - `web/src/start-form.ts` has the requests of the start form and the course of a start, and writes
    only `stores/start-form.ts`. An answer that comes late changes nothing in a form opened since.
  - The browser's storage is reached only through `stores/remembered.ts`.

## The frame and how the page is drawn

- The page's frame is `Page` of `components/page.tsx`. `page.tsx` mounts it, which `main.ts` has it
  do before anything looks up or wires an element, and has what other modules ask of it. Its parts
  are the top bar of a phone
  (`phone-bar.tsx`), the usage strip above the panes that stand side by side (`usage-strip.tsx`), in
  its place on a phone the usage line at the head of the page that holds the sessions list
  (`usage-line.tsx`), the phone's bar of places with the message button beside it (`places-bar.tsx`,
  `message-button.tsx`), the foot of its sessions list,
  the session menu (`session-menu.tsx`, whose entries under the tag's are `pause-control.tsx`, `attach-control.tsx`,
  `session-id-control.tsx`, `archive-control.tsx` and `end-control.tsx`, in that order: a panel in the
  session's header, a sheet on a phone, which begins with the session's whole title as a heading
  where the header's panel has none, since the header above it shows the title), the sheet of
  keyboard shortcuts, the sessions column (the start button, `start-button.tsx`; the list,
  `sessions-list.tsx`; the warnings, `board-warnings.tsx`; side by side also the button that closes
  the column, and last the sessions foot, `#sessions-foot`, with Pause all and the settings button,
  `settings-button.tsx`; in place of all these when closed the sessions rail, `sessions-rail.tsx`,
  with the warnings folded at the head of `#main-scroll`), Pause all with the arrow that chooses what
  it pauses, its question and report (`pause-all.tsx`, in the sessions foot, the rail or the foot of
  a phone's list, with the list of targets in `pause-target.tsx`, whose arrow keys are those of the
  tags, from `radio-focus.ts`; `fitting-step.ts` picks how much its main part says by the room it
  has), the sheet to
  resume a session (`resume-sheet.tsx`, with the choices and failures of `start-controls.tsx`, which
  the start form draws too), the
  board's settings (`board-settings.tsx`, with `appearance-settings.tsx`,
  `notifications-control.tsx` and `this-board.tsx`, which has the addresses, the panel of
  `open-on-phone.tsx` and the way to the shortcuts) in a sheet (`sheet.tsx`, which knows nothing of
  what it shows), the view of all usage and of this PC (`usage-details.tsx`) in a sheet, the two
  handles (`handle.tsx`), `#main-scroll` (the start form,
  `start-form.tsx` with `directory-browser.tsx`; the note, `note.tsx`; `#app`, `overview.tsx`
  with `items-frame.tsx`, `window-notice.tsx`, `custom-view.tsx` and `initiative-part.tsx`), the
  sheet of the row that is open (`opened-row.tsx` with `opened-item.tsx` and `opened-step.tsx`,
  whose blocks are `step-activity.tsx`, `step-timeline.tsx`, `phase-agents.tsx` and
  `step-changes.tsx`),
  `#control` (`control-view.tsx`), its bar `#control-bar` (`control-bar.tsx`), and the rail of a
  closed terminal (`terminal-rail.tsx`), all in `components/`. In the code, the reading view (the
  places Inbox and Initiative together) is `Overview`. `components/marks.tsx` has
  the marks, counts and notices they share, `components/usage-parts.tsx` what the usage strip, the
  usage line and the view of all usage share, and `components/grouped-list.tsx` the building stones of
  a list drawn as groups of rows (groups, rows, switches and choices), which the sessions list, the
  settings and the reading view's lists use. `web/src/appearance.ts` alone writes `data-theme` and
  `data-corners` of `<html>` and the colour of the browser's bars (the `theme-color` metas, which
  `index.html` writes). Beside them, `web/src/frame.ts` alone writes the
  attributes, classes and style properties of `.wrap` and says how the page is drawn,
  `web/src/layout.ts` chooses the arrangement, the parts around the terminal and the
  column widths and remembers which panes are closed, `web/src/addresses.ts` reads the board's addresses, `web/src/clipboard.ts` copies
  (`copyText()`, with `components/copy-state.ts` for what a control says of it) and
  `web/src/css-values.ts` reads the style sheets' values.
- Every element of the page has one owner, the component that renders it. A module outside
  `components/` looks such an element up only to read, focus or move it, or to set what no component
  renders, as `markCursor()` does with a row's tab index; only `frame.ts` writes the attributes,
  classes and style properties of `.wrap`. `web/tests/unit/page-owners.test.js` holds this from the
  sources of `web/src/`, its `ASKS` naming what each module may look up; an id that is worked out at
  run time, as in `restoreFocus()`, it does not see. `page-modules.test.js` holds that `web/src/` has
  TypeScript only and that nothing is put on `window` or `globalThis`.
- The page is drawn in two ways:
  - A redraw is drawn before the call returns, from values passed as props: `redraw()` of `redraw.ts`
    reads one snapshot from the stores and draws the frame, the sessions list or its rail, the top
    bar, the bar of places, the reading view, the Control view, the Control bar and the rail of a closed
    terminal through `page.tsx`, which also
    draws a single change (such as `setNote()`). These components do not subscribe to signals: a
    redraw waits while the user types or holds the mouse on a control, or the page is hidden
    (`requestRedraw()`). So one of them reads no `signal.value` while rendering, except what
    `stores/messages.ts` holds: the row of the places, its message button and the reading view's foot
    draw themselves again when the message box opens or closes and when a draft or a sent message
    changes.
  - The parts of the board's settings (the appearance, the notifications control and this board's
    addresses, with the panel that brings one to a phone), the warnings, the start form and the sheet
    to resume stand outside the lists, subscribe to the signals they read and redraw themselves. So does the session
    menu, which follows `LayoutStore.menuOpen`, and so do the blocks of the sheet of a phase or a
    task that follow `work` of `stores/step-work.ts`, so that an answer draws nothing else of the
    page: a task's activity, timeline and changes (`step-activity.tsx`, `step-timeline.tsx` and
    `step-changes.tsx`) and a phase's agents and changes (`phase-agents.tsx` and
    `step-changes.tsx`).
  - The usage strip, the usage line and the figure of a session on its row and in its head follow
    `stores/usage.ts` and `stores/machine.ts` in the same way. A figure (`session-figure.tsx`) follows
    a value worked out for its one session, so an answer that leaves it as it was draws nothing, and
    an answer of `/api/machine` that says all that the last one said is not taken at all
    (`resource-reading.ts`). Both routes are asked only while the host is reached
    (`host-reached.ts`), and at once when it is reached again. The machine's answer is let go while
    the host is away, since it is true only for its moment, and the usage stays. A 404 counts only
    from a host that is reached. The times left and the ages are said anew with `timeLabels`. What these
    parts say is worked out in `rules/usage-accounts.ts`, `rules/machine-meters.ts` and
    `rules/usage-strip.ts`. The order of the accounts, by their use and then by their shares, is
    `usagePart()`'s, as is how near a limit is to its end, which the parts draw as `data-level`; an
    answer without `warnAtPercent` gives no orange. Where the account on the usage line has an age to
    tell, it stands in the place of "+N more". A current reading tells its age from when the host is
    lost until a usage answer that came after is held (`isUsageFromBeforeAbsence`), in the place of
    the times left on the strip and in the view of all usage. On the usage line it stands in the free
    row of the machine instead, as
    "Usage read ...", and "+N more" stays; it takes the place of "+N more" only where that row is not
    free. Nothing else of the account changes. The place Deploys is no session, so a phone's bar has
    no figure over it.

  A press on the strip or on the line opens the view of all usage and of this PC: every account,
  the last five minutes of CPU and memory, and the sessions by use. It follows the same signals
  while it is open, draws nothing while closed and asks the server for nothing of its own. It is
  closed as the settings are, which gives the focus back to what opened it, and it closes by itself
  when the server is known to tell neither part, with the focus on the settings button where its
  opener is gone. The strip or the line that has the focus can also go in a redraw, as when a tablet
  is turned; the settings button takes the focus then as well (`rememberPaneFocus()` of `page.tsx`).

  No answer moves anything on the page. The room of the strip and of the line is there from the
  first draw, whatever they hold, and goes only when the server is known to tell neither the usage
  nor the machine's load (`standingParts()`, followed by `page.tsx`, which keeps the reader's place).
  With nothing at all to show while the host is not reached they say that it is not
  (`saysNotReached()`), in the same room. While the board is being read they stay empty, so that a
  usual start flashes no sentence.
  The figure of a row lies in a slot as wide as the widest figure, at the end of the first line of
  the row's words, so the title keeps its width and no other figure wraps the words anew. A time in
  the words stands on one line with the word before it (`partPieces()` of `rules/line-parts.ts`);
  where that leaves the slot no room beside the words, the slot takes a line of its own under them.
  In the head of a session the slot is as wide as the widest figure too, so no figure moves the
  button after it, and where the slot does not fit after the state's words the figure is out of
  sight, never cut. A live session has the slot, empty at first, unless the server is known to tell
  nothing of the machine.

  A line stands between each account or "+N" of the strip and what follows it, with at least twice
  the room of any gap within an account on each side; its room comes from the bars and graphs. The
  line after the last of them is drawn only where the machine's figures follow close behind it (a
  container query of `.usage-rule`).
  Where the accounts of the strip have less room than they ask for, the word "active" goes first and
  leaves its dot, then the graphs narrow, then the bars and the top sessions, and the names last; a
  name longer than 104 px is cut even where there is room. On the usage line the two labels are a
  column that both rows share, at most a third of the rows wide, past which a name is cut. There the
  word "active" goes first, then the bars narrow, then "+N more" becomes "+N", and the name goes
  last. Where the strip has less room than the three arrangements give it, as between the side insets
  of a phone held sideways, its gaps close first and then its graphs and bars go (container queries
  of `.usage-strip`). The line does the same on the narrowest phones, where its chevron goes too
  (container queries of `.usage-line`). No percentage and no time is cut.

  A redraw renders the page once. `drawAll()` of `redraw.ts` gathers all snapshots within
  `drawTogether()` of `page.tsx`, which renders when it ends; what is gathered there neither measures
  the page nor asks what it holds. Only then come the steps that read the page, in this order: the
  columns' widths, the focus inside a place that is now hidden, which is taken off
  (`leaveHidden()`), the rows' tab index, the bar's height, the terminal, which comes after every
  measure because one that opens takes its size from the room left, and the focus. A step draws again only where it changed what is shown, as an opened terminal
  changes the bar. A draw outside `drawTogether()` renders at once. Where the Control view comes on
  screen alone, its terminal opens only after the browser has shown the view (`showControl()`).

  A draw renders only the rows it changed. `readLists()` hands on the object of the last snapshot for
  every entry, group and section that says the same (`rules/unchanged.ts`), and the lists' components
  are classes of `components/drawn-on-change.ts`, which skip a draw while their props are the same. So
  whatever a row is drawn from is one of its props, and is compared: its entry, its own values of
  `stores/rows.ts` (`ownValues()` of `components/row-values.ts`), whether the user searches, and
  `timeLabels` where it shows a time, which counts up every 30 seconds and when the page comes into
  sight again. A field of an item that `rowMark()` leaves out and a row shows all the same is compared
  in `sameItemRow()`. A case of `web/tests/browser/third-view.spec.ts` counts the renders, which
  `web/tests/fixtures/render-count.js` adds to that build: opening an item, a tick, the board that
  confirms it, answering in the sheet, a fold and a read that finds nothing new render no more than
  they change.

- A press is drawn at once. A new control gets its pressed look and `touch-action: manipulation` from
  the base rules of `styles/base.css` for its element, and `main.ts` has the touch listener without
  which iOS shows no `:active`.
- What the page shows in place of a session is in `components/page-states.tsx`. A further state is
  added there alone: to `PageState`, its case in `readPageState()` and its text in `PageStateText`.

## Reading the board, the history and the keys

- `web/src/board-reading.ts` reads the board (`poll()`, `refresh()`) and takes it into the stores
  (`applyBoard()`, whose order of steps matters). `web/src/selected-session.ts` chooses the session on
  screen, follows it to another id and holds what becomes of a starting one; `web/src/address.ts`
  reads what the page's hash names (`rules/fragment.ts`), the item a notification names included.
  `web/src/open-session.ts` goes to a session, a place or the sessions list.
- The kept board (`stores/kept-board.ts`) is the text of the last reply of `GET /api/board` with the
  time it was read, under `agent-board.kept-board.<path>` in `localStorage`. It is written at the
  first read, then every 30 s, and when the page is hidden or left. A start draws it, with
  `BoardStore.phase` at "kept", until the first read: meanwhile no terminal opens, no details are
  asked for and nothing is marked as seen, and a tapped notification waits for the read. A copy that
  the device refuses leaves no older one behind, and one that cannot be read is deleted.
- Over the kept board the terminal pane says "The board is being read.", and "The host is not
  reached." only once the host is away. Pause all stands there from the start, held and without a
  number until the server has said what can be done with the sessions; only a server without session
  controls takes it away.
- Over the kept board the session's header says the state without its running times
  (`partsWithoutRunningTimes()` of `rules/state-parts.ts`), and the age of that board is whole: what
  shortens is the state's words, and "Reconnecting…" in the phone's bar. The words with their times
  stand unseen in the same place (`.state-room`), so the header is as high as after the first read.
  At a desk the words and the age also take the room of the session's figure, which is not shown
  there. A trouble line on a line of its own stands at the read where it stood before. On the line
  of the state, what follows the state moves toward it at the read where the words and the age were
  wider than the words with their times, and by at most the difference. "Resume" moves by a few
  pixels, where that line had room for more than the latter. A trouble line moves only where the line
  had room to spare, which for a session that has not ended means room beyond that of its figure. The
  difference is some tens of pixels for a working session in a wide header, as beside a folded
  terminal. Until the server has said what can be done with an ended session, the header holds the
  room of "Resume" (`holdsResumeRoom`).
- The host is away (`BoardStore.offline`) from the first read of the board that fails or stays
  unanswered for 10 s until the next one that succeeds. `rules/host-away.ts` has the words. A control
  that writes asks `hostReached()` of `web/src/host-reached.ts`, which is false while the host is
  away and before the first read: it is then `aria-disabled` with "The host is not reached." as its
  title, and nothing is queued for later. A new control that writes does the same.
  Nothing kept of the board, the deploy queue or the step timeline counts on without the host, or
  while the board is still the kept one. A time left, a running step or job, how long something has
  lasted and a disagreement take their `now` from `web/src/kept-clock.ts`, which stands at the last
  successful reading of the board, the deploy queue or the step timeline, whichever the words come
  from. The ages of readings, and whether a named time has passed, always take the real time:
  "GitHub is not read until ..." is left out once that time has passed. The time labels are drawn
  anew when the host goes away and when it answers again.
- `web/src/session-controls.ts` asks `GET /api/session-controls` what can be done with each session.
  The answer costs the server more than the board does, so it follows a read of the board only when
  the board changed or 10 s have passed, and a press at once. A request without an answer is given up
  after 20 s. A 404 means a server without session controls: the page then offers no pause, silence,
  resume or Pause all, and asks again after a minute.
- `web/src/session-pausing.ts` carries out what the user presses (pause, resume, resumed start,
  silence and Pause all) and writes what came of it to `stores/session-controls.ts`.
  `web/src/pause-all.ts` reads what Pause all shows and takes the choice of its target, all sessions
  or one session tag (`rules/pause-target.ts`), which the browser remembers under
  `agent-board.pause-target`, and `web/src/session-standing.ts` what the
  header and the phone's bar say and offer for a session's pause, resumed start or silence.
- `web/src/page-history.ts` alone changes the browser's history or moves in it, as
  `rules/page-history.ts` decides. Each entry holds its position in `history.state`, which tells
  going back from going forward, and one entry from another made for the same. `popstate` and
  `hashchange` both lead to `arrive()` of `board-reading.ts`, which can be run again without harm.
- `web/src/hidden-scheme.ts` holds the page's scheme, light or dark, through `appearance.ts` while
  the board is hidden as an app of its own, so that the Home Screen app's switcher card keeps its
  colours. A chosen theme wins over the held scheme.
- `appearance.ts` of the rules says which values the theme and the corners can have, how a stored one
  is read and which scheme the page shows.
- `web/src/needs-you.ts` writes the count of what waits for the user, unread reports included, into
  the title and the icon. The title is `(n) <session name> - agent-board`, without the name where
  the sessions list is the page. With notifications allowed it also hands the count to the icon of
  the Home Screen app (`navigator.setAppBadge`), at every read of the board, where the browser has
  that.
  `web/src/notices.ts` raises the notifications of a hidden page and opens what one was about, or
  what a tap on a push notification was.
  `web/src/page-keys.ts` has the page's one `keydown` listener on the document: it offers a key to the
  open menus, panels and forms in turn, then to the reading view (`takeOverviewKey()` of
  `cursor.ts`), and last to `pane-scroll.ts`. Escape closes one thing: the session menu, the "Open
  on phone" panel, the settings, the view of usage, the shortcuts, the opened row or deploy, then the
  start form; the sheet to resume and the form for a deploy come right after the menu, and the
  question and the list of targets of Pause all take Escape themselves. While the menu, the sheet to resume, the form for a
  deploy, the settings, the view of usage, the shortcuts, a row or a deploy is open no other key is
  taken. `n` starts a session or moves the focus into an open form, `?` opens the shortcuts (not on a
  phone), and `1`, `2` and `3` go to the places Inbox, Initiative and Control, where the session
  has them; beside the reading view `3` moves the focus to the terminal. While a tab of the row of tabs has the focus, the row takes the left and right arrows,
  Home and End itself, and only from there do `1` and `2` take the focus along to the chosen tab.
  Side by side, `[` closes and opens the sessions and `]` the Control view, also while the
  focus is in the Control view, except in a field and the terminal.
  `web/src/pane-scroll.ts` scrolls `#page-pane` where the browser does not: by the scroll keys while
  nothing has the focus or a button of the phone's bars or of the list's foot has it (Space and Enter
  press that button), also by Ctrl+Home, Ctrl+End and Meta with the up and down arrows, and by the
  wheel over those bars. The session's name in a phone's top bar takes two lines at most, and one in
  Control; a press on it scrolls the pane to the top. `pane-scroll.ts` does
  nothing while the start form, the settings, the view of usage, the shortcuts or the session menu
  is open.
  `web/src/passing-time.ts` has the page's 30-second timer.

## The styles and the page build

- `web/index.html` is one hand-formatted file and nothing reformats it, so keep its diff to the lines
  you meant to change.
- In `web/src/styles/`, `layout.css` holds the arrangement's rules (`page-layout.ts` the decisions
  behind them), in the layers declared atop `tokens.css`. Other stylesheets take colours, corners and
  type sizes from its tokens. Requests go through `request` of `server.ts`, the terminal's
  WebSocket is opened in `connectTerminal` of `terminal.ts`, its address is made in `terminalUrl` of
  `server.ts` only, and the browser's storage is used through `storedValue` and `storeValue` of
  `stores/remembered.ts`. Only the script in `web/index.html` that runs before the first paint
  reads storage directly, as no module is loaded yet: the keys `agent-board.theme` and
  `agent-board.corners`. It writes nothing. `web/tests/unit/page-sources.test.js` and
  `page-styles.test.js` hold these rules.
- A paired browser sends its device token as `Authorization: Bearer <token>`, but never when it
  redeems a pairing code. A 401 to a request that carried the token means that the token is dead: the
  page forgets it, sends the request once more without it and says that this browser is no longer
  paired. Before each connection to a terminal a paired browser asks for a ticket at
  `POST /api/terminal-tickets`. A token is never logged or shown.
- The server's `Content-Security-Policy` (see [Security](../security.md#headers-a-browser-gets))
  lets the page load and call nothing but the board. Of inline scripts it runs only those of the
  built `index.html`, by their hashes; inline styles are allowed.
- A small inline style in `index.html`, ahead of the stylesheet, gives the page its ground in both
  schemes, so the first paint is not white while the stylesheet is on its way. Its two colours are
  those of `tokens.css`: change them together.
- `tokens.css` follows the system's scheme, and `data-theme` on `<html>` wins over it; a
  `color-scheme` meta before the stylesheet in `index.html` names both. Every corner is one of five
  tokens, `--r` (a surface), `--r-s` (a control or a box inside one), `--r-x` (a small label or a
  bar), `--r-key` (a key of the key row) and `--r-pill` (the message field, its two buttons and a
  switch), which `data-corners="square"` makes zero; `--radius-round` is for what is round either way, such as a
  count and the box of a phase's number. The bar of places has two of its own, `--places-radius`
  (the bar, and with it the message button and the box opened in its place) and
  `--places-mark-radius` (the mark of the selected place), which square corners make 6 and 2 px, not
  zero. Sizes for a finger go by
  `pointer: coarse` alone, at any window size; only the terminal's text size goes by the window.
  `--needs`, the amber, fills only what waits for the user. `web/tests/unit/page-contrast.test.js`
  holds the pairs of text and ground in use at a contrast of at least 4.5:1, and the marks that carry
  a state and the edges of controls at 3:1, the message box's field apart, which has no edge at
  rest. The label of a key that cannot be pressed is held at 3:1 only, and at no more than half
  of a live one's contrast. The lowest text pair has 4.73:1 in light and 4.57:1 in dark.
  The amber is too pale for 3:1 in light, so the square of a session that waits has an edge in
  `--needs-edge`, which holds it.
- `--key-*` are the colours of the key row: the faces of its two kinds of keys and of a pressed one,
  their lower edge and their labels. `--keyboard-*` are those of a phone's own keyboard.
  `--key-inset` is how far a face stands inside its key at each side.
- `--tag-sky` to `--tag-purple` are the colours of the session tags. They stand for no state.
  `web/tests/unit/tag-colours.test.js` holds each at a contrast of at least 3:1 to every ground it
  stands on, and apart from the other tags and from the colours of the states, the tags from each
  other also as an eye without one kind of cone sees them. It does not try weaker forms of those,
  screens or daylight, and a state's colour is compared in normal vision only. A tag's name is
  written beside its square where there is room, but a row shows the colour alone.
- `npm run build` in `web/` makes `web/dist`: `index.html`, the files of `web/public/` at its root,
  and one script and one stylesheet with a content hash in their names under `assets/`. The server
  serves every file of it under its name, `/` being `index.html`, so a new file needs no line there.
  `crates/board-server/src/assets.rs` embeds the directory (release builds; debug builds read it from
  disk) and gives a file its content type by its extension. A new extension needs a line in
  `content_type()` there and in the table of `crates/board-server/tests/it/page.rs`.
- `storage-carry-over.ts` copies what the browser stored under the keys of the page's earlier name
  to the present keys, once in each browser.

## The terminal, the layout and the on-screen keyboard

- `terminal-queue.ts` is the page's ordered queue of the terminal WebSocket's frames. Anything that
  reacts to a terminal frame goes through it.
- `terminal-size.ts` holds the page's side of the terminal size: the arithmetic that turns the
  room the terminal has into a size (`room()` from the page's measures, `fit()` from the room; the
  room has no minimum height in pixels, only the floors of `fit()`: 5 rows, and 60 columns unless
  the caller asks for another, as `terminal-room.ts` does with `leastTerminalColumns()` of
  `page-layout.ts`: 40 side by side, 60 on a phone;
  `leastHeight()` is the height on screen of those fewest rows), and the
  rules of when the page takes the size, with their timings: a page never gives it up, and the owner
  follows its room while it is visible, also without the focus. It decides nothing about
  other pages: it says what it wants (`wantSize`) and believes the latest `sizeFact`. Until the first
  fact of a connection, which a server that tells facts sends before the first catch-up ends, it
  uses `fit` and goes by the `size` and `responder` frames. An adjustment of a
  handle (one drag, one run of its key presses or one reset) asks for no size while it lasts and for
  at most one at its end (`adjustmentStarted()`, `adjustmentEnded()`, `adjustmentCut()`).
- `page-layout.ts` holds the page's layout rules: how the window is
  arranged (`arrangement()`: `desk`, the side-by-side layout, from 900 px of width, by touch as
  with a mouse, and `phone` below or where the safe areas at the sides leave no room for the rail of
  the sessions, the narrowest reading view and the narrowest Control view), which panes are shown and
  which are rails (`views()`), whether
  the window has room for all three (`allPanesFit()`), what a press that closes or opens a pane
  leaves closed (`paneChange()`, read back by `readClosed()`), which parts of the page
  surround the terminal (`controlParts()`: header, bar, terminal frame, key row, message box, by
  pointer, arrangement and view; its `form` field says whether the start form opens over the page, as
  it does under the bar and beside a terminal, or is a part of it), when an on-screen keyboard leaves room only for the part being typed in (`squeezed()`, under
  `SQUEEZED_HEIGHT`) or too little for the bar (`lowWithKeyboard()`), where the terminal stands (`terminalPlace()`, the measures `terminalRoom()`
  gives to `terminal-size.ts`; the compact view is measured by its own box and never by
  `visualViewport.offsetTop`, which Safari on iOS has already taken off every box), how high the
  terminal's frame is and which part of a frame lower than the terminal shows
  (`terminalFrame()`, the cursor's row), how high the message box's field is on a phone or tablet,
  where it grows only while the terminal keeps its fewest rows (`messageBoxHeight()`), whether the start form's boxes can still scroll under
  one (`scrollsWithin()`), how far a key or a turn of the wheel scrolls the pane (`keyScroll()`,
  whose page goes by the height that is seen, and `wheelScroll()`) and which keys press a focused button instead (`pressesButton()`), whether the on-screen keyboard is open (`keyboardOpen()` for one measure,
  `nextKeyboard()` over time, which remembers heights by window width and records them only once
  width and height have been still for `KEYBOARD_SETTLE_MS`, kept shorter than the `settleMs` of
  `terminal-size.ts` so that the session is resized once), the
  recognition of the `` Alt+` `` chord, the status line's greatest height (`statusRoom()`, applied by
  `fitImageStatus()`) and what counts as a short upright screen (`shortUpright()`, the class
  `short-upright` on `.wrap`). The layout's CSS is
  keyed on attributes of `.wrap`, which only `frame.ts` writes, first of all `data-arrangement`, `data-view`
  (`both`, `overview` or `control`) and `data-rails` (the panes closed to a rail, `sessions` and
  `control`, set apart by a space; absent with none). The selected place of the session (`items`, `initiative` or
  `control`) is `place` of `stores/selection.ts`; `rules/places.ts` says which places a session has
  and which view shows each (`viewOf()`). What scrolls depends on the arrangement: in `desk` the
  sessions list or rail, `#main-scroll` and `#control` each by themselves, in `phone` the pane
  `#page-pane`. The document does not scroll, except where a browser scrolls it for a focused field,
  which is undone for a field in a sheet (see "A sheet and the on-screen keyboard").
  `scrollerOf()` of `place.ts` is the only code that names what scrolls a view: take
  `overviewScroller()` and `areaSeen()` (that element's box, less what stands over its lower end:
  the reading view's foot, which holds its message box, and on a phone the bar of places or the
  message box opened in its place; only
  `lowerEdgeRoom()` measures that room), never the window's scroll. `#page-pane` stands around the sessions column, the handle and the workspace and
  has a box only in `phone` (`display: contents` otherwise). There `.wrap` is the page frame, fixed
  in the window with the top bar at its head and the pane below; at the lower edge the bar of places
  floats over the pane, or the foot of the sessions list stands; the start form that opens over the page is placed inside the
  frame, below the top bar; the settings, the view of usage, shortcuts, session menu and opened row
  are sheets. A sheet with `underHead` (the view of usage) is, wider than 700 px, a panel 64 px
  below the frame's top, under the usage strip, and at most the frame's height less 88 px; up to
  700 px it comes from the bottom as the others do. The
  frame stands at `--frame-top` and is `--frame-height` high; without them the style sheet gives it
  the whole window, top 0 and `100dvh`. It is in use from the focus of a field that opens the
  keyboard until, after the focus has left the last one, a wait of `KEYBOARD_SETTLE_MS` without new
  values has ended (`frameInUse()`), and only then does it follow the visible viewport
  (`framePlace()`); while the page is pinched larger it keeps the window's size. At rest neither
  variable is set, because iOS may go on reporting the visible part of a keyboard that has closed.
  Side by side on a touch screen (`touchPanes()`) `.wrap` is a frame of the same kind, with the
  panes in it; with a fine pointer the panes stand in the whole window and the frame does not
  follow the viewport (`frameFollows()`).
  The compact Control view takes the two from `--visible-top` and `--visible-height`, by the same
  rule (`compactPlace()`), but it follows the visible part of a pinched page, also at rest.
  `on-screen-keyboard.ts` writes all four in `readViewport()`, the one way for every event, timer
  and focus change; it reads again after a wait until two readings are the same, as iOS changes the
  values late or without an event. While a sheet's field is typed in it also reads on every frame for
  a while (see "A sheet and the on-screen keyboard"). The keyboard is open for the session (the message box
  or the terminal) or for the page (any other text field): `keyboardUse()`, held in
  `LayoutStore.keyboardUse` and as `data-keyboard` on `.wrap`. In `phone` only the session's use
  changes the parts around the terminal and resizes it, and either use takes the bar of places
  away. On a touch screen with panes either use does, as the keyboard takes from the height of all
  of them: the class `low-panes` of `.wrap` takes the bars of all panes away together where little
  is left (the sessions foot stays), the key row shows only while the Control pane has the focus
  (`LayoutStore.controlFocused`), and what is read in the reading view keeps its place (`keepPlace()`).
  The usage strip above the panes goes with the keyboard and comes back after it, in the same draw as
  these parts (`drawParts()`) and not by following the signal, so the terminal's size is asked for
  once each way. While it stands, `--strip-height` of `.wrap` is its height, for what is fixed to the
  window.
  On a touch screen a focused field of the page is
  scrolled to the centre, of its own pane where there are panes, at every step of the keyboard
  until the reader scrolls, and no input sticks to the pane's edge over it; a field in a sheet is
  instead brought to the middle of what scrolls in the sheet, and only where it and its label are not
  whole in sight. With a coarse pointer what is pressed as a whole (buttons,
  summaries, labels of checkboxes and radios, the phone's bar and the bar of places) is not selected
  by a long press, and what is read is, an item's title in the label of its checkbox included.
  `phone` drops the columns' boxes with
  `display: contents` and orders their parts with `order`. There the page has two levels:
  the sessions list, a page of its own (`listInSight()` of `sessions.ts`) drawn by the component
  that draws the list at the side, and above it the session with its places, which the bar of places
  chooses among; elsewhere the row of tabs at the foot of the session's header does, a tab list
  (`PlaceTabs` of `place-tabs.tsx`). `components/page.tsx`
  renders the start button at the foot of the list's page, at the head of the list or in the
  sessions rail, and the session
  menu, which both arrangements have, so each exists once. In the Control view alone `#app` stays, because it holds the header.
  In `desk` the user can close the sessions pane and the Control pane, each to a rail 48 px wide
  and for every session (`closeSessions()`, `closeControlView()` and `readClosedPanes()` of
  `layout.ts`, `closed` or no key at all under `agent-board.sessions-pane` and
  `agent-board.terminal`). `#sessions-rail` (`components/sessions-rail.tsx`, by the rules of
  `sessions-rail.ts`) then stands in the place of the list, or `#terminal-rail`
  (`components/terminal-rail.tsx`) in the place of `#control`, with `data-view` `overview` and the
  reading view centred in its pane, at most `--measure-alone` wide. Where the window lacks the room for
  all three panes and neither is closed, the sessions show as their rail and nothing is stored;
  opening them there stores the terminal as closed. A session without a terminal has no Control
  pane and no rail of it. A session started from the page opens the Control pane
  (`openControlPane()`). Closing it goes through `showControl(null)`, like leaving the view, and
  the draft stays in `stores/messages.ts` and `imagesLeft` of `stores/terminal.ts` keeps the pending
  images. In `phone` nothing closes, and what is stored is left as it is.
  It also holds the rule of the split, the reading view's share of the width it has with the Control
  pane, which the divider sets (`halves()`, `readSplit()`, `splitText()`, `overviewWidth()`): the
  reading view is at least 380 px wide and leaves the Control pane its least (`leastControlWidth()`:
  375 px, or what 80 columns take where that is less), which is its only greatest width. Without a
  split it is as wide as it gets while the terminal keeps 80 columns at its own text size, up to
  500 px, from a window of 1300 px to 560 px, and a limit never rewrites the stored split. It holds the divider's
  keys
  too (`dividerKey()`: Left and Right move it by 16 px, with Shift by 80 px, Home and End go to the
  limits, Enter resets; a double click resets as well). The page keeps the split in `localStorage`
  under `agent-board.split`. The sessions pane has a handle of its own, with the same keys
  (`sessionsRoom()`, `sessionsWidth()`, `sessionsKey()`), in `desk` while it is no rail; it is
  236 px by default, 264 px from a window of 1300 px, and from 184 to 360 px, and its width is kept
  in whole px under `agent-board.sessions`. A container rule holds in any font: with a mouse the
  head is one line from 268 px on. Pause all in the sessions foot and in the foot of a phone's list
  says what fits its main part, which `components/fitting-step.ts` measures: "Pause all (3)", then
  "All (3)", then its icon and number alone; with a session tag as the target, "Pause Teal (2)",
  then "Teal (2)", then the number, each with the icon and the tag's square. Its name and tip stay
  whole. The foot has one height with and without Pause all and with either target, so nothing
  moves when the session controls are read. The column scrolls as a whole in a low window, and a question or a
  report that opens in the foot is brought into sight by scrolling it (`showInColumn()` of
  `components/page.tsx`): to the foot's end where it and the two buttons below it fit in the column
  together, and else just far enough for the question or the report, to its beginning where it is
  higher than the column.
  `SESSIONS_HANDLE` and `DIVIDER` in `layout.ts` hold what
  differs between the two, and the pointer, key and adjustment code of `components/handle.tsx` serves
  both. Whether all three panes fit (`allPanesFit()`) goes by the default sessions width, so no
  drag closes a pane; the terminal frame's side margins (`--term-inset`) are part of what 80
  columns take. `sizeColumns()` sets `--sessions-width` and `--main-width` on `.wrap` only where
  the width in use differs from the style sheet's own. The content of the reading view must hold at
  380 px in a wide window; in a pane wider than its column (`--measure`) it stands in the middle.

### A sheet and the on-screen keyboard

While a field in a sheet has the focus on a touch screen, the sheet stands wholly in the visual
viewport, above the keyboard, and the page behind it stands still. Every field that opens a
keyboard counts by being inside `dialog.sheet` (`sheetAround()` of `components/sheet.tsx`), so a new
sheet needs nothing of its own. Only a coarse pointer counts (`isFollowed()` of
`on-screen-keyboard.ts`): with a fine pointer, in a sheet without a focused field, and where the
visual viewport does not shrink (a tablet's floating or split keyboard, a hardware keyboard) nothing
moves. Fields outside a sheet are not concerned.

- Within a frame of each `resize` and `scroll`, up to 700 px wide the sheet's lower edge is on the
  visual viewport's, less the safe area. Wider, the sheet stands in the middle of what is left
  or, where it is measured from a pane, of that pane, wholly in sight as it does there without a
  keyboard. Under 360 px of visible height it takes all of it in every width (see below).
- The field is whole in sight with its label, and the foot's button too where the visual viewport is
  at least 320 px high. `showInPane()` scrolls what scrolls in the sheet for it, by `scrollToField()`
  of `page-layout.ts`, never the document.
- In a visual viewport under 360 px high the sheet takes all of it and its head is one line, and head
  and foot leave at least 96 px for the body. Under 220 px the foot scrolls with the body, so that the
  field and the control that sends it both stay reachable. `sheetRoom()` of `page-layout.ts` holds
  both limits and decides which applies; `markSheetRoom()` writes that as `data-room` on the dialog,
  and the style sheet goes by it.
- The bar of places is not drawn over or beside the sheet while the keyboard is open
  (`updateKeyboard()`; `sheetPlace()` lets the sheet cover the bar's room), and returns after.
- The style sheet places every sheet by `--frame-top` and `--frame-height`, the variables of the page
  frame. A sheet that is measured from a pane (`over-pane`, `clear-of-places`) takes the
  `--sheet-*` variables besides, which `sheet-place.ts` writes from `sheetPlace()`. CSS alone does
  not hold: only a layout viewport that shrinks with the keyboard moves a fixed box, which
  `interactive-widget=resizes-content` in `index.html` asks for. Chrome on Android and Safari from
  27.3 do that, and nothing is then moved twice, as the visual viewport has no offset in it.
- WebKit counts `getBoundingClientRect()` from the visual viewport, other engines from the layout
  viewport. `sheetPlace()` therefore uses only the distance between the pane and the frame, and
  takes the frame's own top from the caller (`frameTop`). Never add `offsetTop` to a measured box.
- `viewportTop()` takes the top of the visual viewport from `pageTop` less the document's scroll,
  because `offsetTop` can be out of date in iOS.
- iOS may move the visual viewport some 300 ms after its `resize`, without an event. From the focus
  and from each `resize` and `scroll` of the visual viewport, `on-screen-keyboard.ts` therefore calls
  `readViewport()` on every frame for `KEYBOARD_FOLLOW_MS`, and then rests. Two equal readings do not
  end this, as they also come before such a late move. A touch does not end it either; after it, a
  reader's scroll is kept until the next `resize`.
- The scroll of the sheet and of the document are taken at the focus. The document's is put back at
  every reading. Both are put back when the keyboard has closed, by a blur, by a dismissal that
  leaves the focus, or with the sheet.

`tests/browser/phone-keyboard.ts` is a stand-in for the keyboard: it sets the values and sends the
events, late or not at all, and can count boxes from either viewport. It shows that the page follows
what is described here, not what a phone does. The `stand-in-keyboard-*` scenes of
`scripts/page-pictures.mjs` use it too.

What browsers do, as read on 2026-12-30:

- Chrome on Android resizes only the visual viewport unless the page asks for `resizes-content`; in
  Safari the layout viewport and viewport units stay
  (<https://developer.chrome.com/blog/viewport-resize-behavior>).
- Safari 27.3 supports `interactive-widget`; its notes do not mention pages on the Home Screen
  (<https://webkit.org/blog/18661/webkit-features-for-safari-27-3/>).
- WebKit takes the visual viewport's offset off client boxes, `documentToClientOffset()` in
  <https://raw.githubusercontent.com/WebKit/WebKit/main/Source/WebCore/page/LocalFrameView.cpp>.
- Values that come late, stay after the keyboard has closed, or disagree with `pageTop`:
  <https://bugs.webkit.org/show_bug.cgi?id=265578>, <https://bugs.webkit.org/show_bug.cgi?id=297779>,
  <https://bugs.webkit.org/show_bug.cgi?id=311821>. The late move without an event was measured in a
  simulator of iOS 18 (<https://github.com/human-kit/ui/pull/357>).
- `overflow: hidden` does not keep iOS from scrolling the document
  (<https://bugs.webkit.org/show_bug.cgi?id=240860>).
- The VirtualKeyboard API and `env(keyboard-inset-*)` are not in all browsers, and no source was
  found for WebKit, so the page does not use them.

## The message box

- `components/message-box.tsx` is the one message box, of the Control view and of the reading view.
  It takes a `MessageSender`: that of the Control view (`message-box.ts`) types into the terminal and
  takes images, that of the reading view (`components/delivery-box.tsx`) posts to the server and opens
  Control for images.
- The draft of each session is in `stores/messages.ts`, shared by every box and moved when the
  session goes on under a new id. It and the messages sent are in memory only.
- While the host is away nothing is sent and nothing is kept to be sent later: without
  `hostReached()` neither sender sends, the text stays in its field and a failed message stays as it
  is. "Send", "Send again" and the picture button of the Control view are held as every control that
  writes is. What only opens something stays pressable, the reading view's picture button and "Open
  Control" among them, as do "Copy" and "Discard".
- `message-delivery.ts` sends, `sent-messages.ts` keeps each message until it is delivered or the
  user decides, and follows the board's `messages`; `rules/sent-messages.ts` says what each line
  reads and offers.
- `components/overview-foot.tsx` holds the reading view's box, or the line in its place
  (`overview-message.ts`), and the messages sent. Those that did not arrive show without a box too.
  The foot stands over what scrolls, which keeps `--foot-height` clear at its end. `measureFoot()` of
  `place.ts` writes it: when the foot shrinks while the lists are at their end, the room is given
  back only as they are scrolled away from it, so that no row moves. The wheel over the foot scrolls
  the lists (`pane-scroll.ts`). On a phone the foot has a height there only on an on-screen keyboard:
  closed, or open over the row of the places, it takes none, as the row's room is kept already.
  `areaSeen()` still counts what an open box covers (`overviewFootRoom()`).
- On a phone that foot is a box that the message button opens. `rules/message-button.ts` says what
  the button does, whether it is dimmed, its name and its mark. `message-opening.ts` opens and closes
  the box, and `openBox` of `stores/messages.ts` says where it is open. A press draws it at once
  (`drawMessageBox()`) and gives it the focus in the same task, as a phone opens its keyboard for no
  other. A draw closes a box that has no place any more, as after a change of session or place or
  under a sheet (`closeUnfitBox()`). `outside-tap.ts` closes it on a tap beside it and keeps that tap
  from the page. It goes by the pointer going up without a move or a `pointercancel`, since iOS sends
  no click on plain parts of a page. Where the keyboard hides the button as the box closes, the button
  gets the focus once the keyboard has gone (`giveOwedFocus()`).
- The closed box stays on the page, transparent and with its controls inert, so that a screen reader
  still tells what becomes of the messages. It grows out of the button and goes back into it
  (`--reveal-x`, `--reveal-y`), with `--motion-reveal-in`, `--motion-reveal-out` and
  `--motion-ease` of `tokens.css`. What goes fades out in the first sixth of that time, and
  only then does what comes fade in: the bar and the button on one side, what is in the box on the
  other, so that the controls of the two are never read at once. The box's ground is there after the
  first sixth of the opening and stays until the box's controls have gone. The bar and the button
  fade each by itself: an opacity on their row would take their blur away. Only `opacity` and
  `transform` move, so the state is there at once. Nothing moves with reduced motion or on the
  keyboard.
- Every duration, distance and easing of a motion is a custom property of `tokens.css`, and every
  motion stands under `prefers-reduced-motion: no-preference`, moves `transform`, `opacity` or a
  colour, and ends in the look the page has without it. A bar's fill is moved within its clipped
  track, the mark of a working session pulses, and the mark of a tapped notification fades out
  (`data-fading`, which `notices.ts` sets once `data-landed` is taken off).
- What the reader's own move brings into sight fades in: `own-moves.ts` (a switch of list, session
  or place) and `layout.ts` (a pane closed or opened) mark it with `markArrival()` of `frame.ts`,
  which takes the mark off when the fade ends. `components/unfolding.ts` does the same for a block
  that unfolds within a sheet. Nothing that holds the terminal fades. The ground of the chosen place
  slides along the bar of places as an element of its own (`.place-highlight`).
- A sheet rises and its scrim fades by CSS transitions of the `dialog`. `close()` is called at the
  press; where the browser can keep a closed dialog above the page (`overlay` with
  `allow-discrete`), `components/sheet.tsx` keeps its content, inert, until it has gone, and
  elsewhere it closes at once.
- A change of the colour scheme is shown at once: `instant-scheme.ts` finishes the colour
  transitions that it starts on the controls.
- The bar and the button are translucent. The open box is not, as it is read and written in.
- The box's controls are told by their fills. The field's border is transparent, not gone: forced
  colours draw it, and with `prefers-contrast: more` it takes `--edge`. In the `desk` arrangement's
  `.overview-foot` the box is on another ground, so its field and picture button are filled with
  `--bg`; on a phone and in Control they and the close button have `--message-fill`.
- `components/key-row.tsx` draws the keys under the Control view's box. A key is a `button.key` with
  a `span.key-face` in it. The button is what is pressed, and the buttons stand edge to edge, so that
  no press falls between two keys. The face is what is seen, narrower by `--key-inset` at each side,
  which leaves a gap to the next one. `.key` is no `.btn`, whose border, fill and shadow would be
  drawn around the face: it has rules of its own, its pressed look among them, and `base.css` leaves
  it out of the general one.
- The keys and the box have two looks, and only `data-keyboard` on `.wrap` chooses, whether it says
  `session` or `page`, never the device's name. With it, `.control-input` sets the `--key-*` colours
  to the `--keyboard-*` ones and paints its ground, field and picture button to match, and a pressed
  key takes the face of the other kind, not `--key-pressed`. The message button's box takes the same
  ground, field and buttons there. In the `desk` arrangement a second shadow paints the pane's
  padding under the inputs, so that no height changes. The arrow keys show drawings of `drawings.ts`
  in place of words.

## Sessions on the page

- `session-follow.ts` holds the rule by which a page follows a session to
  its new `sid` after `/clear` or a resume: which `sid` the page wants, where `moved` (the top-level
  object of `GET /api/board`, old `sid` to new `sid`) leads, whether the page also leaves an ended
  session's board whose link has moved on, and when to hold the terminal during the gap between the
  old session's end and the new one's start. `terminalSwitch()` says what a replacing terminal takes
  over from the one on screen: the focus, only if it was in that terminal, and whether the message
  box keeps what it holds. `itemPlace()` finds the item a row's input is for, or says that its
  session or item is gone; it never follows `moved`, since items stay under the old `sid`. The server
  only remembers the moves; the link stays in the board file, and `moved` decides nothing but where a
  page looks.
- `session-starting.ts` holds the rule for a starting session on screen,
  a session host the board server started through `POST /api/start` to which no live session is
  linked yet: on each poll, whether the page stays on the terminal, asks `GET /api/start/<name>`, follows the session to its `sid`, or reports that
  it ended or that the board server forgot it (`decide()`).
- `image-attach.ts` holds the page's rules for an image given to a session,
  the line in which images and a Send go into the prompt (`ImageLine`) included. It touches no DOM or
  network; `image-line.ts`, `image-handover.ts` and `images.ts` do that for it.
  - Whether Claude Code took an image is read from the screen (`readPrompt`, `labelShown`,
    `labelHolds`), by a rule measured on real Claude Code 2.1.355, which a new release can break.
    The agent list below the prompt was measured on 2.1.358, with one subagent; `inList` in a
    reading says that the list has the focus.
    A draft too tall for its prompt box (`hiddenRows`) and a question below a scrolled-up view
    (`questionOutOfView`) were measured on 2.1.358 in the fullscreen renderer, at 45x18 and 36x14,
    the question at 45x30 too. A terminal too low for the prompt (`tooLow`) was measured there at
    60x5, where the cursor stands on the prompt box's upper line in the last row; at 60x6 and 45x6
    the prompt shows. All three are known only by the recorded wording and place; anything else is
    read as an ordinary screen.
    The cases of `web/tests/fixtures/prompt-screens.json` marked `recorded` come from real
    sessions. A new case is written there by hand: only the screens it compares (`cols`, `cursor`,
    `rows` of one-cell characters, and `shaded`, the rows with a background of their own), from a
    throwaway session, with private text replaced. Never commit the recording itself. A single
    screen with its expected reading goes into `prompts`. The test "the fixtures hold every case"
    counts the cases of each array.
  - For a terminal that is too low, a Send with images asks for room (`makeRoom`): on a touch screen
    `image-line.ts` takes the focus from the message box, which closes the on-screen keyboard, and
    the line goes on when the prompt shows.
  - Whatever else the page writes that can change a session's prompt goes through `sendInput` in
    `terminal-input.ts`, which tells the line, so that a label showing later is not taken for its image's.
    Mouse reports change nothing there and go through `sendTerminal`. A change of size makes the
    line read its screen anew and costs time, so while a line runs the page still does not change
    the terminal's room by itself, `makeRoom` apart.
  - While the line holds the prompt, `image-line.ts` tells the server with `holdPrompt` and
    `releasePrompt` frames over the terminal's WebSocket, so that no typed delivery lands between
    its steps.
  - `POST /api/sessions/<sid>/images` runs outside the board-write lock (`handlers/images.rs`).
    `crates/board-server/src/images/directory.rs` alone writes in the images directory and keeps its
    limits, under a lock of its own and without following links; beside it only
    `board_server::cleanup` removes there, the directories of session hosts that are gone.
    `readable_from` in `images.rs` decides both what the route takes and `images` in the board payload.
- `session-groups.ts` holds the rule of how a session stands in the sessions list (`sessionRow()`):
  its group (Waiting for you, Running, Paused or Ended), its mark and its second line, as parts (what waits,
  the state with its time, how far the initiative is; a trouble is the only part) and as words with
  no time in them. `state-parts.ts` says which time belongs to a state and makes the parts of it for
  the row, the header and the phone's bar; a part holds its time as data, and `line-parts.ts` words
  it where it is drawn. When a session finished or stopped is a part of its own, such as "stopped
  7 min ago". `row-marks.ts` has three marks of a session. The header and the phone's bar show that
  of the state alone (`stateMark()`), beside the state's words. The rail shows `sessionMark()`, which
  is amber for every session in "Waiting for you" that is not silenced and pause bars in "Paused". A
  row of the list shows the same, unless its count has more than reports: the count then says that it
  waits, and the row takes `markBesideCount()`, which is never amber. The header and the phone's bar
  say a trouble in words. Reports alone do not put a session into "Waiting for you". `sessionRows()` of
  `sessions.ts` puts the rows group by group, the order the list draws and the keys for the previous
  and next session follow, and `otherSessionsWaiting()` counts its rows that call for the user,
  without the selected session, for the phone's back arrow.
- `rules/paused-and-silenced.ts` says what a pause or a silence changes for a reader: the group, the
  words, whether the count is in a total and whether a notice is due. The server has the same rule in
  `crates/board-core/src/paused_and_silenced.rs`, and the cases in
  `web/tests/fixtures/paused-and-silenced.json` hold both together: change one side with the other and
  the cases. `rules/pausing-words.ts` has what the page says of pausing, resuming and silencing, and
  `rules/resume-sheet.ts` the rules of the sheet to resume.
- `callsForUser()` of `sessions.ts` alone says which sessions call for the user: the ones on the
  board that are not silenced. The counts in the title, on the icon and on the back arrow go by it,
  and by `silenceShown()`, which takes a silence the page has not read back yet
  (`pendingSilences` of `stores/rows.ts`, written as a pending tag is).
- `session-state.ts` holds the one rule for the state of a session and for
  what the header and the phone's bar show of it, which `session-groups.ts` draws on for its row:
  the first state that applies, its texts, the count, the one trouble sign, since when, when the
  session was last heard from and the result (the `finishedNote` of finished work, none while Claude
  works). "Finished"
  is told only by `finishedAt`. A stop on an error of the API goes before waiting and finished, and
  its words end with what kind of error it was where the page knows that kind; the words are the
  server's (`ErrorKind::clause`). It exports `shown()` and `stateWords()` and reads no DOM or clock;
  `sessions.ts`, which holds what the stores say of the sessions, gathers its facts in one place
  (`sessionShown()`), and the page only draws. Time alone can make a session quiet, so the page's
  30-second timer redraws when a tab's state changed (`sessionStatesChanged()` of `page.tsx`).
  The result is the session's own words, so it is inserted as text. Of `derivedNow` the page reads
  only the time, for when the session was last heard from. The page shows neither its text nor an
  `excerpt`, though the server sends both.
- The drawings are in `drawings.ts`, and the classes and words of a count and a notice in
  `marks.ts`. `components/marks.tsx` has their JSX forms and the state mark, which
  `rules/row-marks.ts` chooses.
- `mirrored-items.ts` holds the page's rules on the `mirroredItems` of a
  session: which are open or just ended (`open()`, `listed()`), what a row shows of one (`lines()`),
  the one line that says what waits (`summary()`), what a notification says of one (`asked()`) and
  what the search looks through (`searchText()`).
  No field is taken to be well formed, and every text is inserted as text. No other code reads
  `session.mirroredItems`. Open ones count with what waits for the user in what the page shows, never
  in what is handed back or delivered (`needsYou()`). `listedCount()` of `sessions.ts` is that count
  of what the place Inbox lists, which the number on the "Inbox" button shows, and `waitingCount()`
  adds one for a turn stopped on an error, for the counts of a whole session.
- `rules/session-tag.ts` holds the tag's words and names. A tag is drawn in two forms: the tag edge,
  a bar along the left edge of a session's row in the sessions list and of its button in the rail
  (`.tag-edge`), and a small square (`.tag-square`) in the menu's choices, in the header beside the
  tag's name and in the phone's bar. `tag-control.tsx` is the choice in the session's menu, none for
  a starting session or a board that cannot be read.
- A pending tag (`pendingTags` of `stores/rows.ts`) is what the page shows before the board it reads
  has it: `setTag()` of `board-changes.ts` shows the choice at once and writes one at a time, so that
  the last one chosen is the last one written. It is dropped once a board read after the answer is
  shown, and at a failure, which the menu says. Every reader takes the tag from `tagShown()` of
  `sessions.ts`.

## Notifications on the page

- `notification-rules.ts` holds the rules of which browser notifications
  are due, in six kinds: items that need the user, reports to read, a blocked session, a stop on an
  error, an ended turn and a paused session that works again. A silenced session has none, and a
  paused one neither an ended turn nor a stop on an error. A notification's heading says what it is
  for, and its body names the session, followed by what an entry adds (`detail`), except where the
  heading counts several. A notification of reports has titles only, never a report's text.
  `input()` makes what `notices()` takes from a session of `GET /api/board` and its
  stored items. The server makes the same notices in Rust (`crates/board-core/src/notices.rs`), and
  the cases in `web/tests/fixtures/notices/` hold both together: change one side with the other and
  the cases.
  Both list a session's items by `order`, then by how long they have waited (`createdAt`, which the
  board sets), and give a notification about items the `item` a click opens at, the one that has
  waited longest.
  It gives the `notices` of a board with the keys the shared record knows them by (`notices()`), what
  one poll leads to (`poll()`), what is left to raise after the settle time (`settle()`), and the heading,
  body, tag and view of one (`shown()`). It touches no storage, timer or clock: the record and the times
  come in and a new record goes out. The page keeps the record (`agent-board.notified`) and the
  three switches (`SWITCH_KEYS` of `stores/notifications.ts`), of which the one for reports is on
  until switched off, and forgets the record only when all three are off.
- `push-rules.ts` holds the rules of the page's subscription to push
  notifications: why notifications cannot be used (`unavailable()`), the lines about push (`hostLine()`,
  `failureLine()` with `openingFailureReason()`, `pressFailureLine()`), what an opening of the page
  and the host's answer to a check lead to (`opening()`, `afterCheck()`), when a failure ends the
  subscription (`givesUp()`), the request bodies and the query of `api/board` (`boardQuery()`). It
  touches no browser API of notifications or push, storage or request: `web/src/push.ts` gathers the
  facts and carries out the answers. The browser keeps the id the host gave under
  `agent-board.push-device`, the only sign that it was ever subscribed. The permission and the
  stored switches are no signals, so `readSwitchFacts()` of `stores/notifications.ts` is called
  wherever one may have changed. While a press on a switch is carried out, `pendingSwitch` of that
  store shows the switch as pressed and the switches take no other press; if the work fails,
  `push.ts` stores the switch as it was and notes why in `pushFailure`, for the line under the
  switches.
- `web/public/service-worker.js` has three jobs: it keeps the page on the device (see [The kept
  page](#the-kept-page)), it shows the notification of a push, and on a tap it focuses the board and
  tells it the session and the item, or opens a window. It shows something for every push, also for
  one it cannot read, as a browser may withdraw the permission of a worker that does not. It is
  served at the root under this fixed name, which installed devices have registered and which gives
  it the page's scope. The page registers it at every start where the browser has service workers,
  which is at https, `localhost` and `127.0.0.1` only.
- `web/public/manifest.webmanifest`, served at the root too, makes a board added to the Home Screen from a secure
  address an app of its own. It has no `id`, so its start address identifies the app.

## The kept page

A device must never stay on an old page. The worker and `web/src/page-build.ts` (its rules are in
`rules/page-build.ts`) hold to that together. A page build is one build of the page: its document
with the script and the stylesheet it names.

- **What the worker answers.** It touches only `GET` requests for the page's own files. A request
  below `api/`, for another path or origin, or with another method goes to the network as if there
  were no worker, and nothing of it is stored. The document comes from the host. The kept page
  answers when the host fails, answers with a status of 500 or above, or takes over 1 s
  (`HOST_LIMIT_MS`); without a kept page the worker waits for the host. A script or a stylesheet
  comes from the page build it belongs to, else from the network. The fonts, icons and manifest come
  from the device and are fetched again for the next time.
- **What it stores.** `agent-board-page:<path>:build:<id>` holds one page build, and
  `agent-board-page:<path>:files` the fonts, the icons and the manifest. A page build is stored only
  when its document, script and stylesheet have all arrived whole, the document last; then every other
  build is deleted. A device that refuses the storage loses its kept page rather than keep an old one.
- **How a page comes to the host's build.** `page-build.ts` compares the running build with the
  host's at every start, at every return to the page and when the host answers after being away. In a
  page in sight a read of the board also starts a comparison once the last is a minute old and none
  is unanswered (`comparisonDue()`), as a restart between two reads is never seen; it normally costs
  a 304. If they differ, it has the worker keep the host's build, unless that build already waits for
  its reload, and reloads, once for each build: `agent-board.reloaded-for` in `sessionStorage` holds
  the build it reloaded for, and a window that cannot store it is not reloaded. This also works
  without a worker.
- **Asking the worker to keep.** The worker acknowledges the message at once and sends the result
  when the keep is over, and the page waits 10 s in all. A worker that acknowledged and gives no
  result in that time counts as a host that does not answer, as it may still be fetching: the page
  does not reload, and a later comparison asks again. One that does not acknowledge is an older
  worker and counts as none, so the page reloads, once for that build and under the usual holds. So
  an open window also follows a host that is put back to an older version.
- **What holds a reload back.** `mayReload()` says it, and it is tried again after every read of the
  board: a page that is hidden, an open start form, sheet or menu, a write without an answer, a key in
  the focused terminal less than 10 s ago, images being made ready or sent, and unsent text. Text in
  the field with the focus, the terminal's apart, always holds. Other unsent text holds where
  `holdsReload()` says that the user can still send it or that it is on its way: the draft of an
  answer while its item is open and either not yet answered or in the form to change the answer; the
  draft of a message, and one shown as failed, unconfirmed or of unknown outcome, while its session
  still takes messages, from the board or through the terminal of its Control view; a message still
  being sent; images not sent while their session's terminal is live. Other such text is lost when the
  page takes up a new version. Whatever new part of the page holds something the user would lose
  belongs into `reloadHolds()`.
- **The way back.** An earlier `service-worker.js` without a `fetch` handler takes over when the host
  serves it, and the page is then the host's. It does not delete the caches.
- **Deleting what the device holds.** `deleteKeptPage()` of `page-build.ts` deletes every cache of the
  board at its path, the page builds as well as the fonts, icons and manifest. It leaves the worker's
  registration, which pushes need, and the caches of other boards of the origin. The worker keeps the
  page again when it is next opened. `deleteKeptBoard()` of `stores/kept-board.ts` deletes the kept
  board of the address, its time and what waits to be written. It leaves everything else the browser
  remembers, and the next read of the board is kept again. Nothing calls `deleteKeptPage()` yet, and
  `deleteKeptBoard()` only runs for a copy that is refused, unreadable or cannot be drawn. A sign-out has to call both, once the page reads the board no more.

## Starting sessions

- The server remembers each start that succeeded (`crates/board-server/src/starting.rs`): the
  identity of its session host (its own pid and the program's), location and directory, in memory
  only, so a restart forgets them. Which of them are starting sessions is worked out at each use and
  never stored: the session hosts are asked before the board-write lock is taken, and one to which a
  live session is linked is not starting. They are listed in `starting` of `GET /api/board`, and
  reached by name through `GET /api/start/<name>/terminal` and `POST /api/start/<name>/ending`,
  which must never reach a session host the board did not start.
- What a start has to tell about its window (`window_notice()` in `start.rs`) is kept with the start,
  in memory only, and is `windowNotice` of the session linked to it in `GET /api/board`.
  `POST /api/sessions/<sid>/window-notice` with `{"dismissed": true}` dismisses it, for a paired
  device or the owner. The page shows it in that session's place Inbox, after "To read"; a
  starting session shows none. The reply of `POST /api/start` still has `warning`, which the page
  does not read.
- A starting session has the Control view, with no row of tabs or message box: alone in `phone`, and
  in `desk` beside the pane of the reading view, which holds the session's head over one sentence that says it
  is starting. Where no window shows the session, the line that says how to join it, with "Copy",
  stands under the status in the bar over the terminal; a phone shows nothing else of that bar, so
  there the line stands above the terminal. The page never sends anything to the terminal by itself (no Enter, message, start-form text
  or page shortcut) and never moves the focus into it: what the program asks there may be a
  folder-trust question. Only what the user types or presses on the key row reaches it.
- The start form and the sheet to resume have the switch "Open a terminal window" (`#start-window`,
  `#resume-window`), which opens as `openWindow` of `GET /api/start` says. What is offered and why
  not go by the pair that fits the switch: with it on, `available`, `reason` and `startNotice`; with
  it off, `available` and `reason` of `withoutWindow`, and no notice. `window` is sent only where the
  switch differs from `openWindow`, and a server without `openWindow` gets no switch.
- The session menu of a live session with a `name` has two entries: the line `agent-board attach
  <name>` (`#session-attach`) with "Copy", and "Open a window on the desktop"
  (`#session-window`), which posts `{}` to `/api/sessions/<sid>/window`. The menu stays open, and one
  line under the entry says what the press did: that the window is being opened, then `says` of the
  answer's `window`, or the server's words when it is refused. The line goes when the menu closes or
  the entry is pressed again. As its words change, the line is brought into sight, and the names of
  outputs that the answer's `window` gives stay whole in it.
- On a phone the session menu is a modal dialog, and everything outside one is inert, so the hidden
  field that `copyText()` selects without `navigator.clipboard` has to stand in the topmost open
  dialog rather than in the body.

## The place Deploys

- A session that says it is a deploy hub has a row "Deploys" on its page, which leads here; the
  deploys are drawn on no session's page.
- The deploys are a place of the board and not of a session: no session is selected while they are
  on screen. Their address is `#deploys`, and `#deploys/<entry id>` with the sheet of an entry open
  (`rules/fragment.ts`, `web/src/opened-deploy.ts`).
- Every answer of the board may carry `deploys`, a summary with a stamp, the number that waits, the
  numbers under way and offered, and what calls. The sessions list's row, the count in the title and
  the icon and the notices are made from it alone.
- The whole queue, `GET /api/deploys`, is read only while the place is on screen
  (`web/src/deploys-reading.ts`): as it comes on screen, with every read of the board (every 2 s),
  when the summary's stamp changes and after a press. A read overtaken by a later one changes
  nothing, and the last queue that was read stays on screen when a read fails.
- The queue is not kept on the device. Over the kept board and while the host is away the place opens
  all the same, but nobody reads: the first board that the host answers brings the queue, and the
  sheet of the entry in the address opens with it. Until then the place says "The board is being
  read." or "The host is not reached.". A read that failed because the host went away is no failure
  of the queue, and is forgotten.
- Meanwhile the buttons that send are held, also "Deploy" in the form and "Save note". What only
  opens a sheet, asks or edits a note is not, so a text can be written before the host is back.
- `stores/deploys.ts` has what the page knows of the deploys and what the user has open or typed
  there. `rules/deploys.ts` words and orders the queue; which entries wait for the user and what can
  be pressed on one are the server's to say. The page only chooses where a press is drawn: "Call off"
  of an entry under way stands in its sheet and not on its row (`rowPressesOf`).
- "Waiting for you" starts with the session to accept as the hub, the `toAccept` of the answer's
  `hub`, also while another hub runs. The offers have a list of their own, "Offered", because the
  number on the row does not count them.
- The page of a session that says it is a deploy hub never says that nothing needs the user while
  the summary has a deployment that calls (`deploymentsWait`, `overview-lists.ts`): it names the
  place Deploys instead.
- `web/src/deploys-presses.ts` sends the presses, each of which stays under way until a read shows
  its outcome, and `web/src/deploy-form.ts` has the form that asks for a deploy, from an offer, an
  entry or a pull request's item. `components/deploys-place.tsx`, `deploy-entry.tsx`,
  `deploy-form.tsx`, `deploy-steps.tsx` and `deploy-parts.tsx` draw them.
- What GitHub says of an entry comes with the queue, already decided: its standing, its runs and
  jobs, the expected steps, the time left and why GitHub was not read. `rules/deploys.ts` words it. A
  row shows the time left, the steps of one run of the entry (`deploy-steps.tsx`), that this run was
  matched by guess, a standing that contradicts the hub and why GitHub was not read; the entry's
  sheet has the rest. A cause that stops
  every read (the hourly limit, a missing login, a pause that still runs) is said once above the lists
  instead of in the rows (`notReadOfAll`, `notReadOfRow`).
- The styles of the line of steps fill it from the right end and let a step without room wrap out of
  sight, the earliest first, then the last. The one thing measured is how many wrapped
  (`sayLeftOut()` in `deploy-steps.tsx`, on each drawing and on a `ResizeObserver`), for the "+1
  earlier" and "+1 later" beside the line: they are counted again with these in place, and one that
  would cut the current step is not said. On a phone the lines are all in sight: the current step
  wraps and is never cut, and the others are marks.
- What the hub was typed about a reading comes among an entry's lines, and the server says whether a
  line is shown and whether it can be sent again. Why an entry needs a hub is its `needs`, which
  `rules/needs-hub.ts` words for the entry and for the heading of its notification. Who waits for a pull request comes with its entry (`waiting`) or, for one
  outside the queue, in the answer's `followed`, drawn under "Not queued: followed for a waiting
  session" with the parts of a row and no presses (`FollowedRow`); the name of a waiting session
  opens it (`Waiter` in `deploy-parts.tsx`). An answer without these members adds nothing to the
  page.

## Items, lists and views

- `search-field.ts` says when the search field is there: while the session has an item, a view has
  rows a search could find, or the field holds text or has the focus.
- `tapped-notice.ts` says where a tap on a notification takes the reader (`landingOf()`): to its item
  if that still waits, or is a report still to be read, and is on the page, which then opens, else
  to the top of the lists, and nowhere once the reader has scrolled or typed.
- `places.ts` says which places a session has (Inbox, Initiative, Control), where the reader lands
  and which key goes to each.
- `fragment.ts` reads and writes what the page's hash names: nothing for the sessions list, else
  `<sid>`, `<sid>/item/<id>`, `<sid>/initiative`, `<sid>/control` or `starting:<name>`.
- `page-history.ts` says what becomes of the browser's history, so that going back goes up a level
  or closes what lies over the page. Coming back to an entry whose topmost thing over the page is
  closed by now goes on to the entry beneath, one entry at a time, and forward again by one if that
  one shows another session.
- `top-bar.ts` says what gives way in the top bar when its room is short.
- `item-rules.ts` holds the page's rules on items: which command blocks and
  answer options an item shows (`options()`), whether it still has an option as the user was shown it
  (`hasOption()`), what each copy control copies and its button id (the id, a block, the answer, "Copy for
  agent"), what that button reads and is named (`copyLabel()`), what the search looks through, which
  pull requests are finished, and the order and numbering of items. `answerDelivery()` alone says
  what became of an answer on an item; whatever shows that reads it and not the item's delivery
  fields. `tick()` says what marking an action done or not done asks of the server, and
  `askedAgain()` of `item-groups.ts` whether the session has taken that back. A stored item is not
  taken to be well formed. Which `commands` the server accepts is `board_core::commands`.
- `list-update.ts` holds the rules by which the reading view's lists change while they are on
  screen: the `steps` that turn one keyed list into another (`steps()`), the `mark`,
  a string of all a row is drawn from (`rowMark()`), the rows in sight, found by measuring as few as
  can be (`rowsInArea()`), the row whose place says how far the page
  shifted (`lookedAt()`) and the `correction`, the one scroll by a difference after an update
  (`correction()`, `restAfter()`). `list-outline.ts` holds the outline of the lists, their parts and
  the rows in them: which rows are not folded away (`openRowsOf()`) and the steps between two
  outlines (`stepsBetween()`).
- `read-reports.ts` holds what the page keeps of a read report whose body it fetched, until the
  session writes the report again; `web/src/report-bodies.ts` does the fetching and
  `components/report-body.tsx` draws the body. An open sheet asks again by itself when its report has
  a new version, and shows the text it has until that one's comes.
- `initiative-section.ts` holds the rules of the initiative: which shapes of a session's
  `initiative` and of its plan the page knows, the four groups and their order (from the server's
  `ended` and `waitsFor`, from `step-sentences.ts`, and among the phases in progress of a group from
  the share of their tasks done; the rows' keys keep the file's order), the head (its count, figures
  and warning) and the rows, those of phases in progress with what their bar draws.
  `components/step-row.tsx` gives that bar to `ListRow` to stand between title and line, a child of
  the column of text with no width of its own: it ends the same little way short of the column on
  every row, clear of the row's outline and hover tint. Where the server says since when a task's
  agent does what it says, those words are a part with lines of its own (`alone` in
  `line-parts.ts`), and the time is a part behind it, `this step for …`, which is left out
  together with its words where there is no time to say (`onlyTimed`).
  `initiative-step.ts` says what is told of one
  phase or task opened by itself, and makes its `reference`: the one line that names it to a session
  and the short form of it that the sheet's head shows (`StepHead` of `components/opened-step.tsx`,
  whose control copies through `useCopy()` and not through the rows' store). `ended` may be
  an estimate and is never shown. `web/src/views/initiative.ts` draws from these rules. The plan's
  texts come from files, so they are inserted as text. A plan's pull request address may be `http`,
  which `safeUrl` refuses, so what shows it carries its own `href`.
- `time-ago.ts` holds the words for how long ago a time was (`ago()`) and how long something has
  lasted (`lasting()`), both rounded down, so that neither says more than has passed, the time of
  day, with the day where it is another one (`clockText()`), one of those two alone
  (`clockOrDay()`: the time of day for today, else the day, without a year), and how long something
  took (`duration()`, rounded down too and finer on purpose).
- `web/src/views.ts` holds the page's rules for custom views, the blocks of the reading view that
  only some sessions have: the registry of view modules, which of them a session draws (`compose()`),
  the words they add to its title (`labels()`), the rows of a view with its head first, as they are
  now or in a search (`framed()`), the mark of a view's row (`rowMark()`) and the memory of folds,
  also as several tabs share it (`mergedFolds()`).
- The reading view's lists are groups of rows (`ListGroup` of `components/grouped-list.tsx`), and a
  list can close with folded ends of groups (`FoldedEnd`), as the initiative's does with
  "Completed". A view module makes a group with `tools.group`, never with `tools.row`. The number
  beside a group's name is plain; only a number of what needs the user, which in a session's count
  takes in its unread reports, is a `Count`: amber, and quiet where reports alone make it up
  (`countClass()` of `marks.ts`). The items end in up to three folded ends that follow each other,
  "Read reports" (key `read-reports`), "Finished items" (`finished-items`) and "Closed pull
  requests" (`finished-prs`), each with its own label and number and one group without a label
  inside; an empty one is left out.
  `rules/item-groups.ts` decides the groups of items, `rules/view-head.ts` the head of a
  view, and `rules/row-lines.ts` and `rules/row-marks.ts` a row's second line and mark.
  A `nested` row, such as a task's under its phase, begins where the text of the row above it does,
  but in a window under 368 px where that row itself does, so that its title keeps its room.
- A press on a row of an item, a phase or a task opens it by itself in a sheet, which
  `web/src/sheet-place.ts` keeps, in a window wider than 700 px, in the part of the reading view's
  pane above the bar of places. There it is a box that never overlaps the bar and ends at least 8 px above
  it. The session's menu, a sheet where the bar stands, takes its box from the same measurement
  (`placeSheet()`), which `followMenu()` makes as the menu opens, before it shows. At 700 px and
  under, a sheet reaches the lower edge of the screen and covers the bar.
  `web/src/opened-row.ts` opens and closes it, also when its row goes, and `components/opened-row.tsx`
  draws it; `rules/opened-item.ts` decides an item's words and buttons. A press gives it a history
  entry, a tapped notification none.
- `CustomViewGroup` of `components/custom-view.tsx` fills `ViewGroup`, folds through `folds.ts` and
  hands `draw()` its `tools`, which are all a module may draw with; the initiative's also gets
  `openStep` and draws `StepRow`. `view-details.ts` asks for a module's `detail`.
  A module's row without `itemId` is keyed `<sid>/view/<name>/<row key>`; one with `itemId` is that
  item's row, with the item's key and controls, drawn through `tools.itemRow()`. When its mark
  changes, a row without `itemId` keeps its element and its button and has its content built anew,
  while one with `itemId` is replaced. The keys in `Views.FRAME_KEYS` are the frame's own.
- A view module is `web/src/views/<name>.ts`, a module whose default export is its declaration.
  `web/src/registered-views.ts` registers every file of that directory, so a new module needs no
  line elsewhere. It imports what it uses and touches no browser global and no DOM of the page.
  `web/tests/unit/view-contract.test.ts` runs each one against its sample,
  `web/tests/fixtures/views/<name>.json`: `session`, `detail` where the module has one, and
  `smallest`, the smallest session.
- The lists are never emptied and filled while they stay on screen: `readLists()` of
  `overview-lists.ts` says which groups and rows there are to be, and the components render them by
  key, so a row that stays in its group keeps its element, except an item's row in a view, which is
  replaced when its mark changes. They stand in three containers of `#app`,
  `main-views` (the header, or what stands in its place), `main-items` and `main-initiative`, which
  stay the same whether they stand under or beside one another; while the row of tabs is drawn,
  `main-items` and `main-initiative` are its tab panels. `main-initiative` has the
  initiative alone, and the place that is out of sight stays as it was drawn last (`PlaceContent`
  of `components/overview.tsx`). `main-items` has, in this order whatever waits: "Needs you",
  "To read", the notice of the start, "Pull requests, in merge order", the custom views, "Waiting on
  others" and the folds "Read reports", "Finished items" and "Closed pull requests".
  While the Control view stands alone they stay in their containers, hidden and as they were drawn last
  (`hiddenLists` of `stores/drawing.ts`), until another session comes on screen; `lists` is `null`
  then, and whatever acts on rows goes by that.
- A new kind of row needs a stable key (the `sid` and the item's id, `itemKey()` of
  `session-follow.ts`) and a mark of all it shows (`rowMark()` takes every field of the item except
  those `list-update.ts` names as drawing nothing). Its handlers ask `itemAt()` or `placeOf()` when
  they are used, and never act on the item the row was built from, nor on the `sid` or `items` of
  `stores/selection.ts`: while the user types, or presses a control with the mouse
  (`SessionFollow.pressed()`), the redraw waits in `requestRedraw()`, and another session may be
  selected by then. While it waits, `redrawItem()` still draws the row just pressed and what counts
  it, and `drawTakenBack()` the items whose tick or answer the session has taken back. Drafts,
  editing and pending changes are kept by `itemKey()`, and a draft goes only once its answer is saved.
  A mirrored item's row is keyed and marked the same way, but it is no item: `itemAt()` finds none
  and it has none of an item's controls and no delivery status: `answerDelivery()` and
  `offersClose()` give none for its kinds. The button of its sheet opens the Control view of the
  session the row was drawn from (`openControlOf()`), and says so when that session is no longer on
  the board.
- A pending change is what the user did to an item that the board does not show yet. `save()` of
  `board-changes.ts` draws it before it is sent. `rules/pending-change.ts` says how the item looks
  with it, and `itemsShown()` of `sessions.ts` is the one place that applies it: whatever draws or
  counts items reads them there. `notices.ts` and `placeOf()` read the board's own. It ends when a
  board is drawn whose read started after the write was answered (`endedBy()`), or when the write
  fails, which takes it back and says why. A read that fails after a write ends nothing and is not
  reported as a change that was not saved. A second change to the same row is ignored until then.
- The browser's scroll anchoring stays on: nothing sets `overflow-anchor`, and an update sets no
  margin, padding, width, height or position on the lists' containers. `keepPlace()` of `place.ts`
  runs a change, which has drawn itself when it returns, and then calls `settlePlace()`, which
  corrects what anchoring left and takes the reader to what a tapped notification named. A change of
  `stores/rows.ts` draws itself with `drawRowValues()`. A change made outside a redraw that can
  change a height above or in the lists goes through it: `setNote()`, `showCopied()`, `showBoard()` of
  `board-reading.ts`, the rewrite of the time labels every 30 seconds, `sizeColumns()` of
  `layout.ts`, through which every change of the columns' widths passes, and `showPendingRow()`, when
  the row of pending images comes, goes or moves. What is corrected by is the row being looked at, or,
  where the user folds or unfolds something, the button they pressed: `redraw()` and `keepPlace()`
  take it, and then only it and the first row in sight, which serves when the button is gone
  afterwards, are measured before the change. A press on a fold of the items goes to
  `changeFinishedFold()` of `folds.ts` with the fold's key, and one on "Completed" to its
  `changeFold()`, whose redraw opens or closes it, so that the button is seen before. Which rows are
  not folded away follows from the lists that are drawn (`openRows()`), for `markCursor()` too. The
  user's own opening of the start form does not go through it.
  At its very top and end the page does what every web page does, on purpose:
  there is no correction at the top, and what the end of the page leaves of one is dropped, so a
  header moves down where folding leaves the page too short to be scrolled as far as before.
  `startAtTop()` goes to the top when another session comes on screen; lists that were off the page
  meanwhile go back to where `leave()` found them.
- What a redraw brings arrives softly, through `inMotion()` of `movement.ts`: it reads what is drawn,
  lets the redraw run, reads again and plays the difference. What is new is told by the pure
  `rules/arrivals.ts` from the two readings, never by a CSS entry animation, which would run again
  each time an element comes back on screen. A part of the page counts only where it was drawn before
  with the same choices of the reader: session, place, search, arrangement, widths. So
  nothing is new at the first drawing, after the kept board, after a switch or a search, nor is the
  content of a custom view whose details have only just come (a plan says so by `aria-busy`). The
  rows of an opened fold do arrive, and those of a closed one leave. A row is told by its id, and one that stands in another group than before has arrived there. A mark
  that turns from amber to grey with the same drawing has changed its colour alone.
- What has left a list, in the same sense, fades out as a copy (`leaving-copies.ts`) while the list
  closes in the layout at once; what closes up waits `--motion-follow-delay` for it. The copy is
  inert, hidden from assistive technology and without ids, lies where the part was seen, under the
  rows that glide, and is never read as a part of the page, so it takes no press, focus or place.
  It goes when its animation ends, or by a timer where none runs, and at once on a switch or a
  search. A row that only came to another group glides and leaves no copy.
- The layout is final at once and movements are transforms, opacity and colour, played with
  `element.animate`, so that they stay apart from the reader's place, which is read from the layout.
  The tint of a row is the exception: it is a CSS animation of the row's `::after`, which
  `data-arrived` starts, as each `element.animate` of a pseudo-element makes the browser style the
  page at once. For the same reason the motion tokens and the window's height are read before
  anything is marked. A row whose way does not cross the window neither glides, comes in nor tints,
  as a long list has most of its rows there.
  `keepPlace()` runs under `atRest()`, which holds every running movement at its end while the change
  and the correction are made; one that the change cancels stays cancelled. `inMotion()` reads what
  is pushed aside where it is seen, and then starts its new glide from there. `data-arrived`, `data-changed`, `data-grew` and `data-gliding`
  stand on an element only while its movement runs, for the style sheets. Where motion is to be
  reduced nothing is read or played.

## xterm.js, the fonts and caching

- xterm.js, which the Control view uses, is the npm package `@xterm/xterm` at an exact version. The
  page imports `@xterm/xterm/lib/xterm.js` and `css/xterm.css`. The package's `module` entry,
  `lib/xterm.mjs`, is a different file, which has not been checked and is not used. A version is
  taken only on purpose: install it with
  `npm install --save-exact --ignore-scripts @xterm/xterm@<version>` in `web/`, check touch
  scrolling, the kitty keyboard protocol and the picture of a session joined late in it, then write
  the SHA-256 of the two files into `web/tests/unit/xterm-package.test.js`, which fails until then.
- `vendor/nerd-fonts/` holds the unmodified Nerd Fonts symbols-only font
  (`SymbolsNerdFontMono-Regular.ttf`). `web/public/symbols.ttf` is a link to it, so the page build
  has it at its root and the server sends it at `/symbols.ttf`. The `@font-face` in
  `web/src/styles/base.css` names it from the root (`url("/symbols.ttf")`), as "Symbols Nerd Font
  Mono" with a `unicode-range` of the Nerd Font code points, and `--terminal-font` in `tokens.css`
  lists that family after `var(--font-mono)`. The licence texts of its glyph sets are at
  `/symbols-licences.txt` (`web/public/symbols-licences.txt`, a link). Never edit or reformat the
  font, keep `jj fix`
  away from it, and check the checksums in `vendor/nerd-fonts/README.md` after a commit. To update
  it, fetch the release asset with
  `gh release download <version> -R ryanoasis/nerd-fonts -p NerdFontsSymbolsOnly.tar.xz`, extract
  only the `.ttf`, `LICENSE` and `README.md`, copy the font and licence with `cp`, and update the
  version, checksums and the licence table of the glyph sets in that README, and the licence texts of
  those sets in `vendor/nerd-fonts/LICENSES.txt`. Then run `npm run licences -- --write` in `web/`,
  which rewrites `THIRD-PARTY.md`. The font is 2.6 MB, over
  jj's default size limit for new files: `jj --config snapshot.max-new-file-size=<bytes>` lets one
  command snapshot it.
- `vendor/nerd-fonts-2/` holds a subset of the symbols font of Nerd Fonts 2.3.3, U+F534 to U+F8FF,
  from Material Design Icons, for the symbols the older Nerd Fonts 2 had there. It is served and
  declared like the font above, as `/symbols-v2.ttf` and "Symbols Nerd Font 2 Mono", which
  `--terminal-font` lists last; its notices are at `/symbols-v2-licences.txt`
  (`web/public/symbols-v2-licences.txt`, a link). Never edit or reformat it either; its README has
  the checksums and how it is made.
- Caching: the files under `assets/`, whose names change with their content, are sent with
  `Cache-Control: public, max-age=31536000, immutable`; the document (`/`), `/symbols.ttf` and
  `/symbols-v2.ttf` with an `ETag` of their content and `Cache-Control: no-cache`, and an empty 304 answers a matching
  `If-None-Match`; every other response is `Cache-Control: no-store`.
