# Notes for changing the board's code

This file is for agents changing the board's code.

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
  session's start and ends the lifeline at its end; the `start-note` entry is described in "The
  start note").
- `board-session-host`: `ProgramSetup` in `host.rs` carries the arguments to the program, and
  whether the session takes `Deliver` messages.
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
- `board-server`: `handlers/events.rs` takes an event, `activity.rs` keeps each session's
  activity in memory, `handlers/board.rs` puts `mirroredItems` and `excerpt` into the payload (not
  into the session route, so not into `agent-board show`), `github.rs` runs `gh`, and
  `pull_request_refresh.rs` is the background task that keeps `prState` and `checks` of open `pr`
  items current.
- `board-server`, typed delivery: `typed_delivery.rs` types what is due into the sessions, one run per
  session, whatever the session is doing. `prompt_turns.rs` lets either one delivery or the pages
  that hold the prompt write to a session, so everything new that types a message takes a turn there
  before it connects.

`finishedAt` and `finishedNote` on a session are what `agent-board finished` says, kept until an
event moves the start of the main turn (`derived_state::begins_turn`); a session write cannot set
them. `finished` means that the session's own part is done: items for the user can still be open.

The facts of dialogs and ended turns are read in one place on each side: `SessionActivity::shown_at`
in the server, `MirroredItems` and `SessionState.shown` on the page.

Only reduced events leave the session: the module doc of `hook_event.rs` lists all that is taken of a
hook's input. Of each tool call that includes the jj workspaces it names, the path of a file it edits
or writes, and a command's text as one line of at most 500 characters; it includes no content of a
file, no text of a plan, and of a command's output only the address of a pull request and the mark
that a jj workspace was entered. The session's timeline file in the private directory holds each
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

Lock order: the lock of the activities (`activity.rs`) is never held across an await and never takes
the board-write lock, so it may be taken while the board-write lock is held, never the other way
round.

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
  request makes an input due, and in the sweep for what becomes due without one.
- A send is recorded before its first byte is written and is never retried, except when the user
  asks to send again.
- A write to an item confirms its input only when the item no longer holds that input. While it does,
  only the message's mark or the user settles it.
- An item set `open` again after its input was sent or confirmed holds no input, so a new tick or
  answer is a new input with its own message.
- A deploy request is typed as a hand-back is, but its mark leaves the row open: the request is held
  until the row's state moves on. Its message holds only the parsed address of the pull request and
  the row's id, never other text of the row or the request.
- A dialog or an ended turn neither starts a delivery nor holds one up, and a submitted prompt with
  marks changes the derived state as any other prompt does.
- Nothing about the session or its terminal is checked before typing. Only the board's own writes are
  ordered (`prompt_turns.rs`): an answer given while the page puts an image into the prompt is typed
  after that image's message. For that, `terminal/release.rs` lets a page's release count only once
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
  `SIZE_ANSWER_LIMIT` (3 s) at most. After that limit the page is told `notYet` in either case.
- `fit` and `release` are the size messages of pages loaded before `wantSize` existed. They pass the
  arbiter by, and are ignored on a connection that has sent `wantSize`.
- Tests type only into stand-ins they started.

## Reports

A report is an item of kind `report`, something a session wrote for the user to read; what a write
of one must hold is checked in `board_core::reports`. Keep these rules:

- An unread report is in the count the page shows for its session and on the icon
  (`waitingCount()`), but never in what is handed back or delivered (`needsYou()`), and it changes no
  session's state.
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

A custom view is a named block of a session's Overview that only some sessions have:
`initiative`, which the server reads, and `deployments`, which sessions write. On the page
`initiative` alone is the session's place Initiative; the other views stand in the place Items, and
only they take part in a search. Views are registered in
`board_core::views`, in the order they are shown in, with the rules for which ones a session declared
and which are drawn. `Locked::view` sends those as `declaredViews` and `views`, each left out when
empty; what a board file stores as `views` is only the declared written views. `link()` carries them
to a session's new id as it does the initiative directory.

The rows of a written view are items: a row of `deployments` is an item of kind `deploy`. Only a
deploy request and the routes in `handlers/deployments.rs` (over `board_core::deployments`) write
them; the route for items refuses them. All share the step after a write, `board_core::item_write`.

On the page `components/custom-view.tsx` draws a view of the place Items as a group
(`ViewGroup` of `components/view-frame.tsx`). Neither knows a view by name. The rows of a read view
are no items: they have no `item`, number or `data-item`, and only the initiative's have
`data-step`, so code that walks the lists' rows must not take each for an item. The page's own
groups of items (`components/items-frame.tsx`) are no registered view. The fold of "Finished" is
kept in memory only; "Completed" is a fold of the view `initiative`, stored like its others.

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

A new route needs its row in the table of kinds of caller (`Route::row` in
`crates/board-server/src/caller_kinds.rs`), which says whom it is for and whether that is enforced.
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
(`web/src/rules/tapped-notice.ts`).

A test never sends a push and never contacts Apple's or Google's push hosts, not even for a plain
request. Tests of the server use `board_server::test_support::PushStandIn` in place of the push
services and the presence signal. The binary has the real sender, so a test that starts it never
makes it send while it holds a subscription.

## Usage

The usage of the user's Claude subscriptions is read from `cswap list --json`, only while
`AGENT_BOARD_USAGE` is on (`board_core::config::UsageSettings`). The server's part is in
`crates/board-server/src/usage/`: the timer and the reading kept in memory (`collector.rs`), one run
of the program (`run.rs`), the parser of its output (`reading.rs`), which accounts' use lately rose
(`activity.rs`), the name an account is shown by (`label.rs`) and the body of `GET /api/usage`
(`answer.rs`). The `usage` command (`crates/board-cli/src/commands/usage.rs`) only asks the server.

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

## Checks

CI runs these on every push to `main` and on pull requests, the Rust tests with `--profile ci`
added. They all pass before a change is pushed. When a task states which checks to run, that wins;
otherwise run them all once at the end of the work, not after each step:

