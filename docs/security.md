# Security

The board does not require a credential yet: [pairing a device](phone-and-network.md#pairing-and-callers) is optional,
and [a device token protects little](#what-a-device-token-protects) until it does. It speaks plain HTTP with no TLS, though [`tailscale
serve`](phone-and-network.md#over-tailscale-serve) can put https in front of it. Whoever can reach the board can read
every session's board (titles, items and answers), answer decisions, tick actions as done, send
[messages](items.md#a-message-from-the-reading-view) into sessions, archive sessions, queue
[deployments](deploys.md), give the hub your signals, call deployments off, and start or accept a
deploy hub. An answer or a tick is also typed
into a session with the hook set as a message (see
[Answers from the page](items.md#answers-from-the-page)), which allows no more than the Control view already
does; they can also close an open decision. Titles from Claude Code (the names you give with
`/rename` and Claude Code's automatic titles) appear on the board too, read from the transcripts.
Through the Control view they can also watch the terminal of every controllable
session, host sessions included, and type into it: a host session runs what they type as you, on the
host. A process in a cage that can reach the board can do the same.

They can also end any controllable session, host sessions included, with `POST
/api/sessions/<sid>/ending` (the page's End session control): the program is asked to
terminate and then killed, and for a cage session the container is removed, without anyone being
asked anything and without any unsaved work being saved. Like every endpoint that writes, it takes
only JSON and goes through the `Host` header check, which keep web pages out and nothing else.

The routes that start, resume, pause, silence and tag sessions, and the one that sends a message
(`POST /api/sessions/<sid>/messages`), refuse a caller that shows a session
key, with 403 "this is not for a session". Until every request needs a credential, they serve a caller
that shows none, like everywhere on the port: any program on the PC, a session in a cage, a device
on a network the board listens on. So a program in a session that leaves its key out is served too.
What the routes that [pause and silence sessions](control-view.md#pausing-and-silencing-a-session) add: a fixed
message can be typed into any session that can be paused, though ending one is open today already;
and, new in kind, a session can silence itself or another session, which shows in the events log and
stops that session's push notifications until you end the silence. Neither takes a word of the
message. The message route does: whatever text it is given, up to 100,000 bytes, is typed into a
session that takes typed messages, which the Control view allows already.

`POST /api/cleanup` (see [Cleaning up](updating.md#cleaning-up)) lists and removes what the board keeps for dead
sessions and its leftovers, and nothing else. It is answered over the owner's channel only; on the
port it gets 403.

They can also start sessions: `POST /api/start` starts a session on the machine the board runs on
(see [Starting a session from the page](starting-sessions.md)), in any directory they
name, with any prompt. A host session runs as you, on the host, and a cage session in agent-cage.
Nothing asks you first. With a window, it appears on your screen; [without
one](starting-sessions.md#starting-without-a-window), which the request can ask for, nothing shows there. A tailnet
listener is included: every device in the tailnet can do it. The same holds for a [resumed
start](starting-sessions.md#starting-an-ended-session-again), which starts an ended session in its own directory, as the
board recorded it, with no prompt. Both refuse a caller that shows a session key, as above, and so
does `POST /api/sessions/<sid>/window`, which opens a window for a running session.

A session started this way can be reached by its name before it registers, when it has no `sid`:
`GET /api/start/<name>/terminal` (a WebSocket) watches and types into its terminal, and `POST
/api/start/<name>/ending` ends it; `GET /api/board` lists its name and directory. Both work only for
sessions the board server itself started and only until they register; after that they answer 409
with the `sid`, though a connection to the terminal that is already open stays open. Nothing started
from a desk terminal becomes reachable by name. Like most of the board, they ask for no credential.

They can also give images to controllable sessions: `POST /api/sessions/<sid>/images` stores an image
in the state directory and answers its path, with no credential either. Like every endpoint that
writes, it takes only JSON and goes through the `Host` header check. What bounds it: an image is at
most 5 MiB and must begin as a PNG, JPEG, GIF or WebP does, whatever it is called; the server chooses
the file's name, so nothing in a request becomes part of a path; and the images directory holds at
most 20 images a session host and 200 MiB, so someone who sends many can push older ones out.

With the state directory under `~/.claude`, as by default, or under a cage work root, every cage can
read all the images, whichever session they were given to. A photo sent as it is keeps its metadata,
such as the place and time it was taken; one the page had to make smaller does not. Each image taken
is recorded in the event log as `image_taken`, with the `session`, the session host's `name`, the
`file` name, the `type`, the `bytes` and, when known, the `remote` address of the requester.

They can also make the server read from any directory on the host that holds a `PHASES.json`, as far
as the user it runs as can: `POST /api/sessions/<sid>/initiative` names the directory, and the page
then shows the fields listed under [The files it reads](initiatives.md#the-files-it-reads). Only `PHASES.json` and
the `TASKS.json` one directory below it are opened, only those fields leave the server, and the
[limits](initiatives.md#the-files-it-reads) hold. A refusal also tells whether the directory exists and holds a
readable `PHASES.json`. The path is never sent to a page, though the last part of it is shown as the
name of an initiative whose file gives none. It is stored in the session's board file and goes with
it; the planning files are never written or deleted.

For [the changes of tasks and phases](initiatives.md#the-changes-of-tasks-and-phases) the server also reads the
repository that the planning files name, and its workspaces. So whoever can reach the board can read
the changes of a repository that a planning file on the host names, as far as the user the server
runs as can read it.

The board server starts `gh`, when it is installed, with the login of the user it runs as, and so
reaches GitHub with that user's access. It only reads: `gh pr view`, for the state, draft, review
decision and checks of a pull request, and `gh api graphql`, with a query and never a mutation, for
the checks of a commit. [Following the deploy queue](deploys.md#what-it-reads-of-a-deployment) adds
`gh api --method GET` reads of pull requests, workflow runs, their jobs and approvals, and
comparisons of commits. The board holds no token of its own, and starts no program that a repository
names. So whoever can reach the board can queue a pull request of an owner of
`AGENT_BOARD_DEPLOY_OWNERS` and read the names of the workflows, jobs, steps and environments that
your login can see of it. Which pull requests `gh pr view` reads follows from the board's open `pr`
items and from the `prUrl` of the planning files that sessions name, and which commits are checked
from their `commitUrl`. So whoever can reach the board can add an item and read on the page the state and
checks of any pull request your login can see, in private repositories too, and can likewise have
the checks of a commit named in a planning file read with that login. The server's log names the
address of a pull request or commit that cannot be read, never what `gh` printed.

With [usage of Claude subscriptions](usage.md#usage-of-claude-subscriptions) on, any device that can open the
board, and any program or session on the PC, cages included, can read the aliases, percentages and
reset times, because the board asks for no credential to read them yet. So do not make an alias something private.

Any device that can open the board, and any program or session on the PC, cages included, can also
read how much CPU and memory the PC and each running session use (see [CPU and memory of this
PC](usage.md#cpu-and-memory-of-this-pc)), now and over the last 5 minutes for the PC. The figures tell when
the PC is busy, but not with which programs.

They can see what each launched session is doing: its state, the description of its latest `Bash`
or `Agent` call or the subject of its latest task, the questions and options of its open question
dialogs and the answers they got, the tool and description of a permission prompt, and the end of
its last message. The texts among these are yours or Claude's, and can mention anything the session
works on, quoting files and command output included.

Of a session that works on an initiative they can also see the calls of each task's agents, with
their descriptions, the paths of the edited files and the command text. With
`AGENT_BOARD_TASK_ACTIVITY=off` the paths and the command text are left out.

Of such a session they can also read the changes of its tasks and phases, as they can its plan: the
names of the changed files, their line counts, the text of their diffs and the subjects of commits.
[The deny list](initiatives.md#the-changes-of-tasks-and-phases) keeps back the content of some files, with the
limits told there. With `AGENT_BOARD_TASK_ACTIVITY=off` no changes are read.

That comes from session events (see [What a launched session
reports](sessions.md#what-a-launched-session-reports)), posted to `POST /api/sessions/<sid>/events`. An event
holds only the session's name, the hook event's name and time and, where they apply:

- the subagent's id, the tool's name, whether a prompt is the report of a background task, whether a
  background task still runs and how many, how the session started and why a turn was interrupted;
- of a turn that stopped on an error of the API, the fixed name of the error's kind, such as
  `rate_limit`, and never its details or its message;
- of each tool call its id, how long it took, whether it was interrupted, the id of an agent it
  launched with whether that one runs on or is done, and the mark that it entered a jj workspace;
- the jj workspaces a call names in its paths or its command, at most 8 of them, each with whether
  the call enters it, edits in it or only names it;
- the path of a file that a call edits or writes, within its jj workspace; of a file outside of one
  only that it is outside;
- the text of a `Bash` command, as one line of at most 500 characters, with a mark when it was cut;
- of a finished batch of calls, for each of at most its last 100 calls the tool's name, the call's
  id, its description, jj workspaces, file and command as above, and whether you refused it, the
  permission rules denied it or the tool failed;
- the mark that the hook could not read its input to the end, and then nothing else;
- the description of a `Bash` or `Agent` call, also when it asks for permission, or the subject of a
  created task, as one line of at most 200 characters;
- of a question dialog, at most 8 questions (1000 characters each) with at most 8 options each (a
  label of one line and a description of at most 500 characters), and, once answered, the answers
  (500 characters each);
- when the main session's turn ends with no background task running, the end of its last message (at
  most 5 lines and 400 characters);
- the address of a pull request (its URL, repository and number) that a `gh pr create` call, or a
  call of a command in `AGENT_BOARD_PR_COMMANDS`, opened or found open;
- of a submitted prompt, only the delivery marks in it.

The rest of a prompt, the content of a file before or after an edit, the path of a file that is only
read, the pattern of a search, any other input of a call beyond what is listed here, the rest of a
tool's output, the text of a plan and any other part of Claude's messages are never sent.

A timeline file for each session, in the private directory, holds the calls of each of its agents
with their descriptions, paths and command text, which are shown on a task's sheet. With
`AGENT_BOARD_TASK_ACTIVITY=off` the hook sends the same, but the server drops the paths and the
command text on arrival and keeps no timeline file.

The questions, options, answers, the prompt's tool and description, the end of the message and the
subject are kept in the server's memory only, and so is the turn. None of
those texts, and no description, path or command text of a call, is stored in a board file or
written to a log; with [push
notifications](notifications.md#push-notifications) on, what a blocked session asks is also sent, encrypted, to the
push services of the subscribed devices. The board file stores the
derived state (the state, its reason, when it began and when the turn started, and the open dialogs
without their text: whose each is, its kind, when it opened and what matches its end) and, from the
address of a pull request, its `pr` item. The event log records each event taken as a `session_event` with
the `session`, the `hook_event` and, when there is one, the `tool`, but not those that tell only what
an agent does and change nothing of the session's state. The line of `agent-board
finished`, posted to `POST /api/sessions/<sid>/finished`, is stored in the board file too, and anyone
who can reach the board can post one. These entries are frequent, so
the log moves to `events.jsonl.1` sooner and reaches less far back. An event is accepted
only for a session that is linked, under the name in its link, and with no credential asked, like
most of the board: whoever can reach the board can post one and change what is shown.

Who can reach it:

- Every process on this machine, including every agent in a cage, because cages share the host's
  network and reach loopback.
- Once you set `AGENT_BOARD_LISTEN_ADDRESSES`, everyone on the networks those addresses belong to.
  Plain HTTP also means that others on the same network can read the traffic.

The limits of the kinds of caller, as they are now:

- Every program of yours on this PC, sessions included, can use the owner's channel, as the user id
  cannot tell them apart.
- A cage started the default way has neither the runtime directory nor the private directory.
- A cage that you start by hand with `--mount-cwd` from the private directory, or from a directory
  above it, gets the list of paired devices. That is your choice to make.
- The owner's `push` commands and `POST /api/shutdown` still answer on the port.
- A registration without a session key is not checked.
- The routes that start, resume, pause, silence and tag sessions, and the one that sends a message,
  refuse a session key, but serve a caller that shows no credential, so a program in a session that
  leaves its key out is served.

By default the board listens on `127.0.0.1` only; listening on a LAN is off until you configure it.
Never put secrets, tokens or passwords on the board, and listen only on networks you trust.

Can the internet reach it? Not by default. The board listens only on loopback and the addresses you
configure. It never asks the router for a port mapping (UPnP, NAT-PMP or any other), and it makes no
outbound connection to announce itself. With [push notifications](notifications.md#push-notifications) on, it does
connect to Apple's or Google's push service to send them, and a subscribed device gets them even
where it cannot reach the board; see [Who can subscribe and manage](notifications.md#who-can-subscribe-and-manage).
A board on a private address behind a router is reachable from the internet only if the router forwards its port to it, which the board neither does nor can
see, or if `AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES` is set and the machine has a public address. Public
addresses are refused otherwise; see [Address classes and the public-address
refusal](phone-and-network.md#address-classes-and-the-public-address-refusal). A board that was listening on a public
address, or was reached on one through `0.0.0.0` or `::`, is no longer served there until you set
`AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES=1`.

The refusal does not make a wildcard safe on a cafe, hotel or office network, where your address is
private too. List specific addresses there.

If you listen on a tailnet address (see [Reaching the board over
Tailscale](phone-and-network.md#reaching-the-board-over-tailscale)) or use
[`tailscale serve`](phone-and-network.md#over-tailscale-serve), every device and user in the tailnet can read and
drive every session, from outside your local network. Until the next release they need no credential
for that, so tailnet membership is then the only barrier.

The `Host` header check and the requirement that requests carry JSON only keep web pages in a
browser from driving the board. They do not protect it from local programs, and they do not protect
it from other machines that can reach a listen address: those can send any `Host` header and any
JSON they like.

The JSON-only rule cannot protect a WebSocket, because a page on another site may open one to the
board without the browser asking first. The terminal WebSocket (`GET /api/sessions/<sid>/terminal`,
and `GET /api/start/<name>/terminal` for a starting session) therefore checks the `Origin` header,
which the browser sets to the page that opens it, and refuses with 403 unless it is `http://`
followed by a name or address the `Host` header check accepts, with the port (none means port 80),
or `https://` followed by the host and port of `AGENT_BOARD_HTTPS_ADDRESS`, or by a name of
`AGENT_BOARD_HOST_NAMES` that is not an IP address or `localhost`, with the board's port or none. Any other `https` origin, a request with no `Origin`
header at all and the origin `null` are refused. This keeps web pages out; like the other
checks, it does not stop a program that sends any `Origin` it likes.

Typed delivery is recorded in the event log too, as `typed_sent`, `typed_failed`, `sent_again`,
`closed_by_user`, `report_read` (you pressed "Got it" on a report) and `confirmed` (with `seen` set
to `typed`, or to `null` when a write ended an input that was never typed), each with the session,
the item and the number of the input, never the message. For a pause or resume message, `typed_sent`
and `typed_failed` hold the session and `input` (`pause` or `resume`) instead.

A [message from the reading view](items.md#a-message-from-the-reading-view) is recorded as `message_requested`, with
`session`, `from` (`a page`) and `outcome`: `accepted`, with `message`, its id, or `refused`, with
`error` and `status`, for 409 only. Its `typed_sent`, `typed_failed` and `confirmed` hold the session
and `message`. None of these holds the text.

A [pause and a silence](control-view.md#pausing-and-silencing-a-session) are recorded as four events of the
requests, each with `from` (`a page`) and `outcome`:

- `pause_requested` (with `session` and `force`) and `resume_requested` (with `session`): the
  `outcome` is `asked`, `held`, `unchanged`, `pause_ended` (Resume ended a pause of which the session
  was never told) or `refused` (with `error` and `status`, for 409 and 503);
- `pause_all_requested` (with `force`, and with `tag`, the word of the session tag, where only its
  sessions were to be paused): the `outcome` is `accepted`, and `asked`, `held`, `notReached` and
  `notSaved` are lists of session ids. `notSaved` has those of `notReached` whose pause could not be
  saved;
- `silence_changed` (with `session`): the `outcome` is `silenced` or `ended`. A request that changes
  nothing is not recorded.

A change of a [session tag](control-view.md#the-session-tag) is recorded as `tag_changed`, with `session`, `from`
(`a page`) and `tag`, the word or `null`. A request that changes nothing is not recorded.

What happens to a pause afterwards is recorded as `pause_confirmed` (the session has the message),
`paused` and `pause_ended`, each with the `session`.

Messages and key input from the Control view are recorded in `events.jsonl` in the state directory
(the log moves to `events.jsonl.1` when it grows past 4 MiB). A `message` event holds the
session, the session host's name, the time, the remote address of the page, the `connection` and the
message text; a `key_input` event holds the same without text, and is recorded when a page types,
at most once a minute for each page connection. Input that holds only focus reports and mouse
reports is not typing and records nothing. The `connection` is a number the board server gives each
connection of a page, from opening to end; a page that reconnects gets a new one, so the events of
one connection can be told apart from another's. The events of a connection opened by name hold the
session host's name and no session. Raw keystrokes are never recorded, so a password typed in the
terminal is not in the log, but a password in a message is. The state directory is readable from
every cage, so anything in a message is readable there too; do not send secrets in messages.

Every request to end a session that reached a session with a board is recorded too, as an
`end_requested` event, with the session, the session host's name (not for a refused request), the
remote address of the requester when known, and the `outcome`: `ended` (the program ended when
asked to, or was already ending), `killed` (the forced stage was needed), `gone` (the session was
already gone), `failed` (with the reason in `error`), `refused` (with the refusal in `error` and
`status` 409: the session is not controllable, or has ended), `pause_ended` (the session did not
run, and only its pause was ended; no session host's name) or `failed_resume_forgotten` (the session
did not run and had no pause, and only its failed resumed start was forgotten; the session host's
name only where that start got as far as having one). A request that joined an ending
already under way has `joined` set to `true`, and is recorded when that ending finishes, with the
same outcome. A request to end a starting session by its name is recorded the same way, with the
session host's name and no session, a refused one included (`status` 409: it has registered); a name
that is neither is not recorded. A request still being ended when the service restarts is not
recorded. A failure is also written to the server's log.

Every registration report (see [Linking to the board](sessions.md#linking-to-the-board)) is recorded as a
`registration` event, written after the answer is decided; a failure to write it changes nothing.
It holds the `session` that reported, the `pid` it reported and, when a session host matched, its
`name`, `location` and `program_pid`. The `outcome` is `linked` (with `released`: each `session` that
lost the link and what became of its `board`, `deleted` or `kept`), `nested_run` (the answer was
"not controllable"), `no_session_host` (with `link_removed`: whether a link was removed),
`superseded` or `refused` (with `reason`: `not_its_terminal`, `linked_elsewhere` or
`key_not_checked`). A repeated report also has `again: true`; [Linking to the
board](sessions.md#linking-to-the-board) says what it and `superseded` mean. The working directory is never
recorded.

A pairing and a revocation are recorded as `device_paired` and `device_revoked` events, each with the
`device`'s name.

Every session started from the page is recorded as a `session_started` event, once the session is up
(a warning about the window included): the session host's `name`, the `location` (`host` or `cage`),
the `directory`, the cage `mode` (cages only), the first `prompt` (only when one was given, and in
full, so do not put secrets into a prompt) and the `remote` address of the requester when known. A
start that failed is not recorded there; it is written to the server's log.

A [resumed start](starting-sessions.md#starting-an-ended-session-again) that worked is recorded as a `session_resumed`
event instead: the `session`, the session host's `name`, the `location`, the cage `mode` (cages
only), `from` (`a page`) and the `remote` address of the requester when known. It holds no directory
and no prompt, and one that failed is not recorded there.

A window opened for a running session from the page is recorded as a `session_window_opened` event.

## What a device token protects

[Pairing](phone-and-network.md#pairing-a-device) gives a browser or the userscript a device token,
which it sends with its requests as `Authorization: Bearer <token>`. With it:

- the device can make pairing codes, list the paired devices and revoke them. A caller that shows
  neither a token nor the owner's channel cannot;
- a paired browser asks for a terminal ticket before each connection to a terminal, so revoking it
  closes the terminals it opened;
- a token that was revoked is refused on every route. The page and the userscript then forget it,
  say that this browser is no longer paired and go on without it.

It does **not** close the board to others. Until the next release every device of the tailnet, and
everything else that can reach the board, is served without a credential, apart from the routes that
say otherwise on this page. So revoking a device does not keep it out; see [A lost
phone](phone-and-network.md#a-lost-phone).

The server keeps a digest of each token, not the token, and logs none. The browser keeps its token
for the address it paired at, so whoever can use that browser can use the token. Over plain `http` to
another machine, others on the network can read a pairing code or a token as they pass.

## Headers a browser gets

The server sets two headers on every reply:

- `Content-Security-Policy: default-src 'self'; script-src 'self' <hashes>; style-src 'self'
  'unsafe-inline'; img-src 'self' blob:; connect-src 'self'; worker-src 'self'; manifest-src 'self';
  object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'`. `<hashes>` are the
  SHA-256 hashes of the page's own inline scripts, which the server computes from the page it serves.
  Only styles may stand inline otherwise.
- `X-Frame-Options: DENY`.

So the page loads and calls nothing but the board, runs no script that someone puts into it, and
cannot be shown inside another site's frame.
