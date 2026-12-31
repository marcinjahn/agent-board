# Internals

How the parts of the board work inside, for whoever changes the code.

The page is described in [internals/page.md](internals/page.md), the checks, the lints and the tests
in [internals/tests.md](internals/tests.md). Everything else is here.

## In general

A session started with `agent-board launch` is told how to use the board by the start note; a
plain `claude` gets nothing. No test runs real `claude`.

The board was called `session-board` before. Which old variable, directory, file or unit stands for
a new one is decided in `board_core::forwarding` alone: no other code may look for an old directory
by itself, and `install`'s carry over takes the old name from there.

## The start note

A launched session gets the start note from the `start-note` entry of the hook set (`hook_set.rs`).
Claude Code waits for it, with a timeout, as for the `event` entries of a session's start and end,
and unlike theirs its standard output is kept. The note's text is the `NOTE` constant of
`commands/start_note.rs`, and nowhere else. The hook also appends to the file Claude Code names in
`CLAUDE_ENV_FILE` (`bash_environment.rs`): the checkout's `bin` at the end of `PATH`, and the
board's variables that reach only the hook's own command line in a cage. Other hooks write that file
too, so it is only ever appended to. A headless run (`claude -p`) gets no note, told by the
undocumented `CLAUDE_CODE_ENTRYPOINT=sdk-cli`: if a later Claude Code drops or renames it, a
headless run that is a launcher's own program gets the note until `start_note.rs` is updated;
nothing breaks.

## The current session

The commands on the board of a session (`item`, `show`, `done`, `finished`, `initiative` and every
verb of `deployment`) act on the session they run in, read from `CLAUDE_CODE_SESSION_ID`, or on the
one `--session <SID>` names (`commands/current_session.rs`). There is no lookup at the server and no
walk of processes.

## Session events

A launched session reports what it is doing through the hook set, hooks the launcher gives it in the
program's one `--settings`. There is one hook set and no setting for it: a launch that cannot give it
fails before the session host starts anything (`LaunchFailure` in `commands/session_host.rs`), with
a sentence that names the reason and what to change.

`event`, and the lifeline every launched session's own writes start, act only for the launcher's own
program. The session host's trampoline gives that program its process id as
`CLAUDE_AGENT_BOARD_PROGRAM_PID` (`board_session_host::pty`), and `liveness::own_session_pid`
compares it with the session's process id on the host, which leaves out nested runs. The `CLAUDE_`
prefix is what lets agent-cage pass it into a cage, so do not rename it to another prefix.

- `board-core`: `session_event.rs` is the event as posted, which only ever gains fields, with the
  limits of its texts (`Line`, `Passage`); `dialog.rs` the questions and answers of a question
  dialog; `derived_state.rs` the rules that turn a session's events into the derived state, "now",
  the excerpt and the open dialogs; `mirrored_item.rs` the item that stands for a dialog and how it
  ends; `pull_request.rs` the address of a pull request, `automatic_pr.rs` the `pr` items the
  server makes from events, `delivery_mark.rs` the mark a submitted prompt is searched for, and
  `typed_delivery.rs` the rules of typing the user's input into the session as a message, all without
  I/O.