```sh
(cd web && npm ci --ignore-scripts && npm run check && npm run build && npm test)
(cd web && npm run licences && npm audit --omit=dev)
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo nextest run --locked --workspace
cargo test --doc --locked
cargo deny check advisories bans licenses sources
cargo build --locked -p board-cli
(cd web && npm run test:browser)
```

Clippy and every cargo test need the page build first, in each workspace: `web/dist` is not
committed, and `board-server` does not compile without it. A debug build reads `web/dist` from disk,
so build the page again after changing it. The browser suite needs its browser once:
`npx playwright install --only-shell chromium` in `web/`.

While working, run the Rust tests of the crate you changed and of all that depends on it
(`rdeps`), or of that crate alone (`package`):

```sh
cargo nextest run --locked --workspace -E 'rdeps(<crate>)'
cargo nextest run --locked --workspace -E 'package(<crate>)'
```

The full gate is the whole list of checks, once before a push. Test threads, the slow-test limit,
retries and the `ci` profile are set in `.config/nextest.toml`. On a 16-core machine, compile a cold
build with `--build-jobs 12`.

`npm run check` type-checks the TypeScript of `web/`, the tests and the samples of what the server
sends included (see "Tests").

A registered view without a chapter in `docs/custom-views.md` fails a test of `board-core`, a member
of a view module missing there fails `web/tests/unit/view-document.test.js`.

`cargo test --doc` is separate because nextest does not run doc tests. `cargo-nextest` and
`cargo-deny` are not part of the toolchain and may need installing. The page's commands need Node
22.12 or later with npm, and the npm registry; CI runs them in the `page`, `deny` and `browser` jobs,
and builds the page in `rust` too.

`node scripts/page-pictures.mjs --out <directory>`, not part of CI, takes pictures of the page on a
throwaway board of made-up sessions. It runs a built board (`target/debug/agent-board` unless
`--binary` names another) and takes Playwright and its browser from `web/` (`npm ci --ignore-scripts`
and `npx playwright install --only-shell chromium` there). `--help` lists the options; `--serve` only
keeps such a board running and needs no Playwright. Its scenes are taken in the arrangements
`phone` and `desk`, the rails, a starting session and a session without a terminal among them.

`node scripts/press-speed.mjs`, not part of CI either and with the same needs, measures how soon the
page shows a press: on a phone's size with a slowed processor and a delayed network, from the
browser's time stamp of the tap, so including the wait until the page gets the click, to after the
next paint. It prints every time, the medians, their limits and the machine's load, and fails when a
median is over its limit. Run it after a change to how the page draws, on a computer that does little
else.

## Lints

- `unsafe_code` is forbidden, and clippy `pedantic` is on, which `-D warnings` turns into errors.
- `unwrap` and `expect` are denied. `clippy.toml` allows them only inside `#[test]` functions
  and `#[cfg(test)]` code, so an integration test file whose helpers use them starts with
  `#![allow(clippy::expect_used, reason = "...")]`, as most files under `crates/*/tests/` do.
- `rust-toolchain.toml` and `rust-version` in `Cargo.toml` pin the same version; change them together.

## Page and assets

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
  renders, from props unless it stands outside the lists and subscribes (see below); a store is a
  module of `stores/` with its signals, and a row in the table below; a rule module, which needs no
  DOM or network, goes into `rules/` with its test in `web/tests/unit/`; `docs/custom-views.md` says
  how to add a view. The tests are run in `web/`: `npm ci --ignore-scripts`, then `npm run check`,
  `npm run build`, `npm test` and `npm run test:browser`.
