# Sessions and the launcher

## Sessions you can leave and rejoin

`agent-board launch` starts Claude Code in the terminal you are in, as a session you can leave and
rejoin. The program is `claude-cage` by default, or `claude` with `--host`. It runs as without the
launcher: nothing is reserved or drawn around it, with one exception, the [tag edge in a
terminal](#the-tag-edge-in-a-terminal) of a session that has a tag. The environment is the same but
for `CLAUDE_AGENT_BOARD_PROGRAM_PID`, the program's process id, which tells the session it was
launched (see "The board in every launched session"). The session is also given the hook set, which
makes it report its state to the board (see [What a launched session
reports](#what-a-launched-session-reports)), in one `--settings` argument, and its Bash commands
find `agent-board` on their `PATH`. What the launcher adds is control: the session survives the
terminal closing, and you can list it, join it from another terminal and let go of it.

```text
agent-board launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--no-terminal] [--] [ARGS]...
agent-board list
agent-board attach <NAME>
agent-board detach <NAME>
agent-board kill [--force] <NAME>...
agent-board kill [--force] --all
```

```sh
agent-board launch                      # claude-cage in this directory
agent-board launch --host               # claude on the host
agent-board launch --resume             # claude-cage, resuming a conversation
agent-board launch --host -c "fix it"   # claude on the host, with -c "fix it"
agent-board launch --name api --cwd ~/code/api
                                          # claude-cage named api, started in ~/code/api
```

- `--host` runs `claude` and `--cage` runs `claude-cage`; with neither it is `--cage`. Giving both is
  an error.
- `--name <NAME>` names the session, `--cwd <DIR>` is the directory to start the program in, and
  `--help` shows the launcher's help (`agent-board <command> --help` works for each command).
- `--no-terminal` starts the session without a launching terminal (see [Leaving and
  rejoining](#leaving-and-rejoining)).
- The launcher's options come first. From the first word it does not recognise, that word and
  everything after it go to the program unchanged and in order, so `launch --resume` gives
  `claude-cage` `--resume`, and a mistyped launcher option reaches the program, which reports it.
  Options are recognised only in their exact spellings, with no abbreviations. The one change to the
  program's arguments is the hook set's `--settings` (see [A `--settings` of your
  own](#a---settings-of-your-own)).
- A leading `--` ends the launcher's options and is not passed on. It is needed only when the
  program's first argument is spelt like a launcher option (`--name`, `--cwd`, `--host`, `--cage`,
  `--no-terminal` or `--help`): `launch --name api -- --name x` names the session `api` and gives the
  program `--name x`.
  A first word `host` or `cage` is simply the program's first argument.
- `agent-board launch -- --resume <id>` in the session's directory puts an ended session back on its
  old row. A [pause and a silence](control-view.md#pausing-and-silencing-a-session) stay, as does the [session
  tag](control-view.md#the-session-tag), and nothing is typed. The board can also [start the session
  itself](starting-sessions.md#starting-an-ended-session-again).

### Linking to the board

A session started with `agent-board launch` is linked to its board session, so it has a tab on the
board while it runs, and the board's session carries `controllable`, `location` and `cwd`. At every
session start it reports its id, directory and the process id of the nearest `claude` above it to
the board server, which looks for the session host in the control-socket directory and links the
session only when that process is the host's program. The report prints nothing unless the server
refuses it at the session's start, never starts the board server and never fails the session, so it
does nothing while the server is not running. A session event of a launched session that has no link
yet (see [What a launched session reports](#what-a-launched-session-reports)) sends the same report,
unless it is the session's end or comes from a subagent, and the session's start sends it whatever
link the session has. `/clear` and resuming give the session a new id in the same session host, and
the report moves the link to it. The old session id is then released: its lifeline is ended, so it
stops being live at once, and its board is deleted when it holds nothing but the link (no title, no
items, nothing else), otherwise kept, unlinked, as an ended session with everything it holds, so no
leftover "Untitled session" tab stays. Only the board that held that session host's link is
released; every other session is untouched. Every report that links comes from a session's own
program, so the session id that loses the link is always released.

A `sid` whose link was moved is `moved`: the link it held is now held by another `sid`, and the server
remembers which. It keeps "old `sid` to new `sid`" in memory for an hour. Remembering a move to a `sid`
drops what was remembered as moved away from it, so going back to an earlier id leaves no circle, and
a restart of the server forgets every move. `GET /api/board` gives them as a top-level `moved`, an
object from old `sid` to new `sid` (`{}` when there is none), beside `sessions` and `unreadable`. A
move is not a link: the link is in the board file, and `moved` decides nothing but where a page looks.

A top-level `command` names the board's own program, the launcher's path or else `agent-board`; the
page writes it into what "Copy for agent" copies.

`GET /api/board` also gives a top-level `starting`, the starting sessions (see [When the session asks
something first](starting-sessions.md#when-the-session-asks-something-first)) as `{"name", "location", "directory"}`
objects sorted by name, `location` being `host` or `cage` and `directory` the one the start asked for
(`[]` when there is none). A starting session is never among `sessions`. Once `POST /api/start` has
answered, the page opens the session's terminal by its name. When a starting session registers, the
page on its terminal opens the Control view of the new `sid` in its place, rewrites the address to
`#<sid>/control` and hands the terminal over as it does when it follows a move. The session size
changes once, to fit the Control view, which has the message box and, in a wide window, the reading
view beside it. If the focus was in the terminal, it goes into the new one; a focus anywhere else is
left where it is.

An open page follows the move. At every board poll, on load and when the address changes, a page
whose wanted `sid` (the one in the address, or else the one on screen) is gone from the board goes to
the `sid` that `moved` leads to. Where the wanted `sid` is still on the board as an ended session,
whose link has moved on, the page follows only if its terminal was on screen (the Control view, alone
or in its pane of the side-by-side layout) or the address has the Control form (`#<sid>/control`); a
page showing only the reading view of the ended session's board stays there, and that board stays
reachable under its own address and among the ended sessions. The page follows a chain of moves and stops at a circle, at a `sid` that is
not on the board and after 10 steps. It rewrites the address in the same form, carries the remembered
view over to the new `sid` and leaves tabs that are not on screen alone. If the focus was in the
terminal when the page replaced it with the new one, the focus goes into the new terminal; a focus
anywhere else, such as the message box, is left where it is. Text in the message box stays in it.
A page that was asleep for
more than an hour, or was open across a restart of the server, finds no move and falls back as it
always did: to the session on screen, then to the first live one, or it shows the ended session's
board.

Claude Code ends the old session before it starts the new one, so for a moment the old `sid` is not
live and has no move yet. While the page's terminal connection for it is open and the server has not
said over it that the session ended, the page holds the terminal for up to two polls (about 4
seconds) instead of showing the session as ended. A session that really ended is shown as ended at
once when its session host says so, otherwise after those two polls at the latest.

A follow closes the old terminal connection and opens the new one. The session size stays as it is in
between, and the new terminal takes the size again if the page is active then.

The report of a launched session carries its session key, and the server checks the link against it.
A session resumed in a second terminal while the first still runs keeps its tab with the first, and
the second says so when it starts. A Claude started outside its terminal's process tree with an
inherited session key gets no tab link and says so. When the server cannot check a key just then, it
leaves the tab as it is, and the session says that as well.

A nested run is a `claude` started by a process of a running session, such as a `claude -p` run from
the session's Bash tool. It never takes the link. On the host the server decides: a report whose
nearest `claude` runs under the session host's program, not as that program, is answered as not
controllable and changes nothing (no board, no link moved or removed, no lifeline), so the session
keeps its tab and its Control view. In a cage every report carries the wrapper's process id, so the
hook decides there: `event` looks at the processes above it and, when a second process named
`claude` is above the nearest one, sends no report. The cage's process tree ends at the cage's first
process, so nothing outside the cage counts; on the host the hook does not apply this rule.

When the server starts, it removes the dead sessions whose board was not changed for 30 days, with
their registration records and lifeline files (see [Cleaning up](updating.md#cleaning-up) for what a dead
session is). A live session keeps its board however old it is, and so does an old file that cannot
be read as a session's board. The start also removes every board that is bare (it holds nothing but
what a registration report creates), holds no link and is not live, together with its lifeline file.
A bare board that holds a link is kept by this, as is a board that cannot be read and a board whose
lifeline cannot be checked; a failed removal is logged and does not stop the start. Removed boards
do not come back when an earlier binary is run. Every registration report for a controllable session
starts a lifeline again, and so does every command with which a launched session writes to its own
board, so a session released by mistake comes back by itself. So does one whose report was missed: at
the session's next event the server asks for the report again, which starts the lifeline. A command
that names another session, or that a nested run gives, starts none. The links are kept in the board
files, so a server restart does not lose them.

Every report is recorded in `events.jsonl` as a `registration` event (see [Security](security.md)), so
you can see afterwards why a session was or was not linked. When the server asks a session for its
report again, it records a `report_wanted` event with the `reason`: `no_lifeline` when the session is
linked to the session host the event came from but is not live, `other_session_host` when it is linked
to another one. The `registration` event of such a repeated report has `again: true`. Its outcome is
`superseded` when the board of another session holds the link of the same program: a repeated report
does not take it from there and changes nothing.

### Recording a session

`agent-board launch --record <DIR>` writes a recording of the session into `<DIR>`, which is
created when missing and must not hold a recording already. The option is not shown in `--help`; it
is for studying how a session behaves, and what it records is what the program printed, so keep a
recording private. The recording is two files:

- `output.bin` holds everything the program printed, as it came.
- `events.jsonl` holds one event per line, each with a `time` and an `offset` into `output.bin`:
  `start` (the size the session began with), `output` (a stretch of `output.bin`, with its
  `length`), `size` (a new size), `owner` and `end` (with the `exit_code`).

An `owner` event says who owns the session's size afterwards: the `viewer` number and its `kind`
(left out when nobody owns it), and the `reason`: `typed`, `focus_report`, `page_asked`,
`browser_input`, `desktop_joined`, `gave_up`, `owner_left` or `handed_over`, the last one in older
recordings only. It comes beside the `size` event of the same change, written just before it, and
also when the owner changes without the size changing. Viewers let go before the recording ends, so
it usually has an `owner_left` event just before `end`. A session that is not recorded writes
nothing of this. 

### The board in every launched session

Every interactive session started with `agent-board launch` keeps its board, on the host and in
cages, without anyone turning it on. The launcher has no way to start a session without its reports:
a session meant to stay off the board is started with plain `claude`.

A launched session has the hook set (see [What a launched session
reports](#what-a-launched-session-reports)). With it, the board does this by itself:

- the session's tab and its title;
- its state, and the line it gave when it said that it finished;
- the dialogs and permission prompts open in its terminal, and the end of a turn with the end of the
  last message;
- typing your [answers](items.md#answers-from-the-page) into the session;
- listing the [pull requests](items.md#pull-requests-that-list-themselves) it opens with `gh pr create`.

What is left for the session is to record a decision it needs from you, to record an action that only
you can take (merging a pull request is one), and to say that it is finished, with `agent-board
finished ['<one line>']`. `finished` means that the session's own part is done; items for you can
still be open. The board stores it, with the line (cut at 500 characters), until the session's next
turn begins. A message sent while the session is still working begins no turn, so it stays then. The
page shows the session as "Finished", with the line [under "Result"](#the-closing-note).

#### The start note

The launcher tells the session all this in the start note, which a hook of the hook set adds to its
context. The hook runs at every start, resume, `/clear` and compaction. On a resume Claude Code adds
the note only if the conversation does not already hold the same text. The text is the same for every
session: it holds no session id. It has the session record as a [report](items.md#reports) what you are to
read, and act on your reply to one. It says that a message which begins `Board: pause` or
`Board: resume` comes from a button you pressed (see [Pausing and silencing a
session](control-view.md#pausing-and-silencing-a-session)), and that the session is to do what it says. It also has
the session ask its decisions in plain text (an open question dialog would take a typed answer as its
own), put the commands you must run on the item, and never put secrets on the board. Only the main
session writes to the board; a subagent does so only for a row a skill hands it. You see nothing of
the note in the terminal.

The same hook adds the checkout's `bin` directory to the end of `PATH` for the session's later Bash
commands, on the host and in a cage, through the file Claude Code names in `CLAUDE_ENV_FILE`, so the
session calls `agent-board` by its name. It hands on `AGENT_BOARD_PORT`, `AGENT_BOARD_STATE`
and `AGENT_BOARD_RUNTIME_DIR` the same way, where they are set. When the file is not named or
cannot be written, the note gives the command's full path instead. Claude Code waits for this hook,
for at most 10 seconds. It contacts nothing, starts nothing and always succeeds. A headless run
(`claude -p`) gets no note.

#### The commands

`item`, `show`, `done`, `finished`, `initiative` and `deployment` act on the session they run in,
which Claude Code names in `CLAUDE_CODE_SESSION_ID`; in a subagent that is the main session's id.
`--session <SID>` names another session, and outside a session it is required.
`agent-board <command> --help` is the reference for each of them.

#### What still depends on the session

No hook makes a session record an item or say that it is finished. A question it asks without
recording a decision shows on the board only as an ended turn. How often sessions did what the note
asks, as runs followed, on Claude Code 2.1.357:

| What the session has to do                               | sonnet | haiku |
| -------------------------------------------------------- | ------ | ----- |
| Record a decision, and act on the answer                 | 8/8    | 8/8   |
| Record an action, with its commands                      | 8/8    | 8/8   |
| Record a pull request for you to merge as an `action`    | 8/8    | 7/8   |
| Name the option it recommends, or what the item unblocks | 8/8    | 8/8   |
| Say `finished` once, after the work and not before       | 8/8    | 6/8   |

The runs used short made-up tasks, with several of these cases in one session. While it waited for a
decision, haiku said `finished` too early in one of 8 runs, sonnet in none. That a subagent writes
nothing, and that items reach the right board after `/clear` and after `/compact`, was seen in one
run each, on sonnet only: that is not enough to rely on. The sessions rarely ran `--help`, so a field
the note does not name was mostly left out.

The note is 2,023 characters long with the command on the `PATH`. It cost 528 input tokens at every
start, measured in one run on each of the two models before the note told of reports; the present
text has not been measured. A resume of a conversation that already holds the note adds none.

### What a launched session reports

A session started with `agent-board launch`, or [from the page](starting-sessions.md),
reports its state to the board by itself, on the host and in a cage. It costs the session no tool
call and no tokens.

It also reports its tool calls and the start and end of its agents, from which the board says [what a
running task does](initiatives.md#what-a-phase-and-a-task-are-doing).

The reports come from Claude Code hooks that the launcher gives the session in a `--settings`
argument (the hook set), not from `~/.claude/settings.json`. All but the one of [the start
note](#the-start-note) run `agent-board event <name>`, which reduces the hook's input to a session event (see [Security](security.md) for what that
holds) and posts it to the board server. For each command of
[`AGENT_BOARD_PR_COMMANDS`](items.md#pull-requests-opened-by-another-command) the hook set has two further
entries. One entry, `PostToolBatch`, runs after every batch of tool calls: no other hook tells that
you refused a plan or a permission prompt with typed feedback, or a subagent's prompt in any way.
These hooks print nothing, but for the one at the session's start when the server refuses its
registration (see [Linking to the board](#linking-to-the-board)). They run in the background but for
three that Claude Code waits for: at an interrupt, where the hook stops waiting for the server
0.9 seconds after it starts and Claude Code ends it after 3 seconds, and at the session's start and
end, for at most 10 seconds each. The one at the start sends the registration
report before the event, so a session that is started again is live and controllable at once; the
one at the end ends the session's lifeline, also while the server is not running. When a report was
missed, the hook of the start itself or of a later event sends it again after its event, as soon as
the server asks for it; an event of a subagent and the session's end never do. Like the
registration report, they never start the board server and never fail the session, so what happens
while the server is not running is not reported later.

#### The states

The page shows the state on the session's tab, its row in [the sessions list](control-view.md#the-sessions-list),
and in the session's header as a state mark and text, with a time where there is one. In a window
narrower than 900 px the bar at the top of the page has the mark and text instead, with a time only
in "Working, no word" (see
[On a desk and on a phone](control-view.md#on-a-desk-and-on-a-phone)). The header and that bar show the mark of the
state alone. A session's row, and its mark in the rail of the closed list, also take account of what
waits. In the rail every session of the group "Waiting for you" has the amber square, whatever its
state. A row of that group has it too, unless its amber number already says that something needs you:
the mark then says what the session does, and is a grey ring where the state itself is a wait. The
first line that applies wins:

| State                   | Meaning                                                                                                                                                   | State mark       | Header, where it differs                     |
| ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------- | -------------------------------------------- |
| Ended                   | The session has ended.                                                                                                                                    | Faint ring       | Session ended                                |
| Ending                  | The session is being ended.                                                                                                                               | Accent dot       |                                              |
| Starting                | Started [from the page](starting-sessions.md) and not registered yet.                                                                        | Accent dot       |                                              |
| Blocked in the terminal | A dialog is open in the terminal: a question, a plan to approve or a permission prompt, of the session or of one of its subagents.                        | Amber square     |                                              |
| Working, no word        | A turn runs as in the next line, and nothing has been heard of the session for more than 30 minutes: no change of its board or its state, and no call.    | Accent dot       |                                              |
| Claude is working       | A turn is running, or it ended while a background task still runs.                                                                                        | Accent dot       |                                              |
| Stopped on an error     | It is your turn, and the turn ended on an error of the API, such as a reached limit.                                                                      | Amber square     | Your turn: the last turn stopped on an error |
| Waiting for you         | It is your turn, and open decisions or actions on the board wait for you, not yet handed back.                                                            | Amber square     |                                              |
| Finished                | It is your turn, and the session reported its work finished (`agent-board finished`) and has begun no new turn since.                                     | Green check mark |                                              |
| Your turn               | The turn finished or was interrupted, or the session has just started, was cleared or was resumed.                                                        | Grey ring        |                                              |
| (no label)              | None of the above: the session has reported nothing yet. Also a starting session whose terminal may not be connected again, whatever else is known of it. | Grey ring        | Idle                                         |

The header says after the state for how long it has lasted, such as `Claude is working · for 3 min`
or `Your turn · for 5 min`; in "Working, no word" that is how long nothing was heard. "Finished" and
"Stopped on an error" say how long ago that was, in a part of its own: `finished 9 min ago` and
`stopped 7 min ago`. "Session ended" and "Idle" say when the session was
last heard of, as `last active 5 min ago`, and "Ending" and "Starting" have no time. The header of a
starting session is its name alone, and a board that cannot be read has a header of its own. A state
that time alone changes shows within 30 seconds, also while no board changes.

Where Claude Code names the kind of the error, "Stopped on an error" and its header go on with it
after a colon, as in "Stopped on an error: the rate limit was reached". The kinds are "the rate limit
was reached", "the API had an error or was overloaded", "the sign-in failed", "the organisation does
not allow this sign-in", "the account is on hold", "there is a billing problem", "the API refused the
request", "the model was not found", "the answer reached the output limit" and "the cloud credentials
could not be loaded". An error of no known kind has nothing after the words.

A row has the [count of the session](items.md#the-count-of-a-session) at its end when there is any: a
working session with open items stays "Claude is working", and a finished one with unread reports
stays "Finished". The header has no count.

A session has at most one trouble, the first of these that applies. The second line of its row says
that and nothing else, and its header says it too, after a sign:

1. the board could not be read: "This board could not be read";
2. an answer could not be delivered: "Could not deliver.";
3. one was sent and not confirmed: "Sent, not confirmed.";
4. the board reports that the session could not be ended: "Could not be ended".

Only the first also shows on an ended session. A failed ending is a trouble, not a state, so the
header never hides the state for it. Neither that sign nor a state mark has a name, as the words
beside it say what it shows, and the tooltip of a row is its title and
[the second line](control-view.md#the-sessions-list). The tooltip of a count says the
[words](items.md#the-count-of-a-session) of the table there, and its name is "1 needs you" or "N need you",
"N to read" with reports alone, or "C in all: N need you, M to read" with both.

"Blocked in the terminal" ends when the dialog is seen to be over:

- a question or a plan: when it is answered, approved or refused, also with typed feedback, or when
  the turn of the session or subagent that asked ends;
- a permission prompt: when you deny it, when the allowed call ends, or at the next step of the
  session or subagent that asked, which is its next `Bash` or `Agent` call, question or plan, a task
  it creates or completes, or the end of its turn. Claude Code says nothing at the moment you allow a
  prompt, so the tab still says blocked while the allowed command runs. Of calls that Claude makes
  together, it reports the end once all of them are over;
- any of them: when you interrupt, when the session ends, and at a `/clear` or a resume.

#### Dialogs on the board

A dialog open in the terminal of a session or of one of its subagents also shows on the page, as an
item under "Needs you". It is answered in the terminal, so its one control is "Open Control view",
which an open item has when the session has a [Control view](control-view.md).

| Dialog              | What the item says                                                        | How it can end                                       |
| ------------------- | ------------------------------------------------------------------------- | ---------------------------------------------------- |
| A question          | The questions with their options and the options' descriptions            | "Answered: …", "Dismissed", "Closed in the terminal" |
| A plan              | "A plan waits for approval"; the plan itself is not on the board          | "Approved", "Rejected", "Closed in the terminal"     |
| A permission prompt | "`<tool>` wants to run", with the description of a `Bash` or `Agent` call | "Denied or dismissed", "Closed in the terminal"      |

An item of a subagent's dialog says "Asked by a subagent.", and one whose question the board did not
get says "A question waits in the terminal". The answers to several questions are listed each with
its question, and a question answered with no answer reported says "Answered in the terminal".

An item ends when its dialog is seen to be over, by the rules of [when "Blocked in the terminal"
ends](#the-states). Claude Code says nothing at the moment you allow a permission prompt, so an
allowed prompt stays listed until its command ends or the session or subagent that asked takes its
next such step, and it then says "Closed in the terminal". So does a dialog that gave way to another
one of the same session or subagent. A refusal that no interrupt reports is known
by the fixed words Claude Code begins the call's result with; if a version words it otherwise, the
item still ends at that moment, but as "Closed in the terminal". An ended item counts nowhere and
stays for a minute, at most the latest five of a session. After a restart of the board server the
items are gone, though the session still shows as blocked.

#### The end of the last message

The page does not show it. When a turn has finished, the board server keeps the end of Claude's last
message and sends it in `GET /api/board`: its last 5 lines that are not blank, at most 400 characters,
with `…` in front when something was cut. It goes when the next turn starts. A turn that stopped on an
error, one that you interrupted and one that ended while a background task still runs have none. A
restart of the board server forgets it.

#### The closing note

The line a session gives with `agent-board finished` stands in its header under "Result", until a new
turn begins. It is not shown while Claude works.

The server also sends what a working session said it is doing: the description of a `Bash` or `Agent`
call, a subagent's included, or the subject of a task it created. The page does not show it, but
counts it as word of the session. It is kept in the server's memory only. The state itself is in the
board file and survives a restart.

#### A `--settings` of your own

Claude Code uses only the last `--settings` it is given, so the launcher passes exactly one. Yours,
inline JSON or a file (read on the host, relative to the session's directory, for a cage too), is
merged with the hook set: your hooks come first for each event, and everything else in it stays as
it was. Of several `--settings` the last one counts. For `claude-cage`, `claude`'s arguments are
those after the first `--`, and the `--settings` goes right after it (the launcher appends the `--`
when there is none).

#### When a session cannot be given the hook set

Every launched session gets the hook set; there is no setting for it. A launch that cannot give it
starts nothing: it ends with exit status 1 and one line on standard error, `agent-board: launch:
<reason>`, which also says what to change. A start from the page shows the same reason. It fails
when

- your `--settings` cannot take the hook set: it has no value, its file cannot be read, it is not a
  JSON object, it is over 100 KiB, it sets `disableAllHooks` to `true`, or its `hooks` is not an
  object or holds something else than a list for an event of the hook set;
- the session is to run in a cage and `AGENT_BOARD_PORT`, `AGENT_BOARD_STATE` or `HOME` does not
  say where the board is;
- the launcher's own executable is gone, because the binary was removed or replaced while it
  started.

### Names

A session's name is the one you give with `--name`, or else the name of its directory (characters
other than letters, digits, `.`, `_` and `-` become `-`), with `-2`, `-3` and so on added when that
name is taken. A name is unique among the running sessions, and a taken `--name` is refused. A name
has up to 64 letters, digits, `.`, `_` and `-`, and does not start with `.` or `-`.

### Leaving and rejoining

Closing the terminal does not end the session. List the running sessions with:

```sh
agent-board list
```

It shows each session's name, its kind (`claude` or `shell`), where it runs (host or cage), its size,
the desktop viewers (terminals) and browser viewers (Control views in a browser) showing it, and its
directory. A `shell` is a session host that runs a shell and was started without a launching
terminal; nothing starts a shell yet. A Claude session can be started without a launching terminal
too, with `agent-board launch --no-terminal`: the launcher draws nothing and reads nothing where you
run it, stays running there until the session ends, and you join the session like any other. The
session is 100 columns by 30 rows until a viewer takes its size, and its program is told it has an
`xterm-256color` terminal with 24-bit colour. The board uses this to [start a session without a
window](starting-sessions.md#starting-without-a-window). Join a session from any terminal on the host:

```sh
agent-board attach api
```

Several terminals may show one session at once, the one it was launched from included. No key
detaches. Close the terminal, or let go of the session from anywhere:

```sh
agent-board detach api
```

`detach` makes every terminal let go, the launching one too, which shows a note and can then be
closed. The session carries on and can be joined again. It ends when its program exits, or when
`kill` ends it, and the launcher then exits with the program's exit status.

### Ending a session

`kill` ends named sessions without attaching to them:

```sh
agent-board kill api
agent-board kill api web
agent-board kill --all
agent-board kill --force api
```

Each session named ends for every terminal and viewer showing it, the one it was launched from
included, and each terminal gets its prompt back as when the program exits on its own. The program
is asked to terminate (SIGTERM, and SIGCONT so that a program stopped with Ctrl+Z receives it) and
is killed if it has not ended after 10 seconds. For a cage session the container is removed by force
first, so none is left behind; `podman` must be on `PATH` for that.

`kill` returns when the sessions are gone. It prints one line per session ended and one line on
standard error per session it could not end, and its status is 0 only when every session ended. An
unknown name fails as in `attach`, and the other names are still ended. A session that is already
ending is waited for. `--all` ends every running session at once, Claude sessions and shells alike,
without asking, and with no running session it says so and succeeds. Names together with `--all`, or
neither, are usage errors and nothing is ended.

A shell is ended as if its terminal had been closed: it is sent SIGHUP (and SIGCONT) instead of
SIGTERM, which an interactive shell ignores, and is killed if it has not ended after the same 10
seconds. A job the shell leaves running in the background is not ended with it. A shell also ends by
itself when it has been unused for long (see [Where it runs](#where-it-runs)).

The program is not asked about unsaved work. To end a session politely instead, attach to it and
exit the program. `kill` needs neither the board server nor a terminal.

A session whose session host is silent, speaks another protocol version, cannot be read or does not
go is not ended, and the error names `agent-board kill --force <name>`, which ends it. `--force`
first tries the ordinary way, so a session that answers ends exactly as without it. Only when that
fails for one of those reasons does it end the session host itself: SIGTERM and SIGCONT, and SIGKILL
if it still holds the session's name after 5 seconds. The program loses its terminal then and
normally ends with it, but `kill` does not check that, and the container of a cage session may keep
running. The only process it ever signals is the `agent-board launch` or `agent-board launch-shell`
that holds the session's name in this runtime directory; if that name is held by anything else, it
signals nothing and says what it found.

The board page can end a controllable session the same way, from the session's menu (see [Ending a
session from the page](control-view.md#ending-a-session-from-the-page)).

### Size

A session has one size, that of the viewer used last. Typing in a terminal gives the session that
terminal's size, as does clicking into its window while the program has focus reporting on (Claude
Code's fullscreen renderer does). A browser page that shows the session's Control view gives it the
size that fits the page by itself when you open or use it. Looking elsewhere resizes nothing (see
[The Control view](control-view.md)). A terminal smaller than the session shows a notice until you
type or enlarge the window; a larger one shows the session in part of its window.
`launch --record` writes down who owned the size and why (see [Recording a
session](#recording-a-session)).

### The tag edge in a terminal

Every desktop terminal that shows a session with a [session tag](control-view.md#the-session-tag), the one you
launched it in and each one you attach, draws a thin line in the tag's colour along its last row. The
session host draws it. That row is held: the program's output never reaches it, so the line covers
nothing. The session is told one row fewer than the terminal has while that terminal owns its size. A
terminal of fewer than four rows gets no line and holds no row. The browser's Control view never gets
the line.

The line follows the tag as you change it, and goes when you take the tag away, when you detach and
when the session ends. A change made while the program's cursor waits to wrap at the last column, or
a terminal that joins then, shows no line or the old one until the next output.
`AGENT_BOARD_TAG_EDGE`, among the [settings of the board service](updating.md#the-board-service), switches the
line off.

The limits:

- An attached terminal ended by a signal may keep the line on its last row until the shell writes.
- A program that asks the terminal for its size is told one row more than it has.
- Six terminal emulators keep their scrollback above a held row, by their sources and not by a trial.
- **Not tried in a real window:** how an emulator draws the line in your font, what a resize does to
  it before it is drawn again, and whether it flickers.

### Where it runs

The commands run on the host only; inside a cage they refuse. The control sockets are in
`$XDG_RUNTIME_DIR/agent-board/`, a directory private to the user that no cage can reach, so
`$XDG_RUNTIME_DIR` must be set. If the launcher is killed outright, a guard process restores the
terminal, but the session is lost. The session host of a shell, and that of a session started with
`--no-terminal`, has no launching terminal and no such guard.

A launcher given a `--name` that fails, or whose program ends before a board server joined the
session, leaves `<name>.error` next to the control sockets, for the board's own use. A program ended
by `kill` counts as its program ending; `kill` writes no `.error` file of its own. The report of a
shell holds its exit code and none of its output.

A shell started by `launch-shell` also leaves `<name>.record` there: when it started, which process
attached as a desktop viewer or as the board server and when it left, and how the shell ended. It
holds nothing that was typed or shown, and it stays until another shell of the name starts or
[`cleanup`](updating.md#cleaning-up) removes it. A record without an end belongs to a shell that still runs, or
whose session host was killed.

A shell that has been unused for 12 hours in one stretch is ended as if its terminal had been closed:
SIGHUP (and SIGCONT), then SIGKILL if it has not ended after 10 seconds. The session host looks once a
minute. It is in use while a viewer is attached or any other process of its terminal session is there:
a job in the foreground, in the background, stopped or disowned. A command built into the shell, such
as a waiting `read`, and a half-typed line do not count. Time in which the machine is suspended does
not count either. A Claude session has no such limit and leaves no record.

A terminal that joins later sees the session's current screen. This is polished for Claude Code's
fullscreen renderer; with the classic renderer a terminal that joins later sees the visible screen
only. A viewer that joins a shell also gets the newest rows above the screen, up to 2,000 of them; rows
and screen together take at most 500,000 bytes, unless the screen alone takes more.

### Warnings

> **Do not press Ctrl+Z in a launched session.** It does not suspend to the shell as it does with
> plain `claude`. It can hang the session or leave the terminal broken, on the host and in a cage.

## Session titles

For a session's title the board shows the name you gave it with Claude Code's `/rename`, else the
title Claude Code makes up for it. With neither, the page says "Untitled session". A rename shows
within a few seconds, and nothing is asked of the session.

The board server finds the session's transcript as `<project>/<sid>.jsonl` under the projects
directory (`~/.claude/projects`, or `AGENT_BOARD_PROJECTS_DIR`), for cage sessions too, because
their transcripts are on the host in the same place. It reads each transcript every 2 seconds, the
last 2 MiB of it the first time and then only what was appended since. A title written long before
the end of a large transcript is therefore not found until it is written again. Only the title is
taken from a transcript: nothing else of it reaches the page or the log, and nothing is stored, so the
titles are read again after a restart.

A transcript that is missing, cannot be read or has a form the board does not know gives no title,
and the board is as before. If an update of Claude Code changes that form, titles stop following
renames and nothing else changes.