- `board-cli`: `hook_set.rs` (the entries, all added in `HookSet::new`; its `PostToolBatch` entry is
  there because no other event reports a plan refused with feedback or a subagent's denied prompt),
  `claude_settings.rs` (merging with the user's `--settings`), `env_file.rs` (the board's
  environment file), `pr_commands.rs` (the setting `AGENT_BOARD_PR_COMMANDS`),
  `commands/session_host/program.rs` (what `launch` gives the program), `hook_event.rs` (reducing a
  hook's input; a refusal in a batch is known by the start of Claude Code's own text, and one worded
  otherwise ends its item as `Closed`), `pull_request_call.rs` (the pull request taken from a `Bash`
  call) and `commands/event.rs` (the `event` hook, which prints nothing, never starts the server and
  always exits successfully; it sends the registration report of `registration.rs` before a
  session's start, or after an event when a registration was missed (see "A missed registration"
  below), and ends the lifeline at a session's end; the `start-note` entry is described in "The
  start note").
- `board-session-host`: `ProgramSetup` in `host.rs` carries the arguments to the program, and
  whether the session takes `Deliver` messages. Of a session started by a
  [resumed start](#resumed-start), the session host also tells that start's id, in the member
  `resumed_start` of what it says of itself (`protocol.rs`). It is left out for any other session.
- `board-session-host`, shells: a session is of the kind `claude` or `shell` (`SessionKind`; a
  session host that says none is a `claude`). Nothing that only a Claude session is takes a shell for
  one: `board-server/src/session_hosts.rs` links no session to the nearest program when that is a
  shell, and never goes on to an outer one. The hidden `launch-shell` starts a shell's session host
  without a launching terminal, at 100x30; nothing starts one yet. The session host answers a primary
  device attributes query (DA1) of a shell itself while no viewer is the one to answer. A snapshot of
  a shell carries up to 2,000 rows above the screen, in at most 500,000 bytes unless the screen alone
  takes more (`snapshot.rs`). `host/shell.rs` looks every minute whether the shell is in use (a
  viewer, a foreground job or any other process of its terminal session; what cannot be told counts
  as in use) and ends one unused for 12 hours with SIGHUP, then SIGKILL after 10 seconds. It keeps
  `<name>.record` (`shell_record.rs`): who attached and left and how the shell ended, never anything
  typed, shown or titled. Tests start a shell with `launch_stand_in` of
  `crates/board-cli/tests/it/launch_shell.rs`, which runs `launch-shell` on a stand-in program with no
  terminal.
- `board-session-host`, a Claude session without a launching terminal (`launch --no-terminal`): it
  starts at 100x30 until a viewer takes the size, and nothing of the launcher's standard input or
  output is touched, so there is no terminal guard. Its program gets `TERM=xterm-256color` and
  `COLORTERM=truecolor`, in place of what was inherited: a unit of the user manager has no terminal
  to inherit them from. The session host answers DA1 (`ESC [ c`, `ESC [ 0 c`) with `ESC [ ? 1 ; 2 c`
  while no viewer at all is attached, and leaves it to the viewers from then on until none is. A
  session with a launching terminal is never answered for, also after its viewers left. In a trial
  with Claude Code 2.1.358 this was the one answer it needed; it then used neither synchronised
  output nor its extended keyboard protocol, also after a viewer joined.
- `board-server`: `handlers/events.rs` takes an event, `activity.rs` keeps each session's
  activity in memory, `report_wishes.rs` keeps which sessions may be asked for a registration
  report, `program_checks.rs` keeps the session hosts' last answers on whether a session's program
  runs (see [Resumed start](#resumed-start)), `handlers/board.rs` puts `mirroredItems` and `excerpt` into the payload (not
  into the session route, so not into `agent-board show`), `github.rs` runs `gh`,
  `pull_request_refresh.rs` is the background task that keeps `prState` and `checks` of open `pr`
  items current, and `deploy_follow.rs` [follows the deploys on GitHub](#following-the-deploys-on-github).
- `board-server`, typed delivery: `typed_delivery.rs` types what is due into the sessions, one run per
  session, whatever the session is doing. `prompt_turns.rs` lets either one delivery or the pages
  that hold the prompt write to a session, so everything new that types a message takes a turn there
  before it connects.

`finishedAt` and `finishedNote` on a session are what `agent-board finished` says, kept until an
event moves the start of the main turn (`derived_state::begins_turn`); a session write cannot set
them. `finished` means that the session's own part is done: items for the user can still be open.

The facts of dialogs and ended turns are read in one place on each side: `SessionActivity::shown_at`
in the server, `MirroredItems` and `SessionState.shown` on the page.

A board file keeps the derived state (`derivedState`) and, in its `openDialogs`, every open dialog,
so that a restart of the server does not forget one (`derived_state/stored.rs`):

- A dialog seen to open is no longer shown at the first sign of its thread going on. It is also kept
  until it is proven over, which is a stricter rule (`derived_state/opening.rs`). The list has both,
  and `only` marks one that is only shown (`shown`) or only not proven over (`standing`).
- An entry holds the thread, the kind, when it opened and what matches its end: the call of a
  question or a plan, the tool of a permission. It holds no text of the dialog. The list is left out
  when the state alone tells all of it, and it is in no answer.
- A restored dialog stays shown until it is proven over. Two proofs close it that do not close one
  seen to open: a batch of its thread that names any call, and, for a subagent's dialog, the main
  thread stopping with nothing running in the background.
- A board file without the list, of a blocked session, has one dialog of no known thread.

Only reduced events leave the session: the module doc of `hook_event.rs` lists all that is taken of a
hook's input. Of each tool call that includes the jj workspaces it names, the path of a file it edits
or writes, and a command's text as one line of at most 500 characters; it includes no content of a
file, no text of a plan, and of a command's output only the address of a pull request and the mark
that a jj workspace was entered. Of a turn that stopped on an error of the API it takes only the
error's fixed name (`ErrorKind` in `board-core`, which also has the words of each kind), never
`error_details` or a message; the derived state keeps it as `errorKind`. The session's timeline file in the private directory holds each
call's tool, description, times and marks, a line for each agent with the jj workspaces it used and
the agent that launched it, and with them the paths and the command text, which are shown on a
task's sheet; neither the paths nor the command text is in a log or a notification. With
`AGENT_BOARD_TASK_ACTIVITY=off` the hook sends the same, the server drops the paths and the command
text on arrival, and no timeline file is kept. Beyond the timeline file, only the address of a pull
request is stored in a board file and no text is logged; the server holds the rest in memory at most.

A task's and a phase's changes are not events: when a page asks, the server reads them from the
task's workspace or the phase's repository with read-only `git` and never `jj`, keeps and logs none
of it beyond a copy of the workspace's index in the private directory that it removes after the
read, and never shows the content of a file on the deny list; with `AGENT_BOARD_TASK_ACTIVITY=off`
it reads none.

A missed registration is one whose registration report did not reach the server or was not answered
in time. The session's next event mends it:

- The reply to an event has a member `reportWanted`, left out when it is false. With `true` the
  server asks the hook for a repeated report (`asks_for_report` in `handlers/events.rs`).
- Asked is a session that has a link but is not live, through an event of its own thread, also when
  the event is dropped because it comes from another session host than the linked one. Not asked is a
  session of which the server cannot tell whether it is live, an id whose link has moved to another,
  and a session at its `SessionEnd` or after one that was taken, until it starts again or a report
  links it. A session without a link needs no asking: the result `no_link` has the hook send an
  ordinary report.
- A session is asked at most once in 10 seconds under each session host its events come from. This is
  kept in memory only, so a restart of the server forgets it.
- The hook sends the report after the event it posted, and posts the event once more when the report
  was taken and the event had not been. A session's start does this only when the report before it was
  not answered; a refusal is an answer. Everything the hook does at a start is over 9 seconds after it
  began, since Claude Code gives up on it after 10.
- After a report that starts a lifeline the hook waits up to a second for the lifeline to be held.
  Until it is, the server takes the session for one that is not live.
- A repeated report carries `again: true`. It takes no link from another session's board: when the
  same program is linked to one, the outcome is `superseded` and nothing changes. The former id of
  the resumed start the session registers through does not count as another session. In all else it
  is handled as any other report.

Lock order: the locks of the activities (`activity.rs`) and of the report wishes
(`report_wishes.rs`) are never held across an await and never take the board-write lock, so they may
be taken while the board-write lock is held, never the other way round.

Task activity: its rules stand in board-core's `task_activity.rs` and `task_activity/`, and
board-server holds it in `task_activities.rs`, under a lock of its own that is never held across an
await and never takes the board-write lock. An event that tells only of task activity
(`tells_only_of_task_activity`) does not reach a session's derived state or the event log. The routes
`GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/timeline` and `.../phases/<n>/agents`
answer with a task's timeline and a phase's agents. The plan's sentences read its summary: what each
task's agents do, and when the agents of each phase were at work, from which a phase's row says that
nothing has worked on it.

Task and phase changes: the plan's fields they are found with are read in board-core's `initiative`,
their rules are in board-core's `task_changes.rs` and `task_changes/`, board-server's
`repository_reads/` reads the repository and `task_changes/` makes the answers. The routes are
`GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/changes` and `.../phases/<n>/changes`,
each with a `/file` below it, in `handlers/task_changes.rs`; `docs/initiative-plan.md` describes the
answers.

The pull request refresh holds the board-write lock to list the pull requests and to write each
answer, never while `gh` runs or across a spawn, so it looks each item up again before writing.

A session a test launches is given the whole hook set, as every session is. The `claude` and
`claude-cage` that `Sandbox::stand_in` writes (`crates/board-cli/tests/it/pty/mod.rs`) take the
launcher's own arguments before the test's script sees the rest, and end with 97 when they were given
none. A test of what the launcher gives uses `stand_in_as_given`, and `LaunchedArguments` to take
them apart.

## Typed delivery

The rules are in `board-core/src/typed_delivery.rs`. Keep them:

- Typing is the only way an input reaches a session, and only the server does it: at once when a
  request makes an input due or a [resumed start](#resumed-start) has its session live, and in the
  sweep for what becomes due without either.
- A send is recorded before its first byte is written and is never retried, except when the user
  asks to send again.
- A write to an item confirms its input only when the item no longer holds that input. While it does,
  only the message's mark or the user settles it.
- An item set `open` again after its input was sent or confirmed holds no input, so a new tick or
  answer is a new input with its own message.
- The lines of the [deploy queue](#deploy-queue) are typed into the accepted hub by the same rules,
  but they are not inputs of a board: the queue records how far each got, and a line's mark confirms
  that line and leaves its queue entry as it is. A line holds fixed words, the parsed address of the
  pull request and the entry's id, never its deploy note or other text of the entry. The lines are
  typed last: after the session's pause message, its inputs and its messages from the message box.
- The [lines about what was read and the answers to waiting sessions](#deploy-lines-and-waits) are
  typed by the same rules and are no inputs of a board either.
- A dialog or an ended turn neither starts a delivery nor holds one up, except that a pause message
  waits while a question is open and a resume message while any dialog is (see
  [Pause and silence](#pause-and-silence)). A submitted prompt with marks changes the derived state
  as any other prompt does.
- Nothing about the session or its terminal is checked before typing, except for that wait of a pause
  or resume message, which also needs a running program that takes messages. Only the board's own
  writes are ordered (`prompt_turns.rs`): an answer given while the page puts an image into the
  prompt is typed after that image's message. For that, `terminal/release.rs` lets a page's release count only once
  the session host has answered `ConfirmHandled` with `Handled`.
- Input the relay accepted is still typed after its page went, and the page's hold on the prompt
  lasts until then. So is input the page had already sent when a write to it failed, within
  `UNREAD_LIMIT` (1 s) and the outbox limits. The relay (`terminal/relay.rs`) writes what waits,
  closes only its writing half and reads on until the session host closes the connection. Never
  close both halves at once: a session host that cannot write to a viewer removes it and drops the
  input it has not handled yet.
- That wait ends at `FINISH_LIMIT` at the latest, and after `STALL_LIMIT` (10 s) without progress. A
  stop of the server or a revocation cuts it to `HOST_CLOSE_TIMEOUT` (1 s), so every wait there has
  to watch `closing`. Progress shows in the writes and in the replies to progress marks, a
  `ConfirmHandled` after every `MARK_INTERVAL` inputs and messages; `release.rs` tells their replies
  from those to a release. A session host that does not confirm shows none after the last write.
- The time a session host takes follows the number of inputs more than their size, so the relay
  stops reading a page above `OUTBOX_LIMIT_COUNT` (512) waiting inputs and messages as well as above
  `OUTBOX_LIMIT_BYTES` (1 MiB).
- `finishing.rs` knows which page connections are finishing. A newer connection to the same session
  host writes nothing until the older ones are done, for `FINISH_LIMIT` at most, and takes its turn
  at the prompt only after that wait, because the older one may need it. That wait is no stall;
  waiting for the prompt behind a delivery is one. Input a returning page sends before the old one
  is noticed as gone (`PAGE_SILENCE_LIMIT`, 6 s) can be typed first.
- A page that falls behind has its session joined again. The old connection is left in the same way,
  and what was not written to it goes to the new one after it. Where the old one does not finish,
  what waits is dropped, since nothing may overtake what the session host may still handle. Input
  during the first join, or after a lost connection, is dropped as well.
- What is given up is logged with counts only, never with typed text. A stop of the server logs
  nothing.
- One arbiter per session decides about the size of its terminal for all its pages
  (`terminal/size_arbiter.rs`, the rule alone, with no clock or connection of its own). A page says
  what it wants with `wantSize`; every page is told who has the size, what it is and what its own
  latest request came to with `sizeFact`. `terminal/sizes.rs` is the register of the arbiters: the
  relays of one session's pages share one, which goes with the last of them. What the arbiter says
  is done under its lock, so no page is told an older fact after a newer one.
- The arbiter sends each session host connection one size request at a time, followed by a
  `ConfirmHandled`. The replies do not say what they answer, so `Confirmations` in `release.rs`
  counts those of size requests, prompt releases and progress marks together, in the order they
  were sent. Never send a `ConfirmHandled` past it.
- A session host is believed to confirm when it is a shell's, or once a confirmation was read on
  that connection; the first size request goes behind a probe for that. A request to such a host is
  waited for without a time limit. With any other the arbiter goes by the frames that come back, for
  `SIZE_ANSWER_LIMIT` (3 s) at most. At that limit the page is told in either case: `notYet`, unless
  the request was written and what it asks for is so.
- The relay's writer tells the arbiter once a size request is written to the session host
  (`written`). What is read before comes from something else, so until then nothing ends the request,
  and the page is told neither that it is `applied` nor that it is `refused`, at the limit either.
- The arbiter asks a session host only to give a page the size. A `wantSize` that gives the size up,
  sent by a page loaded before the board's update, is only answered.
- `fit` and `release` are the size messages of pages loaded before `wantSize` existed. They pass the
  arbiter by, and are ignored on a connection that has sent `wantSize`. The `release` reaches the
  session host, which leaves nobody owning the size and the size as it is.
- Tests type only into stand-ins they started.

A message of the user (`POST /api/sessions/<sid>/messages`) is typed delivery without an item:

- The queue (`board-server/src/session_messages.rs`) is in memory only: no message text goes to disk
  or into the event log. It holds 20 a session, and no more may wait to be typed. A message is marked
  sent, and its text dropped, before its first byte is written.
- Order: a due pause or resume message goes first, unless it is held. While a message waits, a due
  input goes before it only if its reference is not later than the board's `seq` when the message
  was accepted, so inputs and messages are typed as the user gave them. An open dialog holds no
  message.
- The mark is that of an input with the message's id, `m` and a random word, in the number's place.
  Random, so that nobody can guess it and no other text holds it; it begins with a letter, so it
  never equals an input's mark.
- A prompt with the mark confirms the message in memory and records `confirmed`, with no write of the
  board. A late mark turns a failed or unconfirmed message into a delivered one.

## Pause and silence

A session's `pause` and `silenced` are members of the session in its board file, written only where
there is one; a session without them is answered as before. The rules are in
`board-core/src/pause.rs` and `board-core/src/paused_and_silenced.rs`:

- The gentle, the forced and the resume message are constants. A route takes only whether to force.
  A forced pause sends another text than a gentle one, and no key. It counts as paused when its turn
  has ended, also while background tasks still run; a gentle one waits for those too.
- A pause ends with the confirmed resume message, a prompt of the user's own, "End session", or
  Resume when no pause message was ever typed and no resume message is on its way. The end of the
  program, a restart of the server, a board answer and `/clear` leave it. When a session's id
  changes, both records move to the new board, and so does the [session tag](#session-tag).
- A pause message is held while a question is shown as open: text typed there would become its
  answer. A resume message is held while any dialog the board knows of is not proven over, a
  question, a plan or a permission, also when the board no longer shows it. Either is dropped when
  the pause or the program ends, or at `/clear`.
- `paused_and_silenced.rs` says what a pause or a silence changes for a reader: the group, the words,
  whether the count is in a total, whether a notice is due. It works out no ordinary group or count.
  The page has the same rule in `web/src/rules/paused-and-silenced.ts`, and the cases in
  `web/tests/fixtures/paused-and-silenced.json` hold both together: change one side with the other and
  the cases.
- The server sends no notice for a silenced session, and cleanup keeps a session with a pause.

## Session tag

A session's `tag` is a member of the session in its board file, one of the words of
`board-core/src/session_tag.rs` with the 256-colour entry a terminal shows it in, and absent for
none. The words are also in `web/tests/fixtures/session-tags.json`. A stored word the code does not
know counts as none and is left where it is: it does not move to a new id, and a new board that holds
one takes the old board's tag in its place. `POST /api/sessions/<sid>/tag` is the only way a user
changes it.

Cleanup needs no decision of its own: the tag goes with the board. A tag keeps no board, and a board
with one is not bare.

**The message.** The server tells a session host the tag with `SessionTag` (type 24), `{"tag": word}`
or `{}` for none, where an unknown word is none. The host accepts it only on a server's connection
that has not joined, sends no reply and keeps the tag in memory only. A host that does not know the
message never draws a line.

**The sender** (`board-server/src/tag_edge.rs`) tells a host the tag the board holds at the time of
sending, when the route changed it, when a registration linked the session, and at the server's start
for the live, linked sessions that have a tag. It runs once per session at a time (`session_runs.rs`,
shared with typed delivery) and waits for the host to close one connection before it opens the next,
as two that are open at once have no certain order. A host that cannot be told is no failure and is
not logged. With `AGENT_BOARD_TAG_EDGE` off the sender says none. An untagged session is not told at
the server's start, so if its tag was removed and that send failed, the old line stays until the next
change of the tag or the next registration.

**The step** (`board-session-host/src/tag_edge.rs`) stands between the session's output and one
desktop viewer, the launching terminal or an attached one, never a browser viewer. `TagEdge` holds
the terminal's last row, the held row: the session counts that viewer as one row smaller, the scroll
region ends above the row, moves, line feeds and wraps stay above it, the line is erased before an
erase of the whole screen, and it is drawn again after whatever can wipe it. It keeps its own account
of the program's cursor, modes and attributes rather than use the terminal's saved cursor. A terminal
of fewer than four rows gets the output as it is. The line waits while the program's cursor waits to
wrap at the last column. A query for the terminal's size is not rewritten. The host gives the row
back when the tag goes, at a detach and at the session's end (`host/viewers.rs`).

## Resumed start

`POST /api/sessions/<sid>/resumed-start` starts an ended session again
(`handlers/resumed_start.rs`, `resumed_starts.rs`). Keep these:

- The directory is the `cwd` of the session's `link`, which also says whether it ran on the host or
  in a cage. A request takes a session location and a mode, and never a directory, a prompt or
  arguments.
- A request is refused for the first of these that holds: `running`, `resuming`, `no_record`, a body
  that is not valid (400), `other_location`, `directory_gone`, `no_conversation`. The start looks at
  the disk again, while the session controls (`GET /api/session-controls`) answer from what is kept.
- No second program is started on a conversation while one the board knows of runs, live or not:
  the program of the session's link, and the one of a resumed start that failed. The refusal is
  `running`. The route asks their session hosts afresh, not under the board-write lock, and then
  checks under it that what the board knows is unchanged. The session controls wait for no session
  host: they go by its last answer (`program_checks.rs`), which is asked for again in the background
  once it is 10 seconds old. A program that has not answered yet counts as running, and one whose
  control socket is not there as ended.
- `offered_locations` is the one place for the session locations: a session of the host is offered
  the host and a cage, one of a cage the cage alone. A session of the host that ran in the home
  itself is offered the host alone, since a cage has a scratch directory in its place and would not
  find the conversation. The offer depends on nothing else.
- A start, new or resumed, has a window or has none, and `opens_window()` in `start.rs` is the one
  place that decides it: the request's `window`, else `AGENT_BOARD_START_WINDOW`. With one, the
  launcher runs in the terminal command through the configured placement. Without one, the launcher
  gets `--no-terminal` and runs in a unit of the user manager of its own, whatever placement is
  configured; no desktop is asked for and there is no window notice.
- `TransientUnits` (`board-desktop/src/transient_unit.rs`) is the one piece that runs a line as a
  unit, for the `plain` placement and for a start without a window.
- A placement looks for the window of the process that the opening spawned, by the ancestry its
  watch gives: for a start, the session host's, and for "Open a window on the desktop"
  (`POST /api/sessions/<sid>/window`), that of the `agent-board attach` it spawned, since a session
  that already runs is no ancestor of its new window. The board knows its own `attach` by a random
  word of that opening, which it gives by the hidden option `attach --opening <word> <name>`. No
  other `attach` to the session is taken for it, also with `plain`, which compares no window.
- That request opens no window while an `attach --opening` of any word runs for the session
  (`has_window()` in `start/attach_watch.rs`). Sessions of another board can have the same name, so
  the process must have been called by the whole path of the binary this board's launcher runs, and
  must use this board's control-socket directory if its environment shows one. The path it was called
  by is compared, not its `exe` link, which names no such file once an update has replaced the
  binary.
- An opening that failed can bring no window later, by its opening mark
  (`board-session-host/src/opening_mark.rs`): an empty file in the control-socket directory, named by
  the word of the opening. The server leaves it before it asks for the terminal, `attach --opening`
  attaches only if it could remove it, and the server removes it when the placement failed or
  panicked. Only one removal of a file succeeds. If the viewer's came first and the viewer still
  runs, the request is answered with `opened` and with why the place of the window is not known. An
  opening that succeeded leaves the mark to the viewer, which a placement can see before it has
  removed it.
- A mark nobody takes stays behind when the server is killed during an opening, when the viewer ends
  before it could take the mark, or when the withdrawal fails. The `cleanup` command removes it by
  age, never within a minute of its making. The server's start leaves it: a board on another port
  can use the same directory, and its opening would be ended.
- Such a unit has a fixed description, and no word of the start is in it: without one the user
  manager writes the command line into the journal. By the manual pages only, not tried: a line
  printed outside the session's terminal (by the terminal, its shell, the launcher or something they
  start) is kept in the journal with the command line of a process of the unit, which can hold the
  session's name, directory, options, start id and first prompt.
- What is under way and what failed is kept in memory only. A restart of the server forgets both: a
  start under way then registers like one started by hand and is typed no resume message, and under
  another id it gets a board of its own.
- A registration is tied to its start by the start's own id alone, which the launcher is given
  (`--resumed-start`), hands to the session host and the session host tells. The session host's name
  is not enough, since a later session host can be given the same one. A session whose session host
  tells no id counts as started by hand, and the start ends as `it did not register`.
- If the session id changed, the new id takes the whole old board when its own board is bare.
  Otherwise, or when the old session is live again, both are left as they are and the registration
  counts as one by hand.
- The resume message of a paused session becomes due as the session registers through its resumed
  start, whatever became of earlier messages, and is typed once the session is live. It waits while
  any dialog the board knows of is open. Two things must not drop it: the pass that settles the
  pauses of ended sessions, for a program that has registered and is not live yet, and a
  `SessionStart` event of the same millisecond as the registration.
- A start that has registered is held until its session is live, which gives it the resume message
  (`watch_registered`). However long the program runs without a lifeline, the start is held. The
  watch also ends when the program has ended, when the board is gone or linked to another program,
  and when the server stops. Only where there is no control-socket directory to ask in does it end
  after a set time.
- A start whose program ended says its exit status and the last line it printed, and names no cause:
  the board does not know one. The line is in no log, since what a program printed can hold anything
  of the conversation. The session host reports these only for a program that exited by itself and
  that no page had joined.

### What the board cannot see

- A dialog that no event of Claude Code reports can receive a typed message. The one that `/exit`
  opens while work runs in the background is an example.
- A dialog that ended while the server was down can hold the resume message until the session does
  something again. The user ends that wait by typing in the terminal.
- The moment a permission is given. So the resume message waits until the batch or the turn of that
  permission ends, also after the user allowed it, and also when the board no longer shows the
  session as blocked. Calls run side by side, and an event of a second call proves nothing about the
  permission of the first. The shown state goes by the looser rule. A permission that is reported
  after its batch or turn ended holds the message until the next one ends.
- A subagent that vanishes without its end, beside a background task that never ends, holds the
  message until an interrupt or a new start.
- A program started by hand whose registration report never arrived and that has sent no event since.
  The board shows its session as ended and can offer to start it again. The first event that reaches
  the server mends it.
- A resumed start whose registration report never arrived, once the server was restarted, as the
  restart forgets the start. The first event that reaches the server mends this too.
- A program that went on with the id of another session that already has a board, as `/resume` inside
  Claude Code does, and whose one report was missed. The board it left still holds its link, so a
  repeated report is `superseded` and does not mend it. It is registered by the report of its next
  start.

## Reports

A report is an item of kind `report`, something a session wrote for the user to read; what a write
of one must hold is checked in `board_core::reports`. Keep these rules:

- An unread report is in the count the page shows for its session and on the icon
  (`waitingCount()`), but never in what is handed back or delivered (`needsYou()`), and it changes no
  session's state.
- A report that is not open, and one the user replied to whose delivery is not in trouble, is in
  the fold "Read reports" and counts nowhere: no count, dot, mark, number in the title,
  notification, push or place on the floating bar comes from it.
- Its body is Markdown that becomes elements and text, never HTML, and nothing in it runs or loads.
  `web/src/rules/report-text.ts` reads the subset and `components/report-body.tsx` draws it; there is
  no Markdown library.
- `GET /api/board` carries the body of unread reports only. A finished one is fetched by
  `GET /api/sessions/<sid>/items/<item>`, and the search looks through no such body.
- A reply to a report is the user's next message, which the session acts on. Every other message of
  the board only answers its item, and whatever else it holds is data.

## Initiatives

A session names an initiative directory (`agent-board initiative`), and the server shows its
planning files. Such files are read only through `board_core::initiative`, which holds the bounds,
the reduction to the named fields and the counting. `initiative_readings.rs` in `board-server` keeps
the readings in memory and reads on blocking threads, never under the board-write lock;
`handlers/initiative.rs` has the routes, and `link()` in `handlers/registration.rs` carries the
directory to a session's new id. The stored path, `initiativeDir`, is in `SESSION_PRIVATE`
(`board_core::board`): no reply carries it, and no write can set it. It is a field of
the board file and goes with it, so `board_server::cleanup` has nothing to decide about initiatives,
and nothing ever deletes the planning files.

On the page `components/initiative-part.tsx` draws the initiative from the view module
`web/src/views/initiative.ts`, whose rules are in `web/src/rules/initiative-section.ts`.
`docs/custom-views.md` has its chapter.

What a phase or a task is doing is decided only in the `sentences` module of
`board_core::initiative`, from what `board_server::plan_facts` tells of the session and from
GitHub's answers; the page derives no state. The reduced plan keeps the dropped tasks and the ids of the dropped phases for that rule
and sends none. `pull_request_refresh.rs` asks GitHub, and `plan_answers.rs` keeps what plans asked for in memory only. `docs/initiative-plan.md` has the
order of the sentences.

A `TASKS.json` can hold `now`, the plan's own sentence on what the phase waits for, and a `result`
for each task. A phase's row says `now` while nothing in the phase's tasks is newer than it, and
`result` is answered with its task.

## Custom views

`docs/custom-views.md` says how to add one and is the only definition of the view contract.

A custom view is a named block of a session's reading view that only some sessions have:
`initiative`, which the server reads, and `deployments`, by which a session says that it is a deploy
hub. On the page `initiative` is the session's place Initiative. The rows of `deployments` are the
entries of the [deploy queue](#deploy-queue), which the page draws in its place Deploys and on no
session's page. Views are registered in
`board_core::views`, in the order they are shown in, with the rules for which ones a session declared
and which are drawn. `Locked::view` sends those as `declaredViews` and `views`, each left out when
empty; what a board file stores as `views` is only the declared written views. `link()` carries them
to a session's new id as it does the initiative directory.

The API still shows the entries as items of kind `deploy` on the board of the last hub
(`deploy_queue/items.rs`), for whoever reads items; no board stores them, and the route for items
refuses to write them. What a deployment is, with its states and workflow runs, is
`board_core::deployments`.

On the page `components/custom-view.tsx` draws a view of the place Inbox as a group
(`ViewGroup` of `components/view-frame.tsx`). Neither knows a view by name. The rows of a read view
are no items: they have no `item`, number or `data-item`, and only the initiative's have
`data-step`, so code that walks the lists' rows must not take each for an item. The page's own
groups of items (`components/items-frame.tsx`) are no registered view. The state of each of their
folds, "Read reports", "Finished items" and "Closed pull requests", is kept in memory only, until
another session is selected; "Completed" is a fold of the view `initiative`, stored like its others.

## Deploy queue

The `deploy queue` (`board_core::deploy_queue`) is one list for the whole board of what is to go to
production, is on its way there or got there lately. There is one queue entry for each address. The
module holds the rules and reads no clock and no disk; what the owner is shown of the queue and
called for is decided by `DeployQueue::answer` alone. What
[GitHub says of an entry](#following-the-deploys-on-github) is added to that answer.

### The store and its lock

The queue is one file, `deploy-queue.json` in the private directory, with a format version of its
own. `crates/board-server/src/deploy_queue.rs` keeps it, and the server has the one copy in memory.
Every change is made under the board-write lock, on a copy of the queue, in this order:

1. The operation runs. A refused one changes nothing.
2. The new queue is written to the file.
3. Only then does it take the place of the one in memory, and its events are recorded.

So a restart never undoes what someone was told. A board with no private directory keeps no queue,
and a file that cannot be read, or that a newer version wrote, is left as it is: in both cases the
server starts and every operation that would write is refused with the reason. What follows from a
session's own life, such as its end, is written the same way, but a failure there is only logged,
since nobody asked for the change.

### The carry-over

While there is no file, the server's start makes the queue from the rows of kind `deploy` that
boards still hold (`deploy_queue/carry_over.rs`): the newest row of each address, with its id where
that is a valid one. The boards are only read, never written, so an older board finds its rows as
they were. A declared hub session that can be typed into becomes the accepted hub, one that has not
said that it reads deploy notes.

### What the owner is shown

`deploy_queue/answer.rs` decides it, for the page and the notices alike:

- An unfinished entry waits for the owner when it failed, is held, has a note that the living hub
  does not read, asks something, or needs a hub while none lives or comes up. It needs one for a
  press that the hub has to hear of, and for [what was read of it](#deploy-lines-and-waits): it is
  ready to merge, a gate waits or a run failed. `needs` then says which. An entry that was
  called off waits no more while a hub lives. Waiting entries are in the section `waiting`, the other
  unfinished ones in `under_way`, the finished ones in `deployed`.
- `calls` in the summary is the number the owner sees: every waiting entry and a session to accept as
  the hub. An entry whose question is an open item of a session is left out, since it already counts
  there. Offers never call. A call for an entry with `needs` carries it, and the notice's heading
  says it in the words the place uses.
- A session that declared itself and is not accepted calls also while a hub lives or comes up, when
  the hub's `state` is about that other one. So the answer's `hub` names it apart, in `toAccept`.
- `can` lists what the owner may do with an entry. The page has no rule of its own for it.

### The lines and the order of writes

A press of the owner that the hub has to know of makes a line due on the entry
(`deploy_queue/lines.rs`). Each ends with its delivery mark:

- `Board: deploy requested: <address> (deployment <id>)`, with `, with a note` after `requested`
  when the entry has one
- `Board: note changed: <address> (deployment <id>)`
- `Board: go on: <address> (deployment <id>)`
- `Board: called off: <address> (deployment <id>)`
- `Board: deployments left unfinished: <n>`, for a hub that takes over entries of the one before

`due` gives the lines in the order in which they are typed. Nothing is due
while the hub is paused, does not run or has not declared itself, and nothing of an entry whose note
the hub does not read. The send of a line is written to the queue before its first byte is typed, so
no stop in between types it twice. A line is typed again only when the owner asks for it or another
hub is accepted, which is handed every line that was not confirmed.

### The hub's start and its watch

A press on "Deploy" or "Go on", and `POST /api/deploys/hub/start`, start a hub when no hub lives,
none comes up or waits to be accepted and the settings let one start (`handlers/hub_start.rs`,
`deploy_facts.rs`). The start runs in a task of its own, so the request does not wait for it. The
session it brings is the accepted hub without a press of the owner. The server then watches until
that session has declared itself, its session host is gone, or 180 s have passed. The state of the
attempt (`hub_start.rs`) is kept in memory only: after a restart of the server, a session of an
earlier start is one started by hand. A session that registers after its start was given up is still
the hub.

### The callers

The routes of the deploys have their rows in `caller_kinds.rs`, as every route does (see
[Cleaning up](#cleaning-up)). Queueing, the note, the signal, calling off and starting or accepting
a hub are the owner's: they are served to a paired device and the owner's channel, and refused to a
caller that shows a session key. A hub's writes are a session's own, from a tab that shows its
session key (`Row::DEPLOY_HUB`, so a hub without a key is told to be started afresh), and the handler
then asks the queue whether that session is the accepted hub. Which refusal is which status is
decided with the refusals (`deploy_queue/refusal.rs`).

The events name the session, the entry's id and the ref of a mark, or for a start the location and
the mode. They never hold a deploy note, a title or a path.

### The cleanup

An entry that is finished, and has been for 30 days, is dropped when the server starts
(`drop_old`). The `cleanup` command does not touch the queue.

## Following the deploys on GitHub

The server follows the queue's entries on GitHub, whether or not a session is alive. The rules are
`board_core::deploy_follow`, which reads no clock, no disk and no network.
`crates/board-server/src/deploy_follow.rs` and its modules make the reads and keep the file, and
`github.rs` and its modules run `gh`. Every read is a `GET` through `gh api` against `github.com`,
run from a directory that is in no repository. The README's "What it reads of a deployment" says
what is read, how often and within which limits.

The follower goes in rounds. It asks the rules what is due, makes those reads, at most 4 at a time
together with the reads of pull requests, records each answer or failure, and then has the rules
draw the conclusions. A round is served only when all its reads are done. A change of the queue
starts a round at once. A repeated read sends the entity tag of the last answer, which is kept in
memory only, so the first reads after a restart are full ones.

### The readings and their file

The readings are each entry's pull request, the runs found for it, their jobs and gates, and the
`run templates`. They add to the answer of the queue and change nothing that the hub or the owner
wrote. The [deploy lines and waits](#deploy-lines-and-waits) are decided from them. The runs that
the hub wrote stay as they are stored, and what was read of them is joined to them in the answer, by
their address.

They are one file, `deploy-readings.json` in the private directory, with a format version of its
own, written whole and atomically. A file that cannot be read, or that a newer version wrote, is left
as it is: the server starts, logs a warning and keeps the readings in memory only, as it does on a
board with no private directory. A round that changed nothing but the time of a reading writes
nothing, so after a restart that time can be an older one.

A `run template` is the jobs that succeeded in a workflow's last run of a deployment that ended well:
their names, how long each took, which ran beside each other, and which waited at a gate. It gives
the expected steps and the time left of the next deployment, and it names the workflows that a guess
looks for. What belonged to an entry goes with the entry. A template that nothing used for 90 days is
forgotten.

With `AGENT_BOARD_DEPLOY_FOLLOW` off the server opens no file, reads nothing and serves no reading,
and the file stays where it is.

### How runs are tied to an entry

An entry that is a workflow run has that run only. An entry that is a pull request gets
(`belonging.rs`):

1. once it is merged, the runs of its merge commit that a push started;
2. the runs that the hub attached;
3. for a run that was cancelled before it started, the next run of its workflow on the base branch
   whose commit contains the merge commit;
4. for a workflow of the repository's templates that has no run by then, its first run after the
   merge that a `workflow_run`, `workflow_dispatch`, `repository_dispatch`, `release` or
   `deployment` event started and whose commit contains the merge commit. This is a guess, since
   GitHub does not say what started a run.

Runs of other events are found only through the hub.

### Beside the hub's state

The readings give an entry a standing of their own, beside the queue's state, which stays the hub's.
Where the runs differ, a failed one decides before one that waits at a gate, and that before one that
runs. When standing and state contradict each other for more than 2 minutes, which leaves the hub
time to catch up, the entry says both.

### Limits

- A guess can be wrong: a run that a person started after the merge fits as well as the one that the
  deployment started.
- Two merges that build at once can have the same guess. Each of their entries then gets as many of
  the fitting runs as there are such entries, and says that one of them may belong to another
  deployment.
- A first deployment has no template: no expected steps and no time left, and runs that other runs
  start are missing until the hub attaches them.
- Merge queues are not handled. A push that lands several pull requests starts its runs for the last
  commit only, which is not the merge commit of the others.
- Pipelines outside GitHub Actions are not seen.
- A gate is read only once its run says that it waits, so it can be seen one round late.
- Following has not been tried with a real deployment.

## Deploy lines and waits

Two things are told from what is read: lines into the accepted hub (`board_core::deploy_lines`) and
answers into sessions that wait for a pull request (`board_core::deployment_wait`). Neither module
reads a clock, a disk or the network.

### When a line is due

Only an accepted hub that declared that it takes lines gets them. There is one record for each event
of a round of an entry, so each is typed once. A finished entry gets no new ones.

- Ready to merge: the pull request is open, no draft, approved or in need of no review, and its
  checks pass or it has none. The round that reads pull requests once a minute tells it, whether or
  not the deployments are followed. It is due again when the pull request stops being ready and
  becomes ready once more.
- A waiting gate, once for each run, attempt and gate, and a failed run, once for each run and
  attempt, both from the readings.
- Finished: the deployment is settled.

A line is not typed while the hub does not read the entry's note, and those that would take the
deployment on, ready and gate, not while it is held or called off. After "Go on" such a line is due
again. A line that is due and no longer holds is dropped. Another hub is typed again what still
holds. Lines about a reading are typed only while the hub runs, and after the line about a press of
the same entry that is still to be typed. One "Send again" covers both kinds.

A deployment is `settled` when it is done and no reading can take that back: its run is not matched
ambiguously, no question of whether a commit contains the merge commit is open, and every later run
that is looked for was looked for after the last run ended, in a list that was read whole. Those
looks are five minutes apart, so "finished" and "deployed" can follow "done" on the page by about
that long.

### Where they are kept

What the hubs declared, since when a pull request is ready and the records of the lines are one
file, `deploy-lines.json` in the private directory, with a format version of its own, written whole
and atomically. A file that cannot be read, or that a newer version wrote, is left as it is: the
server logs a warning, begins without any and keeps them in memory only, as it does with no private
directory.

A wait is on the board of the session that asked, in `deploymentWaits`. It goes on with the board to
a new session id and ends when it is answered and the answer confirmed, taken back, or with the
board. The same wait again keeps its time while it is open. After 14 days it is answered that nobody
waits any more, and an answer that stays unconfirmed for 14 days is dropped. A session has at most
20 open ones.

### When a wait is answered

- Merged and closed come from the read of the pull request, for every open wait of a running
  session.
- Deployed: a queue entry that succeeded, or, while the deployments are followed, one that is
  settled. Cancelled only when the entry is. A failed entry answers nothing.
- A merged pull request with a wait for "deployed" and no queue entry is followed for it, without
  becoming an entry. A failure answers once it has stood for five minutes. A request that queues it
  later hands the wait to the entry.

## The live board

The repository's default checkout is the board running on the user's machine:
`agent-board.service` serves it on port 7433, and its state is in
`~/.claude/agent-board`. Never work in that checkout. Never run `install`, `scripts/build --into`
that checkout, or the README's "Updating" steps; only the user does. Never use port 7433, the real
state directory or the real unit.
Never use the real `$XDG_RUNTIME_DIR/agent-board` directory either: the control sockets of the
user's own sessions live there.

To run a server yourself, give it its own `AGENT_BOARD_STATE`, `AGENT_BOARD_PORT`,
`AGENT_BOARD_PRIVATE_DIR` and `AGENT_BOARD_RUNTIME_DIR`, and stop only the processes you started.
The server opens its owner's channel in the runtime directory, which must exist. A server with its
own `AGENT_BOARD_STATE` and no `AGENT_BOARD_PRIVATE_DIR` has no private directory at all, so its
push notifications stay off, no device pairs with it, and it never reads the subscriptions or the
paired devices of the user's board.

## Changes under running sessions

Whether a change to the installed board has to wait until every controllable session has ended is
asked with `board_cli::running_sessions::require_none`. `scripts/build` asks the same of the newly
built binary's `list`, so its empty-listing line and the way on it prints follow that module.

## Cleaning up

What goes when a session is gone is decided in `board_server::cleanup` only, for the `cleanup`
command, `POST /api/cleanup` and the server's start. `POST /api/cleanup` is answered on the owner's
channel only. Whether a request comes over the owner's channel, and whether it comes from this
machine, is answered by `Caller` (`crates/board-server/src/caller.rs`) only, and a header only ever
refuses. That holds for the forwarded addresses too: `handlers/push.rs` reads them only to refuse a
subscription of this machine. A new file or directory in the state directory
gets a decision there: a new directory has its constant in `board_core::state_directory` and a row
(`OWNED`, `UNOWNED`) or a decision to keep it, and the README's "What the board writes" says so.
A new file in the control-socket directory gets a decision there too, as the opening mark has
(`Directories::opening_marks`).

A new route needs its row in the table of kinds of caller (`Route::row` in
`crates/board-server/src/caller_kinds.rs`), which says whom it is for and whether that is enforced.
`Enforcement::RefusesSessions` is for a route that starts, resumes, pauses, silences or tags
sessions: a caller that shows a session key is refused, whatever its channel, and one that shows no credential
is served.
The CLI reaches the owner's channel through `ureq`'s `unversioned` interface
(`crates/board-cli/src/client/owners_channel.rs`), so look at that file when you upgrade `ureq`.

## Push notifications

The server's push notifications are in `crates/board-server/src/push/`: what is due (`decision.rs`),
the engine that sends it (`engine.rs`), what a notification says (`notification.rs`), the request and
its sending (`message.rs`, `sender.rs`), and the key and the subscriptions in the private directory
(`key.rs`, `subscriptions.rs`, `kept.rs`). The switch for reports of each subscription is in a file
of its own (`report_switches.rs`), so that the list of subscriptions keeps a format that every
version of the board reads. Only `push/tls.rs` names the TLS provider. The signal of
the user's presence is in `board_desktop::presence`. The `push` command goes over the owner's
channel, and what it asks is still answered on the port.

`GET /api/board?visibleTo=<subscription id>` is how a visible page says that its device has in sight
what the reply shows. `handlers/board.rs` works out the notices of the reply and hands them to
`Engine::mark_shown`, so they are not sent to that device. It does so after the board lock is
released: the engine takes the board lock while it holds `decisions`, so `decisions` is never waited
for while the board lock is held.

A notification about items says which one a tap opens at: `item` in the message, and `navigate`,
`<origin>/#<sid>/item/<id>` (`notification.rs`; an id too long for the message is left out). Without
an item the address is `#<sid>`, and `#<sid>/control` for a blocked session. The service worker
hands a board window that is already open `sid`, `view` and `item`, and otherwise opens `navigate`.
The page takes the item out of its address once read, and lands on it once
(`web/src/rules/tapped-notice.ts`), after a read of the board: a [kept
board](internals/page.md#reading-the-board-the-history-and-the-keys) may be older than the
notification. A notification about deploys is about no session and opens
`<origin>/#deploys/<entry id>`, or `#deploys`.

A test never sends a push and never contacts Apple's or Google's push hosts, not even for a plain
request. Tests of the server use `board_server::test_support::PushStandIn` in place of the push
services and the presence signal. The binary has the real sender, so a test that starts it never
makes it send while it holds a subscription.

## Usage

The usage of the user's Claude subscriptions is read from `cswap list --json`, only while
`AGENT_BOARD_USAGE` is on (`board_core::config::UsageSettings`). The server's part is in
`crates/board-server/src/usage/`: the timer and the reading kept in memory (`collector.rs`), one run
of the program (`run.rs`), the parser of its output (`reading.rs`), which accounts' use lately rose
(`activity.rs`), the name an account is shown by (`label.rs`), the body of `GET /api/usage`
(`answer.rs`) and the member `usage` of `GET /api/waiting`, in the words and figures a bar widget
draws (`widget.rs`). The last two share `facts.rs`, which decides the state, whether an account's
activity may be told, the age of its figures and why it has none, and `has_ended` of `activity.rs`,
which decides whether a window has reset. The `usage` command
(`crates/board-cli/src/commands/usage.rs`) only asks the server. The server judges no share against
`AGENT_BOARD_USAGE_WARN_PERCENT`: the answer hands the setting to the page as `warnAtPercent`, and
the page judges the percentage it shows.

- Only the timer starts a run, never a page load, a request or a command.
- The board never ends a run, on shutdown or when it stops waiting: a run may be refreshing a login,
  and one cut short can lose it. Only the unit's own time limit ends it.
- A run is a transient user unit with the fixed name `agent-board-usage`, outside the board's unit,
  so that it outlives a restart and no two boards of a user have one at once. Keep the name.
- `reading.rs` is the only place that sees the program's output. Only the label, the slot number,
  the status, the figures, their times and ages, and the number of rows left out leave it; the slot
  number tells accounts apart in memory and is no field of an answer; e-mail and organisation name
  are read to check the alias and then dropped. Rows are never formatted or logged, and no log line
  or failure reason holds a path or anything a program printed.
- Which account is active is worked out in `activity.rs` from the readings the timer already takes,
  and kept in memory only. The command only shows it, as any other reader of the answer must, and no
  reading is added or made faster for it.
- Tests never reach the real `cswap`, `systemd-run` or `systemctl`. `Harness` keeps usage off and
  gives the server a `systemd-run` and a `systemctl` that do not exist; a test that switches it on
  passes stand-ins for all three through `Harness::with_usage_runs`, as
  `crates/board-server/tests/it/usage.rs` does. `Board` puts a `systemd-run` and a `systemctl` that
  only fail (`tests/it/common/failing_programs.rs`) on its `PATH`; a test that replaces them or that
  `PATH` also names a stand-in as `AGENT_BOARD_USAGE_COMMAND`.

## The waiting summary and the bar widget

The `waiting summary` (`board_core::waiting_summary`) is the page's count, groups, order and words
written a second time, in Rust, for a reader that runs no page. The page holds the first in
`web/src/sessions.ts` and in `web/src/rules/session-groups.ts`, `session-state.ts` and
`paused-and-silenced.ts`, with the words they take from their neighbours. The cases in
`web/tests/fixtures/waiting-summary.json` hold both: `web/tests/unit/waiting-summary.test.ts` and
`crates/board-core/tests/it/waiting_summary.rs` read them. **A change of the page's rule changes that
file and the Rust in the same change.** The summary's form has a version; a later one may add to it
and takes nothing away. The deploys that wait for the owner are in the page's count and not in the
summary.

What only the page's memory has, the summary cannot know: an ending just asked for, a failure known
only at the page's End control, and answers, silences and tags that the page has sent but the board
does not hold yet. Ended and archived sessions that the page shows by choice are not listed.

`GET /api/waiting` (`handlers/waiting.rs`) is made from the boards as they are, under the board lock,
and asks no session host: a bar asks every few seconds, and the summary lists no starting session,
which is what `GET /api/board` asks the hosts about. It shows nothing to a page, so it marks no
notice as seen. Its row is `Row::DEVICE_OR_OWNER`, as that of `GET /api/usage`: the command asks as
you, and `Row::DEVICE` of `GET /api/board` would refuse the owner's channel once enforced. A session
key is not among its callers. The cost of one reading of the board, measured cost: 4.2 ms of
processor time, 3.0 of the command and 1.2 of the server, with 15 sessions on 2026-12-30 (release
build, mean of 300 readings).

Where the board reads the usage of the Claude subscriptions, the handler adds the member `usage` to
the summary (`usage/widget.rs`), made from a copy of the kept reading. It is no part of
`WaitingSummary`, and no request starts, hastens or waits for a run. An installed widget may be
older than the board, so a field of `usage` is never removed or given another meaning; new ones may
be added.

The bar widget is the Noctalia plugin in `noctalia/agent-board/`: a service that runs
`agent-board waiting --json`, a bar widget and a panel, which draw what the service shares. It speaks
no HTTP and keeps no credential. `board-noctalia` puts the files into the binary
(`plugin_files!` in `src/lib.rs`, where a new file is listed). The plugin has a version, `version` in
`plugin.toml` and `VERSION` in the crate, by which an installed copy is told from the one the binary
carries. `tests/it/files.rs` records that version with a digest of the files, so a change of any of
them needs a new version and the new digest. The Luau machine of the crate's tests, `mlua`, is a
dev-dependency of that crate alone: it compiles C++, which the shipped binary stays free of.

## CPU and memory of the machine

The CPU and memory of the machine and of each running session are read from the system's files, only
while somebody asks `GET /api/machine`. The code is in `crates/board-server/src/machine/`: the timer
and what it keeps in memory (`sampler.rs`), the machine's own figures (`reading.rs`), the processes
(`processes.rs`) and which session each belongs to (`members.rs`), which session host a session has
(`identities.rs`), a session's CPU (`session_cpu.rs`) and memory (`session_memory.rs`), the
container of a cage (`container_record.rs`, `control_group.rs`), and the body of the answer
(`answer.rs`).

- The feature starts no program, also not `podman` to learn of a container.
- Only the list of the live sessions is taken under the board lock, and none of the system's files
  is read there. Session hosts are asked beside the sampling loop, never inside a sample.
- After a pause every value is measured anew: no sample is compared with one from before the pause.
- A session's CPU is counted for each process, never as the growth of the sum over its processes. A
  parent takes over the time of a child it waits for, and the time of a child nobody waits for is
  gone, so the plain sum falls when a process ends, and time already counted would count again.
  What a session launched inside another had used by the last sample is taken off the outer one the
  same way when it ends. The rule and the cases it must hold are in `session_cpu.rs`.
- The record of a cage's container is `agent-cage/container-<pid>.json`, with the pid of the
  session's program, in the server's own `XDG_RUNTIME_DIR` (given in
  `crates/board-cli/src/serve.rs`), never in `AGENT_BOARD_RUNTIME_DIR`. It is believed only after
  the checks in `container_record.rs`: owner, mode and kind of the opened directory and file, the
  pid and start time of the program, and a control group that no link leads to, that belongs to the
  user and that is named after the container. A refused record counts as none.
- No process name, command line, path, pid or container id reaches an answer, an error or a log
  line. A log line names a session by its session id alone.
- Tests give every place the server reads through `MachineSettings` (`stat_file`, `meminfo_file`,
  `proc_directory`, `control_groups`, `runtime_directory`) and never read the real runtime
  directory. `Harness` gives a server files that do not exist unless a test sets them.