- A store is a module of `web/src/stores/` whose signals own one part of the page's state:

  | Store              | What it owns                                                                    |
  | ------------------ | ------------------------------------------------------------------------------- |
  | `addresses.ts`     | the board's addresses and the panel that brings one to a phone                  |
  | `appearance.ts`    | the chosen theme and corners                                                    |
  | `board.ts`         | what was last read from the server about its sessions, and how the reading goes |
  | `drawing.ts`       | what was drawn last, which only the page's own drawing reads                    |
  | `ending.ts`        | ending a session: the confirmation, requests and each session's last failure    |
  | `images.ts`        | the images given to the shown session that are not in its prompt yet            |
  | `layout.ts`        | arrangement, keyboard, panes, handles, the open menu, settings and shortcuts    |
  | `notifications.ts` | the notification switches and the subscription to push notifications            |
  | `remembered.ts`    | what the browser remembers from one visit to the next, and its storage          |
  | `opened.ts`        | the row that is open by itself                                                  |
  | `rows.ts`          | what the user has begun, changed or copied in the rows, and what is asked again |
  | `selection.ts`     | the selected session and what of it is shown                                    |
  | `start-form.ts`    | the form that starts a session, and the starts this page made                   |
  | `tap.ts`           | a tap on a notification: awaited, where it lands and the row it points at       |
  | `terminal.ts`      | the terminal of the open Control view and its connection                        |

  `stores/keyed.ts` is no store: its `put()` and `drop()` change a signal that holds a record by
  key. Keep these rules:
  - Each value has one owner, the store that holds its signal.
  - Plain data is replaced: the signal gets a new value. An opaque record (the open terminal, the
    pending images, the drawn lists and the like, as the store's comment says) is changed in place
    by the modules that work with it, and some are known by their identity.
  - `web/src/start-form.ts` has the requests of the start form and the course of a start, and writes
    only `stores/start-form.ts`. An answer that comes late changes nothing in a form opened since.
  - The browser's storage is reached only through `stores/remembered.ts`.

- The page's frame is `Page` of `components/page.tsx`. `page.tsx` mounts it, which `main.ts` has it
  do before anything looks up or wires an element, and has what other modules ask of it. Its parts
  are the top bar of a phone
  (`phone-bar.tsx`), its bar of places (`places-bar.tsx`), the foot of its sessions list, the session
  menu (`session-menu.tsx` with `end-control.tsx`: a panel in the session's header, a sheet on a
  phone), the sheet of keyboard shortcuts, the sessions column (the start button, `start-button.tsx`; the settings button,
  `settings-button.tsx`; the list, `sessions-list.tsx`; the warnings, `board-warnings.tsx`; side by
  side also the button that closes the column, and in its place when closed the sessions rail,
  `sessions-rail.tsx`, with the warnings folded at the head of `#main-scroll`), the
  board's settings (`board-settings.tsx`, with `appearance-settings.tsx`,
  `notifications-control.tsx` and `this-board.tsx`, which has the addresses, the panel of
  `open-on-phone.tsx` and the way to the shortcuts) in a sheet (`sheet.tsx`, which knows nothing of
  what it shows), the two
  handles (`handle.tsx`), `#main-scroll` (the start form,
  `start-form.tsx` with `directory-browser.tsx`; the note, `note.tsx`; `#app`, `overview.tsx`
  with `items-frame.tsx`, `window-notice.tsx`, `custom-view.tsx` and `initiative-part.tsx`), the
  sheet of the row that is open (`opened-row.tsx` with `opened-item.tsx` and `opened-step.tsx`),
  `#control` (`control-view.tsx`), its bar `#control-bar` (`control-bar.tsx`), and the rail of a
  closed terminal (`terminal-rail.tsx`), all in `components/`. `components/marks.tsx` has
  the marks, counts and notices they share, and `components/grouped-list.tsx` the building stones of
  a list drawn as groups of rows (groups, rows, switches and choices), which the sessions list, the
  settings and the Overview's lists use. `web/src/appearance.ts` alone writes `data-theme` and
  `data-corners` of `<html>` and the colour of the browser's bars (the `theme-color` metas, which
  `index.html` writes). Beside them, `web/src/frame.ts` alone writes the
  attributes, classes and style properties of `.wrap` and says how the page is drawn,
  `web/src/layout.ts` chooses the arrangement, the parts around the terminal and the
  column widths and remembers which panes are closed, `web/src/addresses.ts` reads the board's addresses, `web/src/clipboard.ts` copies
  (`copyText()`) and `web/src/css-values.ts` reads the style sheets' values.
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
    bar, the bar of places, the Overview, the Control view, the Control bar and the rail of a closed
    terminal through `page.tsx`, which also
    draws a single change (such as `setNote()`). These components do not subscribe to signals: a
    redraw waits while the user types or holds the mouse on a control, or the page is hidden
    (`requestRedraw()`). So one of them reads no `signal.value` while rendering.
  - The parts of the board's settings (the appearance, the notifications control and this board's
    addresses, with the panel that brings one to a phone), the warnings and the start form stand
    outside the lists, subscribe to the signals they read and redraw themselves. So does the session
    menu, which follows `LayoutStore.menuOpen`.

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
- `web/src/board-reading.ts` reads the board (`poll()`, `refresh()`) and takes it into the stores
  (`applyBoard()`, whose order of steps matters). `web/src/selected-session.ts` chooses the session on
  screen, follows it to another id and holds what becomes of a starting one; `web/src/address.ts`
  reads what the page's hash names (`rules/fragment.ts`), the item a notification names included.
  `web/src/open-session.ts` goes to a session, a place or the sessions list.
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
  the sessions list is the page.
  `web/src/notices.ts` raises the notifications of a hidden page and opens what one was about, or
  what a tap on a push notification was.
  `web/src/page-keys.ts` has the page's one `keydown` listener on the document: it offers a key to the
  open menus, panels and forms in turn, then to the Overview (`takeOverviewKey()` of
  `cursor.ts`), and last to `pane-scroll.ts`. Escape closes one thing: the session menu, the "Open
  on phone" panel, the settings, the shortcuts, the opened row, then the start form. While the menu,
  the settings, the shortcuts or a row is open no other key is taken. `n` starts a session or moves
  the focus into an open form, `?` opens the shortcuts (not on a phone), and `1`, `2` and `3` go to the places Items,
  Initiative and Control, where the session has them; beside the Overview `3` moves the focus to the
  terminal. Side by side, `[` closes and opens the sessions and `]` the Control view, also while the
  focus is in the Control view, except in a field and the terminal.
  `web/src/pane-scroll.ts` scrolls `#page-pane` where the browser does not: by the scroll keys while
  nothing has the focus or a button of the phone's bars or of the list's foot has it (Space and Enter
  press that button), also by Ctrl+Home, Ctrl+End and Meta with the up and down arrows, and by the
  wheel over those bars. A press on the session's name in the top bar scrolls it to the top. It does
  nothing while the start form, the settings, the shortcuts or the session menu is open.
  `web/src/passing-time.ts` has the page's 30-second timer.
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
- `tokens.css` follows the system's scheme, and `data-theme` on `<html>` wins over it; a
  `color-scheme` meta before the stylesheet in `index.html` names both. Every corner is one of four
  tokens, `--r` (a surface), `--r-s` (a control or a box inside one), `--r-x` (a small label or a
  bar) and `--r-pill` (the message field, its send button and a switch), which
  `data-corners="square"` makes zero; `--radius-round` is for what is round either way, such as a
  count and the box of a phase's number. Sizes for a finger go by
  `pointer: coarse` alone, at any window size; only the terminal's text size goes by the window.
  `--needs`, the amber, fills only what waits for the user. `web/tests/unit/page-contrast.test.js`
  holds the pairs of text and ground in use at a contrast of at least 4.5:1, and the marks that carry
  a state and the edges of controls at 3:1. The lowest text pair has 4.94:1 in light and 4.62:1 in
  dark. The amber is too pale for 3:1 in light, so the square of a session that waits has an edge in
  `--needs-edge`, which holds it.
- `npm run build` in `web/` makes `web/dist`: `index.html`, the files of `web/public/` at its root,
  and one script and one stylesheet with a content hash in their names under `assets/`. The server
  serves every file of it under its name, `/` being `index.html`, so a new file needs no line there.
  `crates/board-server/src/assets.rs` embeds the directory (release builds; debug builds read it from
  disk) and gives a file its content type by its extension. A new extension needs a line in
  `content_type()` there and in the table of `crates/board-server/tests/it/page.rs`.
- `storage-carry-over.ts` copies what the browser stored under the keys of the page's earlier name
  to the present keys, once in each browser.
- `terminal-queue.ts` is the page's ordered queue of the terminal WebSocket's frames. Anything that
  reacts to a terminal frame goes through it.
