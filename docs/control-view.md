# The Control view

The board page can show a controllable session's terminal, live, and type into it. A session has up
to three places:

- **Inbox:** the board's items.
- **Initiative:** the [initiative section](initiatives.md), for a session that has one.
- **Control:** the terminal, the Control view, for a live controllable session.

In a window 900 px wide or more, by touch as with a mouse or trackpad, the Inbox or Initiative and the
Control view are shown side by side (see [Both views side by side](#both-views-side-by-side)), and
a row of tabs under the session's header chooses between Inbox and Initiative: Inbox with its
number, Initiative with a round mark while a phase waits for you. In a narrower window the bar at
the bottom of the page chooses among all three places. The number on the Inbox is the [count of the
session](items.md#the-count-of-a-session) without the one for a stop on an error, and it stays in sight in
the Control view. The Control view has no search, and the page's keyboard shortcuts are off while
the focus is in it, except `[` and `]`, which are off only in the terminal and the message box.
The Inbox and Initiative together are called the reading view below.

The address says which place is open: `#<sid>` is the Inbox, `#<sid>/initiative` Initiative and
`#<sid>/control` the Control view, so a link to any of them can be shared or bookmarked. An empty
address is the list of sessions on a phone. The browser tab's title names the session on screen, as
"(2) <title> - agent-board", with the number of what waits for you on all sessions that are not silenced. The page
remembers per session in the browser whether you last used the Control view, so a session you switch
to with `h` and `l`, or beside the list, comes up there again; an address with a fragment always
wins. A session you choose from the list on a phone always opens at the Inbox. A session started from the page that has not registered yet has no `sid`; its address is
`#starting:<name>` (see [When the session asks something
first](starting-sessions.md#when-the-session-asks-something-first)). When a session's link moves to a new `sid` (after
`/clear` or a resume), the page follows it and rewrites the address to the new `sid` in the same
form, `#<new sid>/control` included (see [Linking to the board](sessions.md#linking-to-the-board)). In the
side-by-side layout the Control view, unless it is closed, stands beside whatever the address names.

- **A session that has not reported its terminal yet** cannot be reached and has no Control place;
  side by side it has no Control pane and no rail, and the reading view says why under the session's
  header. This passes with the session's next report.
- **A session that has ended** has no Control place either, and no Control pane or rail; side by
  side the reading view shows "This session has ended." under its header. To start a new one, see
  [Starting a session from the page](starting-sessions.md).
- **A live session** shows its terminal and the message box, and by touch the key row too (side by
  side only while the focus is in the Control view). In a window narrower than 900 px they stand
  under the bar at the top of the page, which shows the state of the connection while there is none
  (see [On a desk and on a phone](#on-a-desk-and-on-a-phone)).

The terminal brings its own symbols fonts, so the icons of a status line or prompt show on a device
that has no Nerd Font, the padlocks and other symbols of the older Nerd Fonts 2 among them.

The terminal shows the session as it is now, at the session size, scaled down to fit the width of
the screen. A session that was started before you opened the page shows its current screen, with no
earlier history. This is polished for Claude Code's fullscreen renderer; with the classic renderer
the page shows only the visible screen at first.

The session keeps the size of the viewer used last, a page or a desktop terminal. The page you use
gives the session its own size by itself; there is no control for it. A page that shows a session's
Control view, is visible and whose window has the focus (an active page) takes the size when it
becomes active, also after a reconnection, and when you use it. The page that owns the size then
follows its room (the window, a phone or tablet turned, the panes, the on-screen keyboard, the
message box) once the room has settled, for as long as it is visible, with or without the window's
focus. A hidden page asks for nothing and is measured again when it is shown. A tablet that shows
the terminal takes the size like any other page that shows one, side by side too. The room is what
the terminal has between its top and the bottom of the window (the visible viewport by touch), less
the message box and the key row under it, and in a window narrower than 900 px less the bar of the
places and the gaps around it; there is no minimum height in pixels, but the session never gets
fewer than 5 rows. In a window narrower than 900 px it never gets fewer than 60 columns, and in the
Control view of the side-by-side layout never fewer than 40: there it gets the columns that fit the
pane at the terminal's own text size. Where the room is narrower than those fewest columns, the page
shows them scaled down. In a narrower window the Control view uses the window's full width; the
reading view keeps its reading column. In the side-by-side layout the room of the Control pane
counts, also while you only read the reading view, and scrolling the reading view does not change
it.

Opening the Control view, and every reconnection of an active page, asks for the size once, after
the room has settled (about a quarter of a second), so a page whose layout is still moving does not
resize the session several times. Showing the page's browser tab again in a focused window, and a
click or a key in the Control view, take the size at once. A window that gets the focus back takes the
size only when the focus is held for about 300 ms, so a window you pass through on the way to another
does not take the size from another viewer.

Looking elsewhere resizes nothing. The session keeps its size when you show another session, show the
Inbox or Initiative in the place of the Control view, close the Control view of the side-by-side
layout, hide the browser tab, move to another window or close the page, and when the page's
connection is lost or the board server restarts. A desktop terminal gets its size back when you use
it: by a click into its window or a switch to it where the program has focus reporting on (Claude
Code has), otherwise by the first key there. A page that owned the size and was closed, or lost its
connection, leaves nobody owning it until a viewer is used; a desktop terminal that attaches
meanwhile owns it. A page that reconnects without the focus owns nothing until you use it. A
connection that dies without saying so, such as a phone that lost its network or a laptop that went
to sleep, is noticed too: the board server pings the page every 2 seconds and ends a connection it has
heard nothing from for 6 seconds. A page that is only slow is kept as long as it answers.

- **Two pages on one session**, such as a phone and a desktop browser: the one you used last
  (opened, focused, tapped or typed into) owns the size, and the other shows the session scaled
  until you use it. A narrow Control pane that owns the size can leave the session with fewer than 80
  columns, also after you closed it, until you use another viewer.
- **A desktop terminal and a page showing the same session on one screen** cannot both fit: one of
  them shows the session at the other's size, with a notice in a smaller desktop terminal and a
  scaled picture in the page.
- **Every change of the session size** is one the program redraws for. With the classic renderer each
  redraw prints the screen again into the scrollback.

When several pages and a terminal window ask at almost the same moment, the board decides for all of
them and tells every page who has the size and what it is, so they do not end up with different
ones. A page's request is answered within 3 seconds: the size is as the page wants it, something else
came first, or it is not known yet. After "not known yet" another answer follows when the board learns
more. The board's request to the session can wait longer than that; each wait has its own end:

| What the request waits for                                                       | What ends the wait                                                                                                     |
| -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| The page has just joined and is still being sent the screen                      | The end of that screen                                                                                                 |
| The board has never read the session's size                                      | The first screen the session sends; there is no answer before it                                                       |
| The connection to the session is lost                                            | The next connection. After three attempts, 1 second apart, the page is told that the session has ended                 |
| The session has the request and is known to confirm what it did                  | Its confirmation, or the end of its connection or the page's; there is no time limit                                   |
| The session has the request and is not known to confirm | A change that shows it was done, a confirmation, or 3 seconds; a request behind one of the board's own waits 6 at most |
| The session sends its screen again meanwhile                                     | The confirmation. What the request came to is then unknown, and the page stays at "not known yet" until it asks again  |
| The same page has asked again                                                    | The answer to the later request, which counts for both                                                                 |
| The page is gone                                                                 | Nothing; the request is forgotten                                                                                      |
| Typed input is ahead of it                                                       | The session reads that input                                                                                           |
| A message or an answer is being typed into the prompt                            | The end of that delivery, which has 5 seconds for its writes and 5 for its end                                         |
| Earlier connections of pages that left are still being emptied                   | Their end, after 60 seconds at most                                                                                    |
| The page fell behind and its session is joined again                             | The end of the old connection, after 10 seconds without progress or 60 in all                                          |
| Too much input of the page is waiting, so the board has stopped reading the page | Room for more; the request is not read before, and there is no answer                                                  |

So there are two exceptions to the 3 seconds: a session whose size was never read, and a page the
board has stopped reading. 

To type, tap or click the terminal and use the keyboard; what you type goes to the session as typed.
Two inputs help on a phone:

- **The message box** sends text as one message, even with several lines. "Send" or Ctrl+Enter sends
  it, and the box empties. The session receives it as one paste followed by Enter when its program
  has switched bracketed paste on, and as plain text followed by Enter otherwise. It is also where you
  paste on a phone: hold a finger in the message box, choose Paste, then "Send". A long press on the
  terminal offers no Paste, because the terminal is not a text field you can edit, and a page opened
  over plain HTTP cannot read the clipboard, so the board has no Paste key either. The field is a
  filled pill, as high as "Send" and as the filled "Add images" button beside it.
- **The key row** has eight keys a phone keyboard lacks: Esc, Shift-Tab, the four arrows, Enter and
  Ctrl-C, all in one row on a screen 360 px wide too. A key does not move the focus, so it does not
  open or close the on-screen keyboard. Side by side the row shows only while the focus is in the
  Control view. With a mouse or trackpad there is no key row: a desk keyboard has those keys. The
  keys stand apart, the arrows in the shade of a keyboard's letter keys and the others in that of its
  function keys, and a pressed key takes a shade of its own, plainly apart from both. While the
  on-screen keyboard is open the keys, the message box and the ground under them take the colours of
  a phone's keyboard, where a pressed key takes the other kind's shade, and otherwise those of the
  page.

A session can also be given images (see [Images](images.md)).

To scroll, drag a finger over the terminal or use the mouse wheel. With the fullscreen renderer,
Claude Code scrolls its conversation; with the classic renderer the page scrolls only what it has
received since it connected, which is the last 5000 lines.

The connection state shows above the terminal: "Connecting…", "Connected", "Reconnecting… (attempt
N)" and "Ended". When the connection drops, or nothing arrives for about 10 seconds (the server sends
something every 2 seconds), the page reconnects by itself, after 1, 2, 4, 8 and then every 10
seconds, and at once when you come back to the page. Every reconnection shows the session's current screen again. While not connected, the buttons are off and
the message box keeps its text. A page that is slow, or stops reading, never slows the session or
the other viewers: the board server drops what it cannot deliver in time and sends the screen again.

The page talks to the board server over a WebSocket, which joins the session as a browser viewer.
What the page sends and the session shows is recorded as described under [Security](security.md).

## On a desk and on a phone

The page has two arrangements, chosen by the room the window has, for touch and for a mouse alike.
From 900 px of width the sessions, the reading view and the Control view stand
[side by side](#both-views-side-by-side), on a tablet or a large phone on its side as well. Below
900 px the page shows one view at a time. It does so in a wider window too where the safe areas at
the window's sides, such as those of a phone's cut-outs, leave the Control view less than its least
width beside the rail of the sessions and the narrowest reading view: with 59 px at each side, below
930 px. What this page says of a window narrower than 900 px holds there as well. The pointer (a
finger or a mouse) decides only how touch behaves: the size of what is pressed, the key row, the
on-screen keyboard, dragging over the terminal and the area of the handles.

From 900 px of width:

- **The sessions** stand in [a list](#the-sessions-list) at the side, headed by "Sessions", the "New
  session" button and the button that closes the sessions to [a rail](#both-views-side-by-side). In a
  narrow column, and by touch at any width, the heading and the close button have the first line and
  "New session" stands below. When not all rows fit, a line at the lower edge of the list says how
  many are below and how many of those are in "Waiting for you"; a press on it scrolls on. Below the
  list stand the warnings, when there are any, and at the lower edge of the window
  ["Pause all"](#pausing-resuming-and-silencing-on-the-page) and the Settings button.
- **The settings** open over the page from the Settings button, which shows a drawing alone and is
  named "Board settings". They hold [these groups](#the-settings). "Close", Escape, going back and a
  press beside them close them.
- **The handle at the list's edge** changes its width, 236 px at first (264 px in a window 1300 px
  wide or more) and from 184 to 360 px, by dragging or with the keys of the
  [divider](#both-views-side-by-side). A double click or Enter resets it. The browser keeps the
  width, under `agent-board.sessions`, like the split.

In a window narrower than 900 px the page has **two levels**: the list of
sessions, and above it one session. **A bar** stands at the top of both. It stays there, and what is
below it scrolls; the page as a whole does not move.

- **The list of sessions** is a page of its own. Its bar says "Sessions" and has the Settings
  button, and "New session" stands at the foot. It has the same rows as the list at the side, each
  ending in a chevron. The warnings are here, at the end of the page.
- **A session's bar** has a back arrow with the number of other sessions that wait for you, the
  session's displayed title in at most two lines, one in Control, with its state under it, and a menu
  button `⋯`. Beside the title stands the square of the [session tag](#the-session-tag), if the
  session has one. While the terminal of the open Control view is not connected, the state of the
  connection stands in place of the state. A press on the title scrolls to the top.
- **A bar at the bottom** switches between the session's [places](#the-control-view): Inbox, with
  the number of what waits for you, Initiative and Control. It floats in the middle, clear of the
  window's edges, and what you scroll shows through it, blurred; the end of a list scrolls clear of
  it. A press on the bar beside its buttons, or just under it, does nothing. Beside the bar floats
  the [message button](items.md#a-message-from-the-reading-view), and the message box it opens stands in the
  place of both. Where the system asks for less transparency, more contrast or its own colours, the
  three are solid. Should a device stutter under the blur, `--places-blur: none` in
  `web/src/styles/tokens.css` takes it away.
- **Back**, by the arrow, goes from any place to the list. So does the browser's or the system's
  back, which also closes the settings, the menu or the form of a new session first. After a reload
  with one of them open, the first press of back changes nothing you see, and going forward or
  reloading opens none of them again. If you tap a notification while the open page shows the list,
  the system's back from the session it opens leaves the page instead. The arrow goes to the list.
- **The menu** begins with the session's whole title, which the bar may cut. It holds the [session
  tag](#the-session-tag), "Copy session ID", "Archive session" and, while the session is live, the
  state of the connection and "End session" (see [Ending a session from the
  page](#ending-a-session-from-the-page)). For a session whose board cannot be read it holds "Copy
  session ID" alone. A starting session has no tag, no "Copy session ID" and no "Archive session".
- **The settings** open from the Settings button. In a window of 700 px or less they fill the screen
  and have a "Sessions" back button; in a wider one "Close" closes them. Escape closes them too.

With a keyboard, `?` opens the list of the page's shortcuts (not in a window narrower than 900 px).
Among them, `1`, `2` and `3` open Inbox, Initiative and Control, `n` starts a new session, and side
by side `[` and `]` close and open the sessions and the Control view. `]` is listed only for a
session that has a Control view. `m` moves the focus into the
[message box](items.md#a-message-from-the-reading-view). `j`, `k` and the arrows walk the rows of items, phases and tasks,
Enter opens the row by itself, and Escape closes it. Space marks an action done, opens a decision at
its answer, opens the Control view for a dialog that can be answered there, and shows or hides a
phase's tasks. While a tab of [the row of tabs](#the-control-view) has the focus, the left and
right arrows, Home and End choose a place instead of the session.

By touch in a window narrower than 900 px, while the on-screen keyboard is open for a field other
than the message box and the terminal, such as the search or a field of the start form, what is below the bar
takes the height above the keyboard, and the field is brought to the middle of it until you scroll.
A long press there selects what you read, such as an item's text, a report or a command, not the
buttons, the bar or the headings that fold.

By touch, while you type in a sheet, such as an answer or a reply, the sheet stands in the part above
the keyboard with the field and its button in sight, and what is behind it stays where it is. With
little room the sheet takes all of that part and its head is one line. With still less, the button
scrolls with the sheet's text, so scroll down to it. Closing the keyboard puts the sheet back.

By touch side by side, the on-screen keyboard leaves the panes where they are, fitted into the part
of the window it does not cover. Their widths stay, so the terminal loses rows only, and a field of a
pane that is typed in is brought to the middle of it, while what you read in the reading view keeps
its place. With less than 220 px above the keyboard the bars at the top of the panes go, while
"Pause all" and the Settings button stay at the foot of the sessions. Moving the focus into or out
of the Control view while the keyboard stays open also changes the terminal's rows, because the key
row shows only while the focus is there.

Sizes go by the input alone. With a finger (a coarse pointer), at any window width, rows, buttons and
the choices in the settings are larger: a row is at least 60 px high against 50, a button 44 against 34.
With a mouse or trackpad they stay small, also in a narrow window. Only the terminal's smaller text
goes by the window, one of 700 px or less in width or 480 px or less in height.

### The sessions list

The first row is "Deploys", which opens [the place Deploys](deploys.md), once there is a queue or an
offer. The sessions' rows lie in four groups, each headed by its name and number. A group with no
session is left out.

| Group           | Which sessions                                                                                                                                                                   | Mark                                                                                              |
| --------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Waiting for you | With an open decision, action or question, blocked in the terminal, stopped on an error, waiting, or with a board not readable. Reports to read alone do not put a session here. | Amber square. Beside a count of more than reports: the state's mark, a grey ring for a wait.      |
| Running         | Every other session that has not ended, starting ones among them.                                                                                                                | Green check mark when finished, grey ring in "Your turn" and without a state, else an accent dot. |
| Paused          | With a [pause](#pausing-and-silencing-a-session), from the press on, unless it waits for you. One that does not run any more is here also when it would wait.                    | Grey pause bars                                                                                   |
| Ended           | The session has ended and has no pause.                                                                                                                                          | Faint ring                                                                                        |

A paused session that waits for you stays in "Waiting for you", with small grey pause bars after its
title. A silenced session keeps its group, with a crossed-out bell after its title; its title is not
bold, nothing of its mark is amber, and the group's number leaves it out and says "· 1 silenced"
beside it.

A row has its mark, the title in at most two lines, a second line that takes the lines it needs and,
when there is any, the [count](items.md#the-count-of-a-session). The second line says the trouble if there is one,
and nothing else. Otherwise it says, in this order:

- **What waits,** what the count holds, such as "2 need you, 1 to read".
- **The state** with [its time](sessions.md#the-states), such as "Your turn for 5 min". A row says "Working",
  "No word" and "waiting" for "Claude is working", "Working, no word" and "Waiting for you". Beside an
  initiative, "Working" has no time. After a count the state is said only where the session is
  waiting, blocked, stopped on an error, working, quiet, starting, ending or finished, and with only
  reports to read also in "Your turn" and "Idle". The words of a pause or a resumed start, such as
  "Paused" or "Resuming…", stand in the state's place; where the session waits for you by its state
  alone, the state is said before them. A stop on an error is said before them whatever else waits.
- **How far its initiative is,** such as "3 of 8 phases · 2 in work", with "1 waits for you" where the
  session has no count. It is left out while the files have a problem.

Nothing of the line is left out: a part that does not fit goes whole to the next line. The row's
tooltip has the title and the second line whole.

"Ended" is folded until you press its label; an ended session on screen keeps its row. The keys for
the previous and the next session follow the order of the list.

The back arrow of a phone's session bar counts the other sessions of the group "Waiting for you" that
are not silenced.

### Usage and this PC

From 900 px a strip across the top of the page shows the
[usage of your subscriptions](usage.md#usage-of-claude-subscriptions), two accounts and "+N" for the others
and three from 1300 px, each with its 5-hour and weekly limit, and then the
[CPU and memory of this PC](usage.md#cpu-and-memory-of-this-pc) with lines of the last 5 minutes. From
1400 px it also names the two sessions that use most CPU. Below 900 px a line above the list of
sessions and its row "Deploys" stands in the strip's place, with the first account and this PC. The
accounts with a current reading come first. Among them an active account comes before the others, of
several the one whose use rose last; with none active the one last seen in use does; the rest follow
by the highest share of a limit. So the line shows the account in use. An old reading says its age. A
dot marks an **active** account, one whose use [rose lately](usage.md#what-the-board-tells), which need not
be the account that takes the next request. A running session's row ends with what the session uses,
CPU alone from 900 px and CPU and memory below it, and the head of the session on screen says both
where it has room for them. A press on the strip or the line opens "Usage and this PC": every
account, the graphs of the PC, the sessions by use and when the usage was read. With usage off only
this PC is shown, and the strip is away while an on-screen keyboard is open.

### The session tag

You can give a session one of five tags, Sky, Teal, Lime, Pink or Purple, to tell it from the others
by its colour. A tag says nothing about the state of the session. Only you set it, in the session's
menu under "Tag", where "None" takes it away. A live and an ended session can be tagged; a starting
session and a session whose board cannot be read cannot. A session keeps its tag when it goes on
under a new id, unless the new one already has a tag of its own.

A tagged session shows:

- a bar in the tag's colour along the left edge of its row in the sessions list, and of its button in
  the rail of the closed list;
- in its header, a square in the colour and the tag's name after the title and labels, and in a
  phone's session bar the square alone beside the title;
- in the desktop terminals that show it, the [tag edge](sessions.md#the-tag-edge-in-a-terminal).

The page shows a choice at once. When it cannot be saved, the menu says "Could not set the tag. Try
again."

### The settings

- **Appearance on this device:** "Theme" is System, Dark or Light, and "Corners" is Soft or Square.
  A choice applies at once. This browser keeps them under `agent-board.theme` and
  `agent-board.corners`, and stores nothing for System and Soft. 
- **Notifications on this device:** the [three switches](notifications.md#push-notifications).
- **This board:** a row for each of the board's other addresses, with "Open on phone" at the end of
  the label when there is a phone link, and "Keyboard shortcuts", which opens the list of shortcuts
  in place of the settings (not on a touch screen).

With a fine pointer the Control view is also:

- **The message box** is one line, and grows while it has the focus or holds text. There is no key
  row.
- **The terminal** ends at the bottom of the window. In a window narrower than 900 px the Control
  view has no header.

Without a fine pointer, in a window narrower than 900 px, the Control view of a live session fills
the visible viewport, the part of the window the on-screen keyboard does not cover:

- **The terminal** takes the height between the bar at the top and the bar of the places. Just above
  the bar of the places sit the message box (one line, growing while it has the focus), with the "Add images" button at its left and "Send" at its
  right, and the key row under it. On a screen at most 480 px high and at least 600 px wide, such as a
  phone on its side, the keys stand in the same row as the message box.
- **While the on-screen keyboard is open** the message box and the key row stay above the keyboard,
  the bar stays at the top and the bar of the places goes. With less than 220 px above the keyboard, such as a phone on its side,
  the bar goes, and so does the key row while the message box has the focus. Once the room has
  settled, the session gets the rows that fit above the message box; when the keyboard closes, it gets
  the larger size the same way. Each is a size change that the program redraws for.
- **With little room**, such as a phone on its side with the keyboard open, the terminal gives
  way and the message box stays in sight. The session keeps its 5 rows, and the terminal shows the
  part with the cursor's row. The focused message box grows, up to six lines, only
  as far as 5 rows of the terminal still fit; where they do not, it is one line and scrolls inside.
- **With less than 120 px above the keyboard**, such as a small phone on its side (an iPhone SE
  leaves 37 px in Safari), only the part you type in shows: the message box with its buttons, or the
  terminal. The rest is back when the keyboard closes.
- **A keyboard you close while turning the phone**, to an orientation the page has not been in
  before and with the field keeping the focus, still counts as open until the focus
  leaves the field or you have opened and closed the keyboard again.

A session that has ended, or cannot be reached yet, has no Control place: the page shows its Inbox.

### Not tried on a device

Nothing below was tried on a phone or tablet, and neither were [the controls of pausing, resuming and
silencing](#pausing-resuming-and-silencing-on-the-page). What you might see:

- A swipe from the edge may do nothing. Use the back arrow.
- The system's back may skip a level or leave the app. The back arrow still works.
- On a session you opened from a notification or an address, the system's back may leave the app
  instead of showing the list. The back arrow still works.
- A sheet may stay open after you go back. A press closes it.
- The keys and the message box over an open keyboard may not match your keyboard's colours.
- The bar at the bottom may come back a moment late after the keyboard closes, or show above the
  keyboard for a moment.
- It may sit close to the line that the phone draws for going home.
- Its blur may look different in Safari, or make scrolling under it less smooth.
- An iPhone may give no tick when you press a switch. The switch works either way.
- In the board opened from the Home Screen, iOS may not draw its own switch as Safari does. You then
  see the browser's drawing or the page's own, and the switch works.
- Side by side on a tablet, an iPad's floating and split keyboards, the bar that a hardware keyboard
  brings and what Safari does when the tablet is turned may leave the panes higher or lower than the
  part of the window you see.

Of the app that opens from the device, these were not tried either:

| Not tried                               | What is not known                                                 |
| --------------------------------------- | ----------------------------------------------------------------- |
| iOS starting the app from the kept page | whether it opens without the PC each time, also after long disuse |
| The number on the icon                  | whether it shows, and clears when nothing waits                   |
| A tap on a notification                 | which way it reaches the page, and whether a second window opens  |
| The icon and the launch                 | how the icon is cut, and what shows before the page is drawn      |

## Both views side by side

In a window 900 px wide or more, by touch as with a mouse or trackpad, the page stands in three
panes: the sessions list, the reading view and the Control view, each scrolling by itself. This is
the side-by-side layout. The session's header is in the reading view, and there is no Control tab: a
session with an initiative has the tabs Inbox and Initiative under its header. A session without a
terminal to reach (not reported yet, ended or with a board not readable) has no Control pane, and a
starting session has its header with the `⋯` menu in the reading view, over "This session is starting.
What it reports will appear here.", beside its terminal.

- **The sessions** are 236 px wide, 264 px in a window of 1300 px or more, or what you give them
  with their handle, from 184 to 360 px.
- **The reading view** is at least 380 px wide, and as wide as you make it with the divider below
  while the Control view keeps its least. Its content is at most 680 px wide and stands in the middle
  of a wider reading view.
- **The Control view** takes the rest, and at least 375 px (less where 80 columns of the terminal
  take less). Its terminal has the columns that fit the pane at its own text size, at least 40; a
  pane too narrow for 40, as with a larger text, shows them scaled down.

The sessions and the Control view each close to a rail 48 px wide, which has no handle beside it:

- **The sessions** close with the button at their head or with `[`. Their rail has the button that
  opens them, with the number of sessions that wait for you, a mark for each session that has not
  ended, "New session" and Settings. The warnings are then one line at the head of the reading view,
  which unfolds when pressed.
- **The Control view** closes with "Close the terminal", the last control of its bar, or with `]`.
  Its rail has the button that opens it and the mark "Not connected"; `3`, `i` and the control of a
  mirrored item open it too, and so does a session started from the page. Closed, it has no message
  box, and the reading view stands in the middle of the room, its content at most 760 px wide. The
  session keeps its size when you close it, on a tablet too.

Where the window has no room for all three panes (below about 1009 px with the usual font) the
sessions and the Control view are not both open: the sessions show as their rail, and opening them
there closes the Control view to its rail. What you close or open is kept in the browser, for every
session, under `agent-board.sessions-pane` and `agent-board.terminal`, and other open tabs follow.
A rail shown only for lack of room is not kept. In a narrower window than 900 px nothing closes, and
what is kept has no effect.

A divider stands between the reading view and the Control view while both are panes, and dragging it
changes the width of both together. By touch the area that takes hold of a handle is below the bars
of the panes and reaches 12 px into the pane at its left and 23 px into the one at its right.

- **Limits:** those of the reading view and the Control view above.
- **With the keyboard:** the divider is a stop of the Tab key. While it has the focus, the left and
  right arrows move it by 16 px, with Shift by 80 px, Home and End take it to the two limits, and
  Enter resets it. A double click resets it too.
- **The session** is not resized while you move the divider: the terminal is only scaled. Moving or
  resetting the divider counts as using the page, a click alone does not, and the session takes the
  size at most once, when you let the divider go (with the keys, a quarter of a second after you
  release the last one). It then has the columns that fit the pane.
- **The split,** the reading view's share of the width of those two panes, is one for every session.
  A window of another width keeps the proportion, within the limits, and a limit does not change what
  is kept. So a much wider window, or a closed sessions list, can give a wider reading view than the
  one you set. Until you first move the divider, and after a reset, the reading view is as wide as it
  gets while the terminal keeps 80 columns at its own text size, from 380 px to 500 px, or to 560 px
  in a window of 1300 px or more.
- **Where it is kept:** in the browser, for the address the page was opened at. `localhost`, the
  `.local` name, a LAN address and a Tailscale name each have their own, and a split set at one is not
  known at another or in another browser. Other open tabs at the same address follow. A browser that
  refuses storage keeps the split until the page is closed.

- **The address:** `#<sid>` and `#<sid>/control` both show the reading view and the Control view
  unless it is closed, and `#<sid>/initiative` has Initiative in the reading view. Closing or opening a pane
  adds nothing to the browser's history, and moving the focus into the terminal does not change the
  address. When the window becomes narrower than 900 px, the page goes on at the view that has the
  focus (the reading view where the Control view is closed), else at the place that the address names.
- **Keys:** the page's shortcuts work while the focus is outside the Control view, and what you type
  reaches the session only while the terminal has the focus. In this layout `i` moves the focus into
  the terminal (a click does too) and opens a closed one, and Alt+` moves it back to the
  reading view; the program does not receive Alt+` there. The terminal is not a stop of the Tab key. The
  pane that has the focus is marked: an accent frame around the terminal, and a hint line in the
  control bar. The page opens with the focus outside the terminal. When it follows a session to a
  new `sid`, the focus stays in the terminal only if it was there. `[` and `]` close and open the
  sessions and the Control view, also while the focus is in the Control view, but not in a field or
  in the terminal, nor while a sheet or the session menu is open.
- **Archive session** and **End session** are in the session's menu, the `⋯` button of its header.
  "Archive session" is there for an ended session too, and asks before it does anything.
- **Copy session ID** in the same menu copies the session's whole id, the one `claude --resume`
  takes. The id stands under the entry, where it can also be selected. A starting session has none.
- **The header** stays full in the reading view: the title, whole, the state with its time and, under
  "Result", [the closing note](sessions.md#the-closing-note). Its menu does not repeat the title.

## Ending a session from the page

"End session" is in the session's menu, the `⋯` button of the session's header (in a window narrower
than 900 px, of the bar at the top), in every place and at every window size. It is offered for a live controllable
session and for a starting session (see [When the session asks something
first](starting-sessions.md#when-the-session-asks-something-first)); for any other the menu has none. The session list,
the places and the Control view have no such control of their own. It
does exactly what `agent-board kill` does (see [Ending a session](sessions.md#ending-a-session)): the
polite stage, a grace period of 10 seconds, then the forced stage. For a cage session the container
is removed, which needs `podman` on the `PATH` of the board service; the service has the user
manager's `PATH`.

- Open the menu and tap "End session". It turns into "End <title>?", with the session's title as the header shows it
  (or "Untitled session"), and "Cancel". Nothing is ended yet, and no browser dialog is shown. Tap
  "End <title>?" to end the session. If you do nothing for 5 seconds, or choose "Cancel", another
  session or another place, it turns back into "End session".
- The control then shows "Ending…" until the session is gone, and the message box and the key row
  are off meanwhile. The terminal stays visible and live. Every page showing the session shows the
  same, because the board server holds the ending, not the page that asked. The session's tab and
  header say "Ending" meanwhile.
- When the session has ended, it has no Control place any more: a page that shows its terminal goes
  to the Inbox. Side by side the Control view goes and the reading view shows "This session has ended."
  under the session's header.
- When it could not be ended, the page says "Could not end this session:" with the reason, in the
  menu and above the lists (by touch in a window narrower than 900 px, over the terminal), the
  "End session" button comes back, and the message box and the key row work again. Using the control again clears the reason. A page that cannot reach the board says so, and the control comes back.
  A failure that the board reports is also marked on the session's tab (see [The
  states](sessions.md#the-states)).

A window the board opened for the session closes because its launcher exits. A session that is not
linked to a tab cannot be ended from the page, unless it is a starting session; end it with
`agent-board kill`. If the board service restarts while a session is being ended, the board server's part of it
is dropped, and a polite stage already sent still takes effect; `agent-board kill` remains
available.

Ending a session this way also ends its [pause](#pausing-and-silencing-a-session), which
`agent-board kill` leaves. For a session that has a pause and does not run any more, `POST
/api/sessions/<sid>/ending` ends the pause only and answers 200 `{"pauseEnded": true}`; the page's
menu has "Give up the pause" for it, which asks "Give up the pause of <title>?" first. The menu of a
live paused session says "Ends the pause too" under "End session". The same request forgets a failed
[resumed start](starting-sessions.md#starting-an-ended-session-again) of the session, with the same answer. A request that
is refused leaves the pause.

## Pausing and silencing a session

You can pause a session, resume it and silence it, [from the page](#pausing-resuming-and-silencing-on-the-page)
or with [the requests](#the-requests) below. You see the typed messages in the terminal.

A pause asks the agent to stop, by a fixed message that the board types into the session. It has two
strengths:

- **Pause**, the gentle one, tells the agent to start nothing new, to let its agents stop at their
  next safe point, to tell you where each piece of work stands, and to wait.
- **Force pause** is a message too, and presses no key. It tells the agent not to let the work in
  hand run to its end, to have its agents wrap up now, and to leave long background commands running.

A session is paused once it has the message and its turn has ended. A gentle pause also waits until
no background task runs. A forced pause does not, and says how many still run. A session with a
dialog open in the terminal is not paused yet.

| The board says                                     | When                                                                      |
| -------------------------------------------------- | ------------------------------------------------------------------------- |
| "Pausing…"                                         | From the press until the session is paused.                               |
| "Pausing… waits for the question in the terminal"  | A question is open there.                                                 |
| "Pausing… the message was not seen to arrive"      | It could not be typed, or was typed 30 seconds ago and has not been seen. |
| "Paused"                                           | The session is paused.                                                    |
| "Paused, working again"                            | A turn runs in a paused session.                                          |
| "Paused, its Claude Code is not running"           | A session with a pause, whatever its stage, does not run.                 |
| "Resuming…"                                        | From the press of Resume until the session has the resume message.        |
| "Resuming… waits for the question in the terminal" | A question is open there.                                                 |
| "Resuming… waits for the dialog in the terminal"   | Another dialog is open there, or was and is not proven over.              |

- **A question holds the message.** Text typed while a question is open in the terminal would answer
  it, so a pause or resume message is typed once the question is closed.
- **Any dialog holds the resume message.** It waits for a question, a plan and a permission the board
  knows of, until the dialog is proven over, also when the board no longer shows it. A restart of the
  board server does not forget them.
- **What the board cannot see.** A dialog that no event of Claude Code reports can receive a typed
  message; the one that `/exit` opens while work runs in the background is an example. A dialog that
  ended while the server was down can hold the resume message until the session does something again;
  you end that wait by typing in the terminal. And the board does not see the moment a permission is
  given, so the resume message waits until the batch or the turn of that permission ends, also after
  you allowed it, and also when the board no longer shows the session as blocked. Calls run side by
  side, and an event of a second call proves nothing about the permission of the first; the state the
  board shows goes by the looser rule. A subagent that vanishes without its end, beside a background
  task that never ends, holds the message until an interrupt or a new start.
- **Pressing again.** Where the message was not seen to arrive, the same press types it again. Force
  pause turns a gentle pause that is still "Pausing…" into a forced one. Pause on a paused session
  changes nothing, and Pause while it is "Resuming…" begins a new pause.
- **What ends a pause:** the resume message, once the session has it; a prompt of your own, typed in
  the terminal or sent from the page; a [message from the reading view](items.md#a-message-from-the-reading-view),
  from the moment the board accepts it; "End session"; and Resume where no pause message was ever
  typed and no resume message is on its way. A pause pressed after the board accepted a message
  stays, and its pause message is typed first.
- **A pause whose Claude Code is gone** is resumed by [starting the session
  again](starting-sessions.md#starting-an-ended-session-again), which makes the resume message due.
- **What leaves it:** the end of the program, a restart of the board server, an answer from the board
  and `/clear`. At the end of the program and at `/clear`, a session that was "Pausing…" or
  "Resuming…" is paused from then on, and a message it was not seen to have is dropped. A session
  that goes on under a new id keeps its pause and its silence.
- **Pause all** pauses every live session that works or is blocked. Idle sessions are left alone,
  with nothing typed or recorded, and so are those that have a pause already, those that cannot be
  paused and those that are still starting. Sessions that do not run are not counted.
- **The pause target** is what the button pauses: all sessions, or only those with one [session
  tag](#the-session-tag). A pause of one session tag covers the sessions that carry it when the press
  is handled, and counts no others; a starting session has no session tag. It is one press and no
  standing state: a session that gets the session tag or starts working afterwards is not paused, and
  changing or removing a session tag ends no pause. A session that has a pause is left alone,
  whatever the pause target of the next press. Resuming stays per session.
- **Which sessions** can be paused: a live one that was launched with the launcher, takes typed
  messages and is not being ended.

A silenced session raises no notification, neither a push one nor one of an open board page, until
you end the silence. A silence does not touch a pause, and any session with a board can be silenced,
whether it runs or not.

### Pausing, resuming and silencing on the page

The controls are in the session's menu, the `⋯` button, between "Tag" and "Archive". A starting
session and a session whose board cannot be read have none. Paused sessions are in the group
"Paused" of [the sessions list](#the-sessions-list), and a paused session's header says since when.

- **"Pause" and "Force pause"** type the two messages above. Neither interrupts anything or kills
  anything: the agent reads the message when its running step ends. "Force pause" says so under it,
  and is also offered while a gentle pause is still "Pausing…".
- **"Resume"** is in the menu and, beside the state, in the header. On a live session that is pausing
  or paused it types the resume message. On a session that does not run it makes a [resumed
  start](starting-sessions.md#starting-an-ended-session-again) where the session ran, in its directory, paused or not.
- **"Resume in…"**, for a session that does not run, opens a sheet with the directory, the session
  location and, for a cage, the cage mode. It is offered where there is more than one location, or
  the one there is is a cage.
- **"Silence"** takes the session out of what calls for you until you choose "Unsilence": no
  notification, and it is left out of the numbers of the list's groups, of the back arrow and of the
  browser tab's title. Its row stays where it is, and its items and reports are listed as before,
  with their number in grey.
- **"Pause all (n)"**, at the foot of the sessions list (without its words in a narrow list, an icon
  on the closed list), asks only the sessions that work or are blocked. It asks first, "Pause 3
  working sessions?", with "Pause", "Force pause" and "Cancel", and afterwards reports how many were
  asked, which wait for a question, which did not answer, could not be saved or could not be
  reached, and how many cannot be paused or were idle and left alone. With no session to ask it is
  off, and its tooltip says "No session is working".
- **The arrow beside "Pause all"** chooses the pause target: all sessions or one session tag.
  Choosing pauses nothing, and the browser remembers the choice. With a session tag chosen, the
  button, its question and its report are about the sessions with that session tag alone. With none
  of them at work the button is off; the arrow stays usable, and the pause target does not go back to
  all sessions by itself.

Where a control cannot be used, the page says why:

| The page says                                                                                                          | What it means                                           |
| ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| "Cannot be paused from the board: not started with the launcher"                                                       | Only a session started with the launcher can be paused. |
| "Cannot be paused from the board: its terminal takes no messages"                                                      | The board cannot type into it.                          |
| "The board has no record of where this session ran. In its directory, run Claude Code with --resume and the id below." | Start it by hand; the header shows the id with "Copy".  |
| "Its directory is gone: <directory>"                                                                                   | There is nowhere to start it.                           |
| "Its conversation is no longer on this PC."                                                                            | There is nothing to go on with.                         |
| "Its Claude Code still runs, but the board has lost touch with it. End it in its terminal, then resume it here."       | The program runs, so the board starts no second one.    |
| "Its conversation can be opened only where it ran."                                                                    | The chosen session location was refused.                |

Right after the board server has started, an ended session, a paused one that does not run among
them, can say for a moment "Its conversation is no longer on this PC." and offer no "Resume", also
when the conversation is there. The server has not read the conversations yet; the page asks again
every 10 seconds and then shows what is so.

What was not tried with a real session is listed under [session locations](starting-sessions.md#session-locations), and
none of these controls was tried on a phone or tablet (see [Not tried on a
device](#not-tried-on-a-device)).

### The requests

For whoever builds on them. A session in the board's answers has these two members, each only where
there is one:

```json
"pause": {"state": "pausing", "forced": false, "words": "Pausing…", "askedAt": "2026-12-29T10:00:00.000Z"},
"silenced": {"since": "2026-12-29T10:00:00.000Z"}
```

| Member of `pause`   | What it holds                                                                                                        |
| ------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `state`             | `pausing`, `paused` or `resuming`.                                                                                   |
| `forced`            | Whether the latest press that changed the pause message was Force pause.                                             |
| `words`             | The words of the table above.                                                                                        |
| `askedAt`           | The first press of this pause.                                                                                       |
| `pausedAt`          | Once it was paused; written once.                                                                                    |
| `resumeAskedAt`     | While resuming.                                                                                                      |
| `held`              | Only `true`: the message waits for a question or another dialog in the terminal.                                     |
| `heldBy`            | Only `dialog`, beside `held`: the message waits for a dialog other than a question.                                  |
| `unseen`            | Only `true`: the message could not be typed, or was not seen to arrive within 30 seconds.                            |
| `workingAgain`      | While a paused session works: `{"since": "…"}`, with `"noticeDue": true` from two unbroken minutes, once in a pause. |
| `notRunning`        | Only `true`.                                                                                                         |
| `backgroundRunning` | The number of background tasks, commands and agents alike, that still run in a force-paused session at rest.         |

`backgroundRunning` is left out when it is 0 or not known (a session whose hooks are older than this
count), and `words` stays `Paused`; the reader adds the number.

| Request                                                              | Answer                                                                                              |
| -------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `POST /api/sessions/<sid>/pause` with `{"force": true\|false}`       | `{"pause": {…}}`, with `held` where the message waits.                                              |
| `POST /api/sessions/<sid>/resume` with no body                       | `{"pause": {"state": "resuming", …}}`, or `{"pause": null}` where no pause message was ever typed.  |
| `POST /api/pauses` with `{"force": true\|false}`, optionally `"tag"` | Pause all, as below; with `"tag": "<word>"`, only the sessions with that session tag.               |
| `POST /api/sessions/<sid>/silenced` with `{"silenced": true\|false}` | The session, as the request that archives it answers it.                                            |
| `POST /api/sessions/<sid>/tag` with `{"tag": "<word>"\|null}`        | The session, as the request that archives it answers it.                                            |
| `GET /api/session-controls`                                          | `{"sessions": {"<sid>": {"pausable": true}, "<sid2>": {"pausable": false, "why": "not_launched"}}}` |

A session with a [session tag](#the-session-tag) also has the member `tag`: `sky`, `teal`, `lime`,
`pink` or `purple`. The request that sets it takes one of these words, or `null` to take the tag
away, and nothing else in the body; anything else is refused with 400, and a session that is not
known with 404. A session key is refused (see [Security](security.md)).

`why` is `not_live`, `not_launched` or `takes_no_messages`. A session that is being ended still says
`"pausable": true`, though a press on it is refused.

For a session that is not live, the session controls also say whether a [resumed
start](starting-sessions.md#starting-an-ended-session-again) can be made of it:

| Member            | What it holds                                                                                   |
| ----------------- | ----------------------------------------------------------------------------------------------- |
| `resumable`       | `true` or `false`.                                                                              |
| `whyNotResumable` | Where it is `false`: `resuming`, `running`, `no_record`, `directory_gone` or `no_conversation`. |
| `locations`       | The session locations it can be started in; empty when the board has no record.                 |
| `location`        | Where it ran, `host` or `cage`; only with a record.                                             |
| `directory`       | Its directory; only with a record.                                                              |

`running` means that the session's program still runs although the session is not live. The session
controls answer from what the server keeps: this answer, and whether a directory is there, can be
about 10 seconds old, and right after a start of the server an ended session says `no_conversation`
until the server has read the conversations.

The body of Pause all is `{"force": true|false}`, or `{"force": true|false, "tag": "<word>"}` with
one of the words of a session tag. Anything else, `"tag": null` included, is refused with 400. With
`tag`, a session without that session tag is not asked, written or counted, and `starting` is 0.

The answer to Pause all has each session it was for in one place:

```json
{
  "asked": [{ "sid": "…", "title": "…" }],
  "held": [{ "sid": "…", "title": "…" }],
  "notReached": [
    { "sid": "…", "title": "…", "reason": "the session does not answer", "kind": "not_answering" }
  ],
  "leftAlone": { "idle": 3, "alreadyPaused": 1, "cannotBePaused": 0, "starting": 0 }
}
```

All four members and all four counts are always there, and `title` is `null` for a session without
one. The `kind` of an entry in `notReached` is `not_answering` where the session host was asked and
did not answer, or `not_saved`, with the `reason` "the pause could not be saved", where it answered
but the pause could not be written to the session's board. Nothing is typed into either, and a pause
that could not be saved does not stop those of the other sessions. A session that could first be
paused while the others were being asked is left out of the answer, and is not paused.

A pause or a resume that is refused answers `{"error": "<words>", "kind": "<kind>"}`, without `kind`
for 503:

| Status | `kind`             | `error`                                                       | When                                                                                                |
| ------ | ------------------ | ------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| 409    | `cannot_be_paused` | "cannot be paused from the board"                             | No link, a link that takes no messages, a session being ended, or, for Pause, one that is not live. |
| 409    | `not_paused`       | "the session has no pause"                                    | Resume without a pause.                                                                             |
| 409    | `not_running`      | "This session is not running. Press Resume again to start it" | Resume of a session that is not live.                                                               |
| 503    |                    | "the session does not answer"                                 | Its session host does not answer. Nothing is recorded.                                              |

Resume checks `not_paused`, `not_running` and `cannot_be_paused` in this order. A body other than the
one named is answered with 400, a session without a board with 404.
