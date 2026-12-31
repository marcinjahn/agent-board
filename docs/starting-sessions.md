# Starting a session from the page

The "New session" button opens a form that starts a session on the machine the board runs on, in a
window on its desktop or [without a window](#starting-without-a-window). The button heads the sessions list, and stands in its rail while the list is closed; in a
window narrower than 900 px it is at the foot of the list's page. The key `n` opens the form too.

With a terminal on screen the form opens over the page, beside the sessions list or its rail: nothing
moves, the terminal keeps its size, and the session gets no size change from it. In a window narrower
than 900 px it is a page of its own. A form taller than the window scrolls
inside itself, and the wheel over it never scrolls the page behind it. On a phone, choosing a place
or a session, the one on screen included, or opening a session's address, also from a notification,
hides the form and shows what was chosen; "New session" brings it back as it was left. A start that
is under way goes on meanwhile, and if it fails the form comes back with the error. Everywhere else it opens as a part of the page, above the session's
header. Its Close button closes it, and so does Escape while the form is in view and the focus is
outside the Control view (in the terminal, Escape goes to the session); a click beside it does not.
Going back in the browser or with the system's back closes it too.
Closing discards what was typed, as does reloading the page. It asks for:

- **Directory.** Type an absolute path (`~` and `~/...` stand for the home directory), pick one of
  the recent directories (the ten most recent ones a session was started in, kept in
  `recent-directories.json` in the state directory), or browse the directories on the machine. The
  directory must exist.
- **Where it runs.** `cage` (preselected) or `host`. `cage` is offered only when `claude-cage`
  ([agent-cage](https://github.com/marcinjahn/agent-cage)) is on the `PATH` of the board server
  itself; without it the page starts sessions on the host only.
- **Cage mode**, for a cage only: `auto` (preselected), `default`, `accept-edits`, `plan`,
  `dont-ask` or `bypass`, the names of agent-cage's permission modes.
- **First prompt**, optional. A blank one counts as none, and one that starts with `-` is still a
  prompt, never an option.
- **Open a terminal window**, a switch under "Where it runs". It opens on, or off with
  `AGENT_BOARD_START_WINDOW=0` (see [Settings of starting a session](#settings-of-starting-a-session)).
  Off, the session [starts without a window](#starting-without-a-window).

"Start" runs the checkout's own `agent-board launch` (see [Sessions you can leave and
rejoin](sessions.md#sessions-you-can-leave-and-rejoin)), with the switch on in a terminal window of its own.
Either way a started session is an ordinary launched session: it has a name, it is listed by `agent-board list`, it links to the
board when it registers, and notifications find it like any other. As soon as the session is up, the
page closes the form and shows its terminal (see [When the session asks something
first](#when-the-session-asks-something-first)), and once the session has registered, its Control
view. That can take a while, because a cage may need tens of seconds to start its agent, and there
is no time limit; if the session ends before it registered, the page says so. When the session's
link names another directory than the one asked for, the page tells where it runs.

While the monitors are powered off and the switch is on, the form shows a note: "the monitors are powered
off, so the session's window will get no workspace of its own; it will appear on the workspace a
monitor shows when the monitors come on" (see [While the monitors are powered
off](#while-the-monitors-are-powered-off)). It is the `startNotice` of the start information the page
asks for when the form opens (`GET /api/start`), and it is `null` otherwise. The start does not rely
on it: it looks at the monitors afresh when Start is pressed, so a note that was shown or missing a
minute earlier does not decide anything.

- **A cage outside the work roots** gets `--mount-cwd`, so the directory is mounted into the cage. A
  directory at or under a work root needs none (see `AGENT_BOARD_CAGE_WORK_ROOTS`). The home
  directory itself is never mounted: agent-cage runs that session in its own scratch directory
  (`~/tmp/cage-home`), and the page says where the session runs.
- **A host session** starts with Claude's default permission prompts: the form has no mode for it.
- **The window and the session survive restarts of the board.** The window is a child of the window
  manager, and the session host is a child of the window, never of the board service. Closing the
  window does not end the session either (see [Leaving and rejoining](sessions.md#leaving-and-rejoining)).

## Starting without a window

With "Open a terminal window" off, the form says "The session runs without a window. Use it from the
board, or join it later with `agent-board attach`." The board then runs `agent-board launch
--no-terminal` as a unit of the user manager of its own, with `systemd-run --user`, whatever
`AGENT_BOARD_WINDOW_MANAGER` says:

- Nothing opens on the desktop, and no desktop session is needed: the start works where one with a
  window is refused because none is reachable. It needs `systemd-run` on the board server's `PATH`.
- `claude` or `claude-cage` is looked up on the user manager's `PATH`, which may differ from your
  shell's. The board does not check for it before a start.
- The session goes on through a restart of the board, since it is not a child of the board service.

The page says "Starting without a window…" while it starts, and then shows its terminal as for any
start. Until the session has registered, the page also says that `agent-board attach <name>` joins it
from a terminal. Use the session from the board, join it with that command, or open a window for it
from its menu.

The menu of a live controllable session, however it was started, has the line `agent-board attach
<name>` with a "Copy" button, and "Open a window on the desktop". The latter opens a terminal window
that runs `attach`, where a start's window would open; closing it leaves the session running. It
needs what a start with a window needs, and when no window opens the menu says why and the session is
untouched. It works also with `AGENT_BOARD_START_WINDOW=0`.

The menu stays open after the press and says what it did: on which workspace of which output the
window opened, that it waits for the monitors to come on, or that a window the board opened for this
session is still open. In the last case no other window opens. Close that window, or detach in it, to
open a new one.

- Only a window opened from the menu counts. A terminal in which you ran `agent-board attach`
  yourself does not, nor does the window the session was started in.
- A window counts while its `attach` runs, so a press in the moment it closes may still say that it
  is open.
- Two boards that run from one checkout and have sessions of the same name are told apart by the
  directory of their control sockets. Where the process in a window does not show which one it uses,
  they are not.

A press that failed leaves no window behind. A terminal that comes up after the menu said that no
window opened attaches to nothing and closes itself, and the next press opens a window. A terminal
that is set to stay open after its command shows one line, "the board gave up opening this window, so
no session is attached in it", and stays until you close it. If the terminal had already attached
when something else failed, the menu says that a window opened on the desktop, that the board could
not tell where, and why.

What the menu says, that a second press opens no other window, and that a press that failed leaves
none, was tested with a stand-in for the desktop only: not tried in a real window.

The "Resume in…" sheet of an ended session has the same switch. "Resume" follows the setting.

For a script, `POST /api/start` and `POST /api/sessions/<sid>/resumed-start` take an optional boolean
`window`; without it the setting decides. `GET /api/start` has `openWindow`, the setting, and
`withoutWindow` with `available` and `reason` for a start without a window. `POST
/api/sessions/<sid>/window` with `{}` opens the window; a paired device and the owner may ask, a
session never. Its answer has `window`: `outcome` is `opened`, `waiting` (every monitor is powered
off) or `alreadyOpen`, and `says` is the sentence the menu shows. Where they are known it also has
`output`, `workspace` and `newWorkspace`, and `fallback` if the window is not on the session output.

By the manual pages only, not tried: if the launcher prints a line outside the session's own
terminal, the journal keeps it with the command line of a process of that unit, which can hold the
session's name, directory, options, start id and first prompt.

**What was and was not tried.** With a real Claude Code (2.1.358), on the host only and with no
terminal emulator, a start without a window came up and registered, answered its first prompt and a
message typed by the board, was joined later by a page's terminal and by `agent-board attach`, and
held a folder-trust question until it was answered from the page. A stand-in took the place of
`systemd-run`, so a real unit of the user manager was not tried. **No start in a cage was tried**,
and neither was a real browser, a real window or a phone: none of this was tried on a device.

In the tried session Claude Code, which only got an answer about the terminal's device attributes
while nobody was attached, used neither synchronised output nor its extended keyboard protocol, also
after a viewer joined.

## When the session asks something first

Before Claude Code runs any hook it may ask something, such as whether to trust the folder (a cage
session started with `--mount-cwd` in a new folder outside the work roots, for instance), to log in,
or to read a notice. Until that is answered no hook runs, so the session does not register and has
no tab with a board. Until it registers it is a starting session: a session host the board server
started, which still answers under its name as the one that was started, and to which no live
session is linked.

The page shows its terminal at once after Start, under the line "`<name>` has not registered yet; if
it asks something, answer it here", with the key row where the Control view has one (by touch; side
by side only while the focus is in it) and no message box. What the start has to tell about the window is not shown there, but in
the session's Inbox once it has registered (see [Where the window
opens](#where-the-window-opens)). Answer the
question there with the keyboard or the key row; click or tap the terminal first, because the page
does not move the focus into it. The board never answers for you: it sends nothing to a starting
session by itself (no Enter, no message, and no page shortcut is typed into it), it never trusts a
folder, and it does not recognise what is asked. A first prompt from the form goes to the program as
its argument, not through the terminal.

- **The tab.** Every open page shows a row for each starting session in the "Running" group of the
  sessions list, after the sessions there, with the name and "Starting" in its second line. It has no
  count. While it is being ended it says "Ending…" instead, and once its terminal may not be
  connected again, "Idle". Its address is `#starting:<name>`, which survives a reload. In a window
  narrower than 900 px the page of a starting session shows its terminal alone, with no bar of
  places, and the top bar shows a shorter form of the line above the terminal, with the whole
  line in the session menu.
- **Ending it.** "End session", then "End `<name>`?", ends it as `agent-board kill` does. If it is
  still running 20 seconds later, the control says "Could not end this session: it is still
  running".
- **It ends before it registers**, for instance because you answered No to the folder-trust question,
  which makes Claude Code exit: the page says "`<name>` ended before it registered", followed by
  "(exit status N)" when the status is known, and keeps the last screen until you leave the tab.
- **It registers**: the page opens its Control view in the same place. The focus goes into the new
  terminal only if it was in the starting session's terminal.
- **The monitors are powered off**: the session's window shows on no monitor, so the page is where
  you can see and answer the question.
- **It started without a window**: above the terminal the page also says "`agent-board attach
  <name>` joins it from a terminal".
- **The board server restarts**: it keeps starting sessions in memory only, so it forgets them,
  while the session runs on. A page that was showing it says "the board server no longer knows
  `<name>`; it may still run: agent-board list shows it, agent-board attach `<name>` joins it,
  agent-board kill `<name>` ends it". Once the question is answered, in the session's window, if it has one, or
  at a terminal that attached, the session registers by itself and gets its tab, and a page still
  showing it goes to its Control view.

A start that failed, including one that gave up waiting (see [When a session cannot be
started](#when-a-session-cannot-be-started)), is not a starting session, even when something of it
still runs.

## Where the window opens

This section and the next are about a window: a start [without one](#starting-without-a-window)
changes nothing on the desktop and has no notice.

With the `umbriel` integration, the window opens on a new last workspace of one monitor (see
`AGENT_BOARD_SESSION_OUTPUT`), and the desktop is then returned to how it was. This is what a start
does while the monitors are on; [While the monitors are powered
off](#while-the-monitors-are-powered-off) says what it does otherwise.

1. The monitor's last workspace must be empty (umbriel keeps an empty one at the end of every
   monitor); the board switches the monitor to it, unless it already shows it and has the focus.
2. The board has the window manager spawn the terminal, and waits until the session host is up and
   the window of its process is found.
3. Every monitor it changed shows the workspace it showed before, and the window that had the
   keyboard has it again.

You see the target monitor show an empty workspace, then the terminal, then what it showed before, in
well under a second plus the window manager's animations. If the target is not the monitor you are
using, that monitor's picture does not change, but it is without the keyboard for that moment.
Anything you type during it goes into the new session. Someone starting a session from a phone sees
nothing of it. The board only switches workspaces and focuses the window that had the focus: it
never moves, resizes or closes a window.

If the window turns out to be on another workspace than the new one, the session runs, the page shows
its terminal all the same, and a notice names the workspace and the monitor. The window is left where
it is.

A notice of a start is a quiet line in the session's own Inbox, below the open items, with a
"Dismiss" button. It is there once the session has registered, and dismissing it removes it on every
device. The board server keeps it in memory only, so a restart of the server loses it.

With the `plain` integration the terminal is started with `systemd-run --user`, and the desktop puts
the window wherever it wants: the board changes nothing on the desktop and reports no placement. Use
it on any desktop but umbriel's.

The unit that `systemd-run` makes has a fixed description, and no word of the start is in it. By the
manual pages only, not tried: if the terminal, its shell or something they start outside the
terminal's own screen prints a line, the journal keeps it with the command line of a process of that
unit, which can hold the session's name, directory, options, start id and first prompt.

## While the monitors are powered off

A monitor that umbriel lists as enabled but not powered (`umbriel outputs --json` says `"powered":
false`) is powered off, as after the desktop went idle. When some monitor is enabled and none of the
enabled monitors is powered, umbriel refuses every request to show a workspace, so the placement above
cannot work. The board notes which window has the keyboard, has the window manager spawn the terminal,
waits for the session's window, and then gives the keyboard back to that window, if there was one and
it still exists. It sends no workspace request and no power request. Nothing lights up: the monitors
stay off, and waking them is not something the board does.

The keyboard is given back because umbriel gives the focus to the new window although no monitor
shows it, so without this your next keys would go into the session. It has limits:

- Between the spawn and the end of the wait, what you type can go into the new session, as in an
  ordinary start.
- If umbriel refuses the focus request, the start still succeeds, and the board's log says so.
- If no window had the keyboard, nothing is given back.
- If the start gives up before the window has appeared and the window opens later, the board does not
  act on it, so it may take the keyboard.

The window the terminal opens has no workspace of its own. When the monitors come on it appears on the
workspace a monitor shows then, next to whatever is there; several such starts leave several such
windows. The session runs from the start, and the page shows its terminal at once, which is then the
only place to see and answer a question it asks (see [When the session asks something
first](#when-the-session-asks-something-first)). Once it has registered, its Inbox has this
notice:

> This session's window has no workspace of its own, because the monitors are powered off; it will
> appear on the workspace a monitor shows when the monitors come on

The board never moves the window afterwards, neither when the monitors come on nor later. If umbriel
did put the window on a workspace after all, the notice is the one of a window on another workspace
(see [Where the window opens](#where-the-window-opens)).

This is how umbriel 1.1.0 behaved in a recorded check on one host with both monitors powered
off by idle: every request to show a workspace was refused; the spawn request was accepted, and within
a moment the window was listed with its process id and on no workspace and no monitor; when the
monitors came on, the window landed on the workspace the session output was showing.

A second check, with umbriel 1.1.0, looked at the keyboard. It used small terminals that
record the keys they get, one of which had the focus when the monitors were powered off, and a virtual
keyboard pressed the keys; a real key may behave differently. The check sent the requests itself, not
through a start of the board. In each of two runs one key was pressed in the dark and another after the
monitors had come on:

- With the spawn request alone, the new window had the focus in the dark, and both keys went into it.
- With the focus then given back (the request was accepted about 50 ms after the new window was
  listed), both keys went to the window that had the focus before. No monitor came on or changed
  within 2 seconds of the request, and the new window, on no workspace in the dark, landed on the
  workspace the monitor showed after the wake.

Not seen were a lock screen, several waiting windows, and what a start does with one monitor off and
one on. In that case the start is an ordinary one: it uses a monitor that is powered, and an
`AGENT_BOARD_SESSION_OUTPUT` that names the monitor that is off falls back to a powered one (see
[Settings of starting a session](#settings-of-starting-a-session)).

## When a session cannot be started

The start fails with a message that says why. What a failed start leaves behind depends on how far
it got.

Nothing is left running when:

- the request is wrong: no directory at the path, a path that is not absolute, a location that is not
  `cage` or `host`, or a mode that is unknown or given for a host session;
- the board server does not know where its launcher is, or cannot use its control-socket directory,
  or every session name for the directory is taken;
- no desktop session is reachable: `systemctl` is not on the board server's `PATH`, the user manager
  does not answer, or its environment has neither `WAYLAND_DISPLAY` nor `DISPLAY` (this and the
  reasons below about the desktop, the window manager and the terminal are those of a start with a
  window);
- for a start without a window, `systemd-run` is not on the board server's `PATH` or cannot start the
  unit: "the session could not be started: <detail>";
- the window manager does not answer, cannot be reached or refuses a request (see below), or
  `umbriel` is not on the desktop's `PATH` (or `systemd-run` not on the board server's, for `plain`);
- the terminal's program is not on the desktop's `PATH`;
- the window manager reports no monitor that has the focus, the monitor has no empty workspace at its
  end, or it did not move the focus to the new workspace;
- the terminal could not be started.

A failed request to the window manager is worded by what kind of failure it was:

- "the window manager does not answer: <detail>" only when nothing answered: `umbriel` could not be
  run, did not finish in time, or printed something that is not readable, such as "umbriel's outputs
  are not a list". The detail is the umbriel client's own message.
- "the window manager cannot be reached: <words>" when there is no window manager to ask. The words
  are umbriel's own, such as "error: cannot find umbriel socket (is the compositor running?)", or the
  board's reason, found before any request was sent: "UMBRIEL_SOCKET is not set in the user manager's
  environment" and "umbriel is not on the desktop's PATH".
- "the window manager refused `<request>`: <words>" when umbriel was reached and answered with an
  error. The request is the command line as the `umbriel` client was run, and the words are umbriel's
  own message, or its exit status ("exit status: 1") when it gave none.

When the request that failed is the one that starts the terminal, the message says that first, with
the kind after it: "the terminal could not be started: the window manager refused `<request>`:
<words>", and likewise for the other two. A terminal that `systemd-run` could not start, for the
`plain` integration, is "the terminal could not be started: <detail>", as before. The start
information (`GET /api/start`) asks the window manager too: when that fails, it says `available:
false` with the message of the failure as its `reason`, which the page shows above the form, whose
Start button is then disabled while "Open a terminal window" is on.

No session is left either when the launcher failed, or the session ended at once (within 2 seconds
of coming up); the message then shows what it printed. The terminal window closes together with the
launcher, as `alacritty -e` does when its program ends; a terminal setting that keeps the window
open keeps it.

Something may be left running when the start gave up waiting. The board does not end what it
started, so the message "the session's window did not appear within 15 seconds" or "the session's
control socket did not appear within 15 seconds" does not mean that nothing runs:

- a terminal window may be open on the desktop, because it opened late, or because its program is
  not running the launcher;
- if the session came up but the board could not match its window to it (a window that publishes no
  process id, for instance), the session runs and registers on the board later like any other;
- after a start without a window, the unit may still be running the launcher.

Such a start is not a starting session: the page shows no terminal for it. To clean up after such a
timeout, run `agent-board list`: a session that runs shows there under the name the start used,
which comes from the directory. End it with `agent-board kill <name>`; closing its window does not
end it. Close a stray terminal window by hand.

When a start fails after the desktop was touched, the desktop is returned to how it was, in every
case above: the workspaces shown, and the window that had the keyboard. Only one session is started
at a time; the board keeps answering meanwhile. A failed start is written to the server's log (see
[The board service](updating.md#the-board-service)).

## Starting an ended session again

A **resumed start** starts a session that does not run any more, on the same conversation. The board
starts the launcher with `--resume` and the session's id in the session's directory, with or without
a window as for any start. The page has ["Resume" and "Resume in…"](control-view.md#pausing-resuming-and-silencing-on-the-page)
for it.

`POST /api/sessions/<sid>/resumed-start` with `{}` starts the session where it ran. The body can name
a session location (`"location": "host"` or `"cage"`) and, for a cage, a `mode`, as a new start
does; a cage without one gets `auto`. It can also name `window`, a boolean, as a new start can, and
nothing else: no directory, prompt or arguments.
The directory is always the board's own record of the session. The answer is that of a start from
the page: `{"name": "<name>"}`, with a `warning` where the window needs one.

When the session has registered, it is on its old row. A silence stays, and a paused session is sent
the resume message. Where Claude Code gives the session a new id, the old row moves to it, unless the
new id's own board already holds something.

While the resumed start is under way, the session in the board's answers has
`"resuming": {"name": "<name>", "words": "Resuming…"}`, where `name` can be `null`. After one that
failed it has `"resumeFailed": {"reason": "<reason>", "words": "Could not be resumed: <reason>"}`,
until a new resumed start or `POST /api/sessions/<sid>/ending`. A live session has neither. On a
paused session these words are also `pause.words`. The server keeps both in memory only, so a restart
forgets them: a resumed start under way then ends like a start by hand, and no resume message is
typed.

A failed resumed start shows one of these reasons:

| Reason                                              | When                                                              |
| --------------------------------------------------- | ----------------------------------------------------------------- |
| "the launcher failed: …"                            | The launcher could not start the session.                         |
| "the session ended at once with exit status N"      | The program ended while the start waited for it.                  |
| "it ended before it registered, with exit status N" | The program ended later, before the session registered.           |
| "it ended before it registered"                     | The same, where the session host reports nothing about the end.   |
| "it did not register"                               | The board waited 2 minutes and saw no registration of this start. |
| "the board server did not finish the start"         | The start was given up inside the server.                         |

Where the program's last line is known, the reason goes on with `; its last line was "<line>"`. The
board shows how the program ended and names no cause, since it does not know one. The line is in no
log. The session host reports the exit status and the line only for a program that ended by itself
and whose terminal no page had joined.

A resumed start that is refused answers 409 `{"error": "<words>", "kind": "<kind>"}`. The first of
these that holds is the answer:

| `kind`            | `error`                                            |
| ----------------- | -------------------------------------------------- |
| `running`         | "this session is running"                          |
| `resuming`        | "this session is being resumed already"            |
| `no_record`       | "the board has no record of where it ran"          |
| `other_location`  | "its conversation can be opened only where it ran" |
| `directory_gone`  | "its directory is no longer there"                 |
| `no_conversation` | "its conversation is no longer on this PC"         |

A session without a board is answered with 404. A body that is not valid is answered with 400, before
`other_location` is looked at. A start that fails answers as a failed start from the page does, with 503.

### Session locations

A session that ran on the host can be started again on the host or, where `claude-cage` is
installed, in a cage. One that ran in a cage can be started in a cage only; it is not offered the host, also when it came from the host. A session
that ran in the home directory itself is offered the host alone, since a cage has a scratch directory
in its place and would not find the conversation. The home is compared as it is configured, so a
home reached through a symlink may still be offered a cage.

No start in a cage was tried with a real session, neither one of a session that ran on the host nor
one of a session that ran in a cage. If a start in a cage does not find the conversation for another
reason, the start fails, the board shows how the program ended and its last line, where the session
host reports them, and the session can be started on the host again.

Also not tried with a real session: a conversation that is gone, and a forced pause while an agent
runs in the foreground.

## Settings of starting a session

They go into the environment file `~/.config/agent-board/agent-board.env`; then run `systemctl
--user restart agent-board.service`. An empty value counts as unset.

| Setting                       | Default                                                              | Meaning                                                                                                                                                                                                                                                                                                                                                                         |
| ----------------------------- | -------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `AGENT_BOARD_TERMINAL`        | `alacritty -e`                                                       | The terminal command: the launcher's words are appended to it, each quoted for the shell. Its first word is the terminal's program, which must be on the desktop's `PATH`.                                                                                                                                                                                                      |
| `AGENT_BOARD_WINDOW_MANAGER`  | unset: `umbriel` when the desktop has `UMBRIEL_SOCKET`, else `plain` | `umbriel` or `plain`. Any other value stops the board server from starting.                                                                                                                                                                                                                                                                                                     |
| `AGENT_BOARD_SESSION_OUTPUT`  | unset: the monitor that has the focus                                | The monitor the window opens on, by its connector name, such as `DP-3`, or by its identity, the `config_name` of `umbriel outputs --json`, either without regard to case. When no connected, enabled monitor matches at the moment of a start, or the one that matches is powered off, a powered monitor is used (the focused one, among the powered ones) and the start warns. |
| `AGENT_BOARD_CAGE_WORK_ROOTS` | `~/code`                                                             | The directories a cage reaches without `--mount-cwd`, separated by commas or whitespace. Every entry is absolute or starts with `~`.                                                                                                                                                                                                                                            |
| `AGENT_BOARD_START_WINDOW`    | on                                                                   | A switch: `1`, `true` or `yes` on, `0`, `false` or `no` off. Whether a start from the page opens a terminal window when its request does not say. Any other value stops the board server from starting.                                                                                                                                                                         |

The work roots also matter for [images](images.md): with a state directory outside `~/.claude`, a cage
session can take them only when that directory is under a work root.

To have sessions start without a window unless the form's switch says otherwise, add
`AGENT_BOARD_START_WINDOW=0` to the environment file and restart the service.

To choose the monitor, add `AGENT_BOARD_SESSION_OUTPUT=DP-3`, with the monitor's connector name
from `umbriel outputs`, to the environment file and restart the service. The monitor's identity
works too, and survives a replug that gives the monitor another connector name: it is the
`config_name` that `umbriel outputs --json` reports for it (make, model and serial), such as
`AGENT_BOARD_SESSION_OUTPUT=XY Electronics XY BRIGHTVUE 000000000000`, written without quotes.
Either is matched without regard to case, and an identity wins over another monitor's connector
name. The setting is checked at every start, so a monitor that is unplugged does not stop starts:
the focused monitor is used, and the session's [notice](#where-the-window-opens) says "This session's
window opened on <monitor used>, because the session output <monitor> is not connected". A monitor
that is connected but powered off, while another one is powered, is handled the same way, and the
notice ends "is powered off". The monitor used is followed by its identity in parentheses when it has
one. When every monitor is powered off, the session output plays no
part (see [While the monitors are powered
off](#while-the-monitors-are-powered-off)).

The board reads the user manager's environment (`systemctl --user show-environment`) at every
start with a window, never its own, because the board service has no display variables of its own. `WAYLAND_DISPLAY`
or `DISPLAY` there means a desktop session is reachable.
`UMBRIEL_SOCKET`, `umbriel`, the terminal's program and everything the window manager runs are looked
up on that environment's `PATH`; `systemctl` and `systemd-run` are found on the board server's own.
Every start is also recorded in the event log (see [Security](security.md)).