- `terminal-size.ts` holds the page's side of the terminal size: the arithmetic that turns the
  room the terminal has into a size (`room()` from the page's measures, `fit()` from the room; the
  room has no minimum height in pixels, only the floors of `fit()`: 5 rows, and 60 columns unless
  the caller asks for more, as `terminal-room.ts` does side by side, for 80 (`leastColumns()`);
  `leastHeight()` is the height on screen of those fewest rows), and the
  rules of when the page takes the size and gives it up, with their timings. It decides nothing about
  other pages: it says what it wants (`wantSize`) and believes the latest `sizeFact`. Until the first
  fact of a connection, which a server that tells facts sends before the first catch-up ends, it
  uses `fit` and `release` and goes by the `size` and `responder` frames. An adjustment of a
  handle (one drag, one run of its key presses or one reset) asks for no size while it lasts and for
  at most one at its end (`adjustmentStarted()`, `adjustmentEnded()`, `adjustmentCut()`).
- `page-layout.ts` holds the page's layout rules: how the window is
  arranged (`arrangement()`: `desk`, the side-by-side layout, from 900 px of width, by touch as
  with a mouse, and `phone` below or where the safe areas at the sides leave no room for the rail of
  the sessions, the narrowest Overview and the narrowest Control view), which panes are shown and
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
  `wheelScroll()`) and which keys press a focused button instead (`pressesButton()`), whether the on-screen keyboard is open (`keyboardOpen()` for one measure,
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
  `#page-pane`. The document does not scroll.
  `scrollerOf()` of `place.ts` is the only code that names what scrolls a view: take
  `overviewScroller()` and `areaSeen()` (that element's box), never the
  window's scroll. `#page-pane` stands around the sessions column, the handle and the workspace and
  has a box only in `phone` (`display: contents` otherwise). There `.wrap` is the page frame, fixed
  in the window with the top bar at its head, the pane below and at the lower edge the bar of places
  or the foot of the sessions list; the start form that opens over the page is placed inside the
  frame, below the top bar; the settings, shortcuts, session menu and opened row are sheets. The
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
  values late or without an event. The keyboard is open for the session (the message box
  or the terminal) or for the page (any other text field): `keyboardUse()`, held in
  `LayoutStore.keyboardUse` and as `data-keyboard` on `.wrap`. In `phone` only the session's use
  changes the parts around the terminal and resizes it, and either use takes the bar of places
  away. On a touch screen with panes either use does, as the keyboard takes from the height of all
  of them: the class `low-panes` of `.wrap` takes the bars of all panes away together where little
  is left, the key row shows only while the Control pane has the focus
  (`LayoutStore.controlFocused`), and what is read in the Overview keeps its place (`keepPlace()`).
  On a touch screen a focused field of the page is
  scrolled to the centre, of its own pane where there are panes, at every step of the keyboard
  until the reader scrolls, and no input sticks to the pane's edge over it. With a coarse pointer what is pressed as a whole (buttons,
  summaries, labels of checkboxes and radios, the phone's bar and the bar of places) is not selected
  by a long press, and what is read is, an item's title in the label of its checkbox included.
  `phone` drops the columns' boxes with
  `display: contents` and orders their parts with `order`. There the page has two levels:
  the sessions list, a page of its own (`listInSight()` of `sessions.ts`) drawn by the component
  that draws the list at the side, and above it the session with its places, which the bar of places
  switches; elsewhere a switch in the session's header does (`place-switch.tsx`). `components/page.tsx`
  renders the start button at the foot of the list's page, at the head of the list or in the
  sessions rail, and the session
  menu, which both arrangements have, so each exists once. In the Control view alone `#app` stays, because it holds the header.
  In `desk` the user can close the sessions pane and the Control pane, each to a rail 48 px wide
  and for every session (`closeSessions()`, `closeControlView()` and `readClosedPanes()` of
  `layout.ts`, `closed` or no key at all under `agent-board.sessions-pane` and
  `agent-board.terminal`). `#sessions-rail` (`components/sessions-rail.tsx`, by the rules of
  `sessions-rail.ts`) then stands in the place of the list, or `#terminal-rail`
  (`components/terminal-rail.tsx`) in the place of `#control`, with `data-view` `overview` and the
  Overview centred in its pane, at most `--measure-alone` wide. Where the window lacks the room for
  all three panes and neither is closed, the sessions show as their rail and nothing is stored;
  opening them there stores the terminal as closed. A session without a terminal has no Control
  pane and no rail of it. A session started from the page opens the Control pane
  (`openControlPane()`). Closing it goes through `showControl(null)`, like leaving the view, and
  `messageLeft` of `stores/terminal.ts` keeps the text and the pending images. In `phone` nothing
  closes, and what is stored is left as it is.
  It also holds the rule of the split, the Overview's share of the width it has with the Control
  pane, which the divider sets (`halves()`, `readSplit()`, `splitText()`, `overviewWidth()`): the
  Overview is from 380 px to 500 px wide, from a window of 1300 px to 560 px, and leaves the
  Control pane its least (`leastControlWidth()`: 375 px, or what 80 columns take where that is
  less). Without a split it is as wide as it gets without the terminal being scaled down for it,
  and a limit never rewrites the stored split. It holds the divider's keys
  too (`dividerKey()`: Left and Right move it by 16 px, with Shift by 80 px, Home and End go to the
  limits, Enter resets; a double click resets as well). The page keeps the split in `localStorage`
  under `agent-board.split`. The sessions pane has a handle of its own, with the same keys
  (`sessionsRoom()`, `sessionsWidth()`, `sessionsKey()`), in `desk` while it is no rail; it is
  236 px by default, 264 px from a window of 1300 px, and from 184 to 360 px, and its width is kept
  in whole px under `agent-board.sessions`. `SESSIONS_HANDLE` and `DIVIDER` in `layout.ts` hold what
  differs between the two, and the pointer, key and adjustment code of `components/handle.tsx` serves
  both. Whether all three panes fit (`allPanesFit()`) goes by the default sessions width, so no
  drag closes a pane; the terminal frame's side margins (`--term-inset`) are part of what 80
  columns take. `sizeColumns()` sets `--sessions-width` and `--main-width` on `.wrap` only where
  the width in use differs from the style sheet's own. The content of the Overview must hold at
  380 px in a wide window.
- `session-follow.ts` holds the rule by which a page follows a session to
  its new `sid` after `/clear` or a resume: which `sid` the page wants, where `moved` (the top-level
  object of `GET /api/board`, old `sid` to new `sid`) leads, whether a kept board without its link is
  followed, and when to hold the terminal during the gap between the old session's end and the new
  one's start. `terminalSwitch()` says what a replacing terminal takes over from the one on screen:
  the session size, only if it was in that terminal, the focus, and whether the message box keeps what
  it holds. `itemPlace()` finds the item a row's input is for, or says that its session or item is
  gone; it never follows `moved`, since items stay under the old `sid`. The server only remembers the moves; the link stays in the board file, and
  `moved` decides nothing but where a page looks.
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
  its group (Waiting for you, Running or Ended), its mark and its second line: the words, the time
  that follows them and, on a row with a count, the state that may end the line. Reports alone do not put a session into "Waiting for you". `sessionRows()` of
  `sessions.ts` puts the rows group by group, the order the list draws and the keys for the previous
  and next session follow, and `otherSessionsWaiting()` counts its rows of the group "Waiting for
  you", without the selected session, for the phone's back arrow.
- `session-state.ts` holds the one rule for the state of a session and for
  what the header and the phone's bar show of it, which `session-groups.ts` draws on for its row:
  the first state that applies, its texts, the count, the one trouble sign, since when and the
  "now" line (`derivedNow` while Claude works, else the `finishedNote` of finished work). "Finished"
  is told only by `finishedAt`. It exports `shown()` and `stateWords()` and reads no DOM or clock;
  `sessions.ts`, which holds what the stores say of the sessions, gathers its facts in one place
  (`sessionShown()`), and the page only draws. Time alone can make a session quiet, so the page's
  30-second timer redraws when a tab's state changed (`sessionStatesChanged()` of `page.tsx`).
  `derivedNow` can hold a tool call's words, so it is inserted as text. The page shows no `excerpt`,
  though the server sends it.
- The drawings are in `drawings.ts`, and the classes and words of a count and a notice in
  `marks.ts`. `components/marks.tsx` has their JSX forms and the state mark, which
  `rules/row-marks.ts` chooses.
- `mirrored-items.ts` holds the page's rules on the `mirroredItems` of a
  session: which are open or just ended (`open()`, `listed()`), what a row shows of one (`lines()`),
  its one line for a notification (`summary()`) and what the search looks through (`searchText()`).
  No field is taken to be well formed, and every text is inserted as text. No other code reads
  `session.mirroredItems`. Open ones count with what waits for the user in what the page shows
  (`waitingCount()`), never in what is handed back or delivered (`needsYou()`).
- `notification-rules.ts` holds the rules of which browser notifications
  are due, in four kinds: items that need the user, reports to read, a blocked session and an ended
  turn. A notification of reports has titles only, never a body. `input()`
  makes what `notices()` takes from a session of `GET /api/board` and its stored items. The server
  makes the same notices in Rust (`crates/board-core/src/notices.rs`), and the cases in
  `web/tests/fixtures/notices/` hold both together: change one side with the other and the cases.
  Both list a session's items by `order`, then by how long they have waited (`createdAt`, which the
  board sets), and give a notification about items the `item` a click opens at, the one that has
  waited longest.
  It gives the `notices` of a board with the keys the shared record knows them by (`notices()`), what
  one poll leads to (`poll()`), what is left to raise after the settle time (`settle()`), and the title, body,
  tag and view of one (`shown()`). It touches no storage, timer or clock: the record and the times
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
- `web/public/service-worker.js` has two jobs: it shows the notification of a push, and on a tap it
  focuses the board and tells it the session and the item, or opens a window. It keeps no cache and
  has no `fetch` handler. It shows something for every push, also for one it cannot read, as a
  browser may withdraw the permission of a worker that does not. It is served at the root under this
  fixed name, which installed devices have registered and which gives it the page's scope.
- `web/public/manifest.webmanifest`, served at the root too, makes a board added to the Home Screen from a secure
  address an app of its own.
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
  device or the owner. The page shows it in that session's place Items, after "To read"; a
  starting session shows none. The reply of `POST /api/start` still has `warning`, which the page
  does not read.
- A starting session has the Control view, with no place switch or message box: alone in `phone`, and
  in `desk` beside the Overview pane, which holds the session's head over one sentence that says it
  is starting. The page never sends anything to the terminal by itself (no Enter, message, start-form text
  or page shortcut) and never moves the focus into it: what the program asks there may be a
  folder-trust question. Only what the user types or presses on the key row reaches it.
- `search-field.ts` says when the search field is there: while the session has an item, a view has
  rows a search could find, or the field holds text or has the focus.
- `tapped-notice.ts` says where a tap on a notification takes the reader (`landingOf()`): to its item
  if that still waits, or is a report still to be read, and is on the page, which then opens, else
  to the top of the lists, and nowhere once the reader has scrolled or typed.
- `places.ts` says which places a session has (Items, Initiative, Control), where the reader lands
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
  what became of an answer on an item, and `requestDelivery()` of a requested deployment; whatever
  shows that reads it and not the item's delivery
  fields. `tick()` says what marking an action done or not done asks of the server, and
  `askedAgain()` of `item-groups.ts` whether the session has taken that back. A stored item is not
  taken to be well formed. Which `commands` the server accepts is `board_core::commands`.
- `list-update.ts` holds the rules by which the Overview's lists change while they are on
  screen: the `steps` that turn one keyed list into another (`steps()`), the `mark`,
  a string of all a row is drawn from (`rowMark()`), the rows in sight, found by measuring as few as
  can be (`rowsInArea()`), the row whose place says how far the page
  shifted (`lookedAt()`) and the `correction`, the one scroll by a difference after an update
  (`correction()`, `restAfter()`). `list-outline.ts` holds the outline of the lists, their parts and
  the rows in them: which rows are not folded away (`openRowsOf()`) and the steps between two
  outlines (`stepsBetween()`).
- `read-reports.ts` holds what the page keeps of a read report whose body it fetched, until the
  session writes the report again; `web/src/report-bodies.ts` does the fetching and
  `components/report-body.tsx` draws the body.
- `initiative-section.ts` holds the rules of the initiative: which shapes of a session's
  `initiative` and of its plan the page knows, the four groups and their order (from the server's
  `ended` and `waitsFor` and from `step-sentences.ts`; the rows' keys keep the file's order) and the
  rows. `initiative-step.ts` says what is told of one phase or task opened by itself. `ended` may be
  an estimate and is never shown. `web/src/views/initiative.ts` draws from these rules. The plan's
  texts come from files, so they are inserted as text. A plan's pull request address may be `http`,
  which `safeUrl` refuses, so what shows it carries its own `href`.
- `time-ago.ts` holds the words for how long ago a time was (`ago()`) and for how long something took
  (`duration()`, finer on purpose).
- `web/src/views.ts` holds the page's rules for custom views, the blocks of the Overview that
  only some sessions have: the registry of view modules, which of them a session draws (`compose()`),
  the words they add to its title (`labels()`), the rows of a view with its head first, as they are
  now or in a search (`framed()`), the mark of a view's row (`rowMark()`) and the memory of folds,
  also as several tabs share it (`mergedFolds()`).
- The Overview's lists are groups of rows (`ListGroup` of `components/grouped-list.tsx`), and
  "Finished" and "Completed" are each a folded end of groups (`FoldedEnd`). A view module makes a
  group with `tools.group`, never with `tools.row`. The number beside a group's name is plain; only a
  number of what needs the user, which in a session's count takes in its unread reports, is the amber
  `Count`. `rules/item-groups.ts` decides the groups of items, `rules/view-head.ts` the head of a
  view, and `rules/row-lines.ts` and `rules/row-marks.ts` a row's second line and mark.
- A press on a row of an item, a phase or a task opens it by itself in a sheet, which
  `web/src/sheet-place.ts` keeps in the Overview's pane in a window wider than 700 px.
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
  stay the same whether they stand under or beside one another. `main-initiative` has the
  initiative alone, and the place that is out of sight stays as it was drawn last (`PlaceContent`
  of `components/overview.tsx`). `main-items` has, in this order whatever waits: "Needs you",
  "To read", the notice of the start, "Pull requests, in merge order", the custom views, "Waiting on
  others", the folded "Finished" and "Archive session".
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
  afterwards, are measured before the change. A press on "Finished" goes to
  `changeFinishedFold()` of `folds.ts` and one on "Completed" to its `changeFold()`, whose redraw
  opens or closes it, so that the button is seen before. Which rows are not folded away follows from
  the lists that are drawn (`openRows()`), for `markCursor()` too. The user's own opening of the
  start form does not go through it.
  At its very top and end the page does what every web page does, on purpose:
  there is no correction at the top, and what the end of the page leaves of one is dropped, so a
  header moves down where folding leaves the page too short to be scrolled as far as before.
  `startAtTop()` goes to the top when another session comes on screen; lists that were off the page
  meanwhile go back to where `leave()` found them.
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
  lists that family after `var(--font-mono)`. Never edit or reformat the font, keep `jj fix`
  away from it, and check the checksums in `vendor/nerd-fonts/README.md` after a commit. To update
  it, fetch the release asset with
  `gh release download <version> -R ryanoasis/nerd-fonts -p NerdFontsSymbolsOnly.tar.xz`, extract
  only the `.ttf`, `LICENSE` and `README.md`, copy the font and licence with `cp`, and update the
  version, checksums and the licence table of the glyph sets in that README. The font is 2.6 MB, over
  jj's default size limit for new files: `jj --config snapshot.max-new-file-size=<bytes>` lets one
  command snapshot it.
- `vendor/nerd-fonts-2/` holds a subset of the symbols font of Nerd Fonts 2.3.3, U+F534 to U+F8FF,
  from Material Design Icons, for the symbols the older Nerd Fonts 2 had there. It is served and
  declared like the font above, as `/symbols-v2.ttf` and "Symbols Nerd Font 2 Mono", which
  `--terminal-font` lists last; its notices are at `/symbols-v2-licences.txt`
  (`web/public/symbols-v2-licences.txt`, a link). Never edit or reformat it either; its README has
  the checksums and how it is made.
- Caching: the files under `assets/`, whose names change with their content, are sent with
  `Cache-Control: public, max-age=31536000, immutable`; `/symbols.ttf` and `/symbols-v2.ttf` with an
  `ETag` of their content and `Cache-Control: no-cache`, and an empty 304 answers a matching
  `If-None-Match`; every other response is `Cache-Control: no-store`.

## Tests

- Unit tests sit in the modules they test. Integration tests run the real binary, mostly through
  `Board` in `crates/board-cli/tests/it/common/` (`crates/board-cli/tests/it/serve.rs` has its own
  `Server`), or the application in process through `Harness` in
  `crates/board-server/tests/it/common/mod.rs`. Start servers in new integration tests through these
  rather than by hand, so they stay isolated.
- A new integration test is a module of its crate's one test binary (`tests/it/main.rs`, in
  `board-session-host` still `tests/snapshot.rs`), never a binary of its own.
- Run the Rust tests with nextest, not `cargo test`: it gives each test a process of its own,
  which tests count on (the server's captured log is one buffer per process).
- No real sleep where a test can wait for an event or hand the code a duration.
- No retry except as `.config/nextest.toml` describes. A red CI run is a finding, not noise.
- `/bin/sh` is dash on CI, so scripts in tests keep to POSIX.
- Agents and tests never open a real window and never reach a real window manager or the real user
  manager, the cage's display broker included. Never run the real `systemctl`, `systemd-run`,
  `umbriel` or a terminal emulator, not even to look. The tests of starting a session from the page
  use the fake desktop in `crates/board-cli/tests/it/pty/desktop.rs` (stand-ins for those four, and a
  window manager in the test) on a `PATH` of stand-ins only, with no display variables
  (`WAYLAND_DISPLAY`, `DISPLAY`, `UMBRIEL_SOCKET`) in the environment.
  What umbriel 1.1.0 answered with every monitor powered off is recorded in
  `crates/board-desktop/fixtures/powered-off/` (exported through `test_support::powered_off`), and
  that fake desktop can play it: `Desktop::powered_off_as_recorded`. It can also keep a window
  focused in the dark (`Desktop::keep_focus_in_the_dark`), which a spawned window then takes over.
- The start tests are `crates/board-cli/tests/it/start.rs` (end to end), `start_command.rs` (the
  terminal command and the requests that place the window), `start_failures.rs` (every failure and
  the desktop returned after it), `start_endpoints.rs` (the start signal, the directories, the
  started session, recent directories and the event log, and the tests of the fake desktop itself,
  `mod stand_in`) and `start_screens_off.rs` (a start while the monitors are powered off: the
  waiting window and its warning, the keyboard given back to the window that had it, a refused
  spawn, a window that never appears, a window put on a workspace after all, the fallback for a
  powered-off session output). `start_starting.rs` covers a
  starting session end to end (listed, answered over its terminal by name and followed once it
  registers, ended by name or by its program before it registers, the size kept, invalid names), and
  `start_starting_edges.rs` its edges (live only once the lifeline is held, a desk launch under the
  same name, a failed start, a server restart, a session host that takes no connection, names never
  started, the `Host` and origin checks); both share `pty/asking.rs`, a started session whose program
  asks before it reports itself. The umbriel client and the placement are in `crates/board-desktop`,
  whose `test-support` feature exports the umbriel stub.
- Tests never reach the real `gh`: a board server reads the pull requests on its boards with it,
  and test boards hold pull request addresses. `Harness` gives the server a `gh` that does not exist
  (`Harness::with_pull_request_refresh` takes a stand-in), and every process of a test that is or
  may start a server has a stand-in first on its `PATH` (`write_failing_programs` of
  `crates/board-cli/tests/it/common/`) or a `PATH` without any `gh`.
- A public address a test listens on comes from a documentation range (`203.0.113.x`,
  `2001:db8::`).
- The name check runs whenever the machine has a local name, which the binary takes from the kernel
  host name, and sends to the real mDNS group (`224.0.0.251:5353`) from every listening private,
  non-loopback IPv4 listen address; nothing in the environment disables or redirects it. An
  in-process test that gives the config a local name (`with_local_name`) must use
  `unanswered_name_check()` or `StandInResponder` from the server harness; a test that runs the
  binary must not listen on a private IPv4 address that is up on the machine.
- The terminal WebSocket is tested black-box through `crates/board-cli/tests/it/pty/linked.rs` (linked
  sessions with a real board server) and `pty/control_view.rs` (a page client), and in process
  through `Harness::serve` in `crates/board-server/tests/it/common/mod.rs`. A test that opens a
  WebSocket sends an `Origin` the board accepts, because the handshake refuses any other.
- Typed delivery is tested in `crates/board-server/tests/it/typed_delivery.rs` (in process, with sockets
  that play session hosts) and `crates/board-cli/tests/it/typed_delivery.rs` (real session hosts).
- The hand-over of the session size is tested in `crates/board-cli/tests/it/viewers.rs` (session hosts
  and their viewers) and `crates/board-cli/tests/it/control_view.rs` (a page through a real board
  server). The 5-second wait before a gone page's size is handed over is real time in those tests.
- The relay's loop (keepalive pings, the silence limit, and not counting silence while the session
  host does not read) is tested in `crates/board-server/src/terminal/relay.rs` with a stand-in page,
  and short timings handed to the loop; there is no setting for the timings. So are the wait for the
  session host after a page went or fell behind, its limits, and the wait for an older connection. The
  whole way, with a real session host, is
  `takes_an_answer_only_after_all_a_page_sent_that_closed_at_once` in
  `crates/board-cli/tests/it/typed_delivery.rs`. The frozen-page tests in
  `crates/board-cli/tests/it/control_view.rs` use the real 6-second limit and the real 5-second wait.
- Tests keep images in a temporary state directory, never under the real `~/.claude`, and never
  read or write the clipboard.
- `cleanup` and the server's start delete. Every test that starts the binary sets
  `AGENT_BOARD_STATE`, `AGENT_BOARD_PORT`, `AGENT_BOARD_RUNTIME_DIR`,
  `AGENT_BOARD_PROJECTS_DIR` and `AGENT_BOARD_PRIVATE_DIR` below a temporary root, and `HOME` to
  a temporary directory, and checks
  its directories with the assertions of `crates/board-cli/tests/it/common/temporary.rs`: a cleared
  environment alone would leave the binary free to delete the user's data.
- `tests/support.py` serves `deploy-watch`'s tests only; do not add board tests to it. It gives each
  server a temporary private directory and a runtime directory, and calls the board as each kind of
  caller: `sb` with the session key of a stand-in session (the real launcher with a stand-in
  `claude`), `request_deploy` with the device token of a device it pairs over the owner's channel.
- `web/tests/unit/` holds the Vitest tests, `.test.ts` or `.test.js`, of the page's logic that needs
  no browser (`terminal-queue.ts` against xterm.js itself), with their data in
  `web/tests/fixtures/`. `page-build.test.js` reads `web/dist`, so build the page before `npm test`.
  New page logic that needs no browser gets its test there.
- `web/tests/fixtures/payloads/` holds samples of what the server sends, made in process by
  `crates/board-server/tests/it/samples.rs`. They hold the server and `payloads.ts` together: that
  test fails when an answer differs from its file, and each file has to fit its type. To write them
  again, after a change that is meant:

  ```sh
  WRITE_PAYLOAD_SAMPLES=1 cargo nextest run --locked --workspace -E 'package(board-server) and test(samples)'
  ```

  `npm run check` then tells which type has to follow. CI never sets the variable. The samples hold
  made-up data only.

- `web/tests/unit/terminal-size-session.ts` and `terminal-size-model.ts` are a model of a session with
  several pages, desktop terminals, relays and a session host, in which every message waits at every
  hop. `terminal-size-arbiter.ts` is the rule of `size_arbiter.rs` in TypeScript: change both
  together. The unit tests run the page's real rule in the model over few seeds; after a change to
  either rule or to the model, search more, in `web/`:

  ```sh
  node tests/simulate-terminal-size.ts                        # 200,000 seeds of every setup, minutes
  node tests/simulate-terminal-size.ts arbiter <setup> <seed> # one seed, with its shortest steps
  ```

- `web/tests/fixtures/terminal-size-sessions.json` holds sessions recorded from that model. The tests
  of `size_arbiter.rs`, of the relay and of the session host replay them, which holds the Rust rule
  and the model together. To write them again, after a change that is meant, in `web/`:

  ```sh
  WRITE_TERMINAL_SIZE_SESSIONS=1 npx vitest run tests/unit/terminal-size-recording.test.ts
  ```

- `web/tests/browser/` is the browser suite (`npm run test:browser`, Chromium only), which CI runs:
  the built page on a throwaway board of made-up sessions (`scripts/lib/throwaway-board.mjs`, which
  the scripts of `scripts/` use too), with a scripted stand-in for the terminal's WebSocket. For several
  pages on one session, `openPage` opens each and `support/shared-session.ts` stands in for the
  session, with the arbiter and the session host of the size model behind it. The suite has no
  sleeps, retries or picture comparison, and is kept under 2 minutes and 15 seconds with four
  workers: a level above the sessions, a history and a menu in every arrangement are new behaviour,
  and the only cuts left would drop coverage. It runs
  `target/debug/agent-board`, or the binary that `BROWSER_SUITE_BINARY` names. A case runs on a desk
  and on a phone. One tagged `@any-size` runs at the desk alone, and the tag promises that neither its
  steps nor its assertions need layout, size, touch or the state of the keyboard, and that the code
  it covers has no branch on them. `web/tests/browser/panes.spec.ts` holds the side-by-side panes,
  their rails and the on-screen keyboard in them.
- `web/tests/browser/third-view.spec.ts` builds the page with one more, made-up view
  (`web/tests/fixtures/third-view/`, named by `BOARD_EXTRA_VIEWS`) and proves that a further view
  needs no layout code.
- Session-host tests run the real binary with stand-in programs on a real pseudo-terminal, through
  the support in `crates/board-cli/tests/it/pty/`. They give the control sockets a temporary runtime
  directory through `AGENT_BOARD_RUNTIME_DIR` (keep it short: a socket path is limited to 107
  bytes), never the real `$XDG_RUNTIME_DIR`. Never run real `claude`, `claude-cage` or `podman`
  through the session host: a test's `PATH` holds refusing stand-ins of those three names and of
  `gh` (they only record that they ran and exit 99), followed by the system directories, where a
  real `podman` and `gh` may be. A test that needs `podman` replaces the stand-in with
  `Sandbox::stand_in`.
- The `kill` tests are in `crates/board-cli/tests/it/kill.rs`, `kill_outcomes.rs` and `kill_cage.rs`.
  Tests of the ending itself shorten its waits by calling `end_session` with short `EndTimings`, or
  `end_session_by_force` with short `ForceTimings` too; there is no setting, option or environment
  variable for the timings, so the command runs with the real ones.
- `kill --force` signals a session host. Which process it may signal is decided in
  `crates/board-session-host/src/end/session_host.rs` alone, and its tests signal only processes
  they started, in a temporary runtime directory.
- The tests of the endpoint that ends a session (`POST /api/sessions/<sid>/ending`) are in
  `crates/board-server/tests/it/session_ending.rs` (in process) and
  `crates/board-cli/tests/it/end_session.rs` (real session hosts). The board server of a `LinkedWorld`
  gets the sandbox's `PATH`, so the `podman` it finds is the sandbox's stand-in. That server is the
  binary, with the default timings, so a test of the forced stage there takes the 10-second grace
  period. An in-process test hands the server shorter waits with
  `Harness::with_session_host_timings`.
- `crates/board-cli/tests/it/pty/peer.rs` has the peers of a session host's control socket: `Peer` (a
  viewer, listing or control client speaking the protocol through the library), `RawClient` (raw
  frames, for what the library's messages cannot say) and `FakeSessionHost` (a stand-in for a session
  host of another protocol version). A fake session host must take its name claim like the real one,
  or the commands would not see it. The stand-in programs and the sandbox are in
  `crates/board-cli/tests/it/pty/mod.rs`.
- A board server started by a test finds session hosts only in the runtime directory the test gives
  it (`AGENT_BOARD_RUNTIME_DIR`); the test support clears the environment, so it never sees the
  real `$XDG_RUNTIME_DIR`. The linking tests are in `crates/board-cli/tests/it/linking.rs`; they also
  cover releasing the session id that loses a link, each holding a real lifeline: the `lifeline`
  subcommand following a `sleep` the test started.
- No test may depend on a `claude` or `CLAUDE_PID` above the test run, because `event` looks at the
  processes above it. End-to-end tests that run the real `event` use `Board::sb_detached`, or
  `Board::sb_detached_under` below stand-in `claude` processes
  (`crates/board-cli/tests/it/common/mod.rs`), which start it through `setsid -f` so its ancestors are
  not the test run's. Before every push run the full suite detached and without `CLAUDE_PID`:
  `setsid -f env -u CLAUDE_PID sh -c 'cargo nextest run --locked --workspace > <log> 2>&1; echo "exit $?" >> <log>'`
- Tests never read the real `~/.claude`, including `~/.claude/projects`. The projects directory
  (`AGENT_BOARD_PROJECTS_DIR`) in a test is a temporary one: `Harness` and the `Config` literals set
  it, and `Board` runs with a temporary `HOME`. Transcripts are fabricated, never copied from a real
  session.
- A test that kills a session host to exercise the terminal guard kills it by its own pid only, never
  by name or pattern.
- Snapshot accuracy tests (`crates/board-session-host/tests/snapshot.rs`) replay the synthetic
  recordings in `crates/board-session-host/tests/recordings/`. Never commit the recording of a real
  session: it holds what the user and the agent typed and printed.
- The texts of `--help` are pinned by `insta` snapshots in `crates/board-cli/tests/it/help.rs`; change
  them in `crates/board-cli/src/commands/help.rs` and review the snapshot diff. The help of `item`,
  `show`, `done` and `finished` is the reference a session writes by: keep it in step with what the
  server accepts.
