# Items and answers

## Items on the page

The place Inbox is a list of short rows in groups, in this order:

1. "Needs you": the dialogs open in the terminal, then the open decisions and actions;
2. "To read": the unread [reports](#reports);
3. what a start from the page had to tell about [the window](starting-sessions.md#where-the-window-opens), where it
   told something;
4. "Pull requests, in merge order";
5. a group for each block that only some sessions have. The [initiative](initiatives.md) is
   instead the place Initiative, and a deploy hub's deployments are in [the place
   Deploys](deploys.md);
6. "Waiting on others": also an answer of yours that could not be delivered or was not confirmed;
7. Three folds with their numbers: "Read reports", those you have read or replied to; "Finished
   items", the other finished ones; and "Closed pull requests", those merged, closed, done or
   dropped. Each opens on its own and is closed at first. It shows its newest 5, and "Show N more"
   the rest, and stays open until you select another session. A search opens those with a match.

A group with nothing in it is left out. The order is the same whatever waits and at every window
size. Within "Needs you", the dialogs come first, then the items in the order the session gave them,
and among equals the one that has waited longest first. Amber marks what waits for you.

A row has a mark for the kind of the item, its title whole and one line with its kind and short
facts, such as `Decision · 3 answers, one recommended` or `Report · came 5 min ago`. A time there
stands with its word; a row has no age of its own. A press on it, or Enter, opens the item by itself in a sheet, which rises from the bottom in a window
up to 700 px wide, over the bar of places, and stands in the middle of the pane in a wider one, above
that bar where there is one. The
sheet has the whole text, the commands, the answers to choose from and the buttons. "Close", a press
beside the sheet, Escape or going back closes it. In a field with text in it, the first Escape only
leaves the field.

An item you have answered or ticked moves to "Finished items", or to "Waiting on others" while its
delivery is in trouble. One that the session opens again is back under "Needs you", marked "asked again"
until the page is loaded again.

The search field is there when the session has an item, or a block that can be searched, and `/`
moves the focus to it.

The reading view has four copy controls, which work over plain HTTP too:

- An item's id, shown with a copy glyph in the head of its sheet, copies the bare id, to name the
  item to its session.
- "Copy" on a command block (a command the session wants you to run, on an open item) copies that
  block's text exactly.
- "Copy for agent" on an action copies the task, with its commands, as a prompt for any agent, which
  then marks the action done on the board.
- In the head of the sheet of a task or a phase of an [initiative](initiatives.md#what-the-section-shows), a
  short form such as `P47 T13` or `P47` with a copy glyph copies one line that names the step to any
  session: `Phase 47, Task 13: Labels On The Drawers (initiative example-initiative)`, or for a
  phase `Phase 47: Search in the Catalogue (initiative example-initiative)`. It reads "Copied" for a
  moment, or "Not copied" after a copy that failed.

The items that stand for [dialogs open in a session's terminal](sessions.md#dialogs-on-the-board) come first
under "Needs you", with a mark of the terminal. While open they count like the items that need
you: on the session's tab, on the "Inbox" button, in the count of the session, on the badge and
in the title. The session does not write them and they are not stored, so they are not in
`agent-board show`. They have none of the controls of the session's own items, and nothing is
delivered for them: the sheet of one shows what it asks, with "Open Control view".

### Reports

A report is an item of kind `report`: something a session wrote for you to read, such as an answer to
what you typed, the result of work you asked for or what it decided without asking. It has a title of
one line, a body of at most 8,000 characters in Markdown and, if it is a warning, the tone
`warning`. A question is a decision, never a report. An unread report is in [the count of its
session](#the-count-of-a-session) and changes no session's state: with reports alone a session is not
"Waiting for you".

An unread report is a row under "To read" with its title and when it came. Its sheet has the whole
text and two buttons:

- "Got it" marks it read. Nothing is typed into the session.
- "Reply…" opens a field. "Send reply" types what you wrote into the session, see [Answers from the
  page](#answers-from-the-page), and the session takes it as your next message and acts on it.

A read report is found again in the fold "Read reports", and its sheet shows its text. Its
row tells when you read it or replied to it, such as "read 14:02", or "read 28 Dec" for another day,
and it stays there as long as the session's board, also after the session has ended. A session that
writes a report open again makes it unread: a reply that was already sent is dropped, and one that
was never sent is kept.

#### The count of a session

One amber number says what a session has for you: its open decisions and actions that are not handed
back, its open [dialogs](sessions.md#dialogs-on-the-board), one while its turn is [stopped on an
error](sessions.md#the-states) and its unread reports, except those with a reply already sent. The one for a
stop is never among what is "to read". Where it holds reports alone it is grey, as nothing waits for
you. It stands on the session's tab, and the number on the icon and in the browser tab's title adds
up the sessions on the board and what calls for you among [the deploys](deploys.md). The "Inbox"
button, which a phone has in its bottom bar, has this number without the one for a stop, as the view
it leads to lists no such thing. A [silenced](control-view.md#pausing-and-silencing-a-session) session's number is
grey and is not added there, and a paused session that does not run any more has no number. The
number of the "Needs you" group holds no report. A row of [the sessions list](control-view.md#the-sessions-list)
says what the number holds in its second line, such as "2 need you, 1 to read". The number's tooltip
says it so:

| What it holds              | Words                                                      |
| -------------------------- | ---------------------------------------------------------- |
| Reports alone              | To read                                                    |
| No report                  | Needs you, or Waiting for you in a session that is waiting |
| Reports and something else | Needs you · 2 to read, or Waiting for you · 2 to read      |

The session's header has no count. The "Inbox" button shows its number without words, the whole
number but for the one for a stop; its tooltip and name say the parts.

The text is drawn from a subset of Markdown: headings, bold, italic, inline and fenced code, bulleted
and numbered lists, tables of at most 20 columns and `https` links, whose address stands beside their
words. Everything else, HTML and images among it, shows as the text it is, so nothing in a report
runs or loads.

The board's poll carries the text of the unread reports only. The page asks for a read one with
`GET /api/sessions/<sid>/items/<id>`, which is meant for a paired device or you and not for a session,
though like the poll it is not yet refused to anyone who can reach the board.

Known limits:

- A search looks through the text of unread reports, but finds read ones by their title and the
  other fields of their line, not by their text. Where it finds nothing in a session with read
  reports, the page says so: "No items match “x”. The texts of read reports are not searched."
- Markdown outside the subset above is not rendered.

## Answers from the page

In a session with the hook set (see [What a launched session
reports](sessions.md#what-a-launched-session-reports)), the board types your answer into the session as a
message, as if you had sent it from the message box. An answer to a decision, your tick on an action
and an agent's "done" on an action arrive as `Board: ...` with a short `[[board:...]]` mark at the
end. When the prompt with the mark reaches Claude Code, the item closes by itself, however late that
is. A session that finds an action not done opens it again with a note: the tick is gone, and
ticking it again sends a new message.

Besides the mark, a write of the session confirms an answer only when it ends it: it closes the
item, or opens the action or decision again. A write that leaves the answer on the item, such as a
note, confirms nothing.

What you ask of [the deploys](deploys.md) is typed into the deploy hub in the same way. A message that
the hub has confirmed leaves the deployment in the queue.

A reply to a [report](#reports) is typed the same way, and the report is read once the message
reaches Claude Code. A message that answers an item is data beyond that answer. A reply to a report,
and [a message from the reading view](#a-message-from-the-reading-view), are your next message to the
session, which acts on it.

The messages name their item by the id that `agent-board item <id>` takes. An item without a title
shows its id as the title too:

```text
Board: my answer to "<title>" (item <id>): <answer> [[board:...]]
Board: my reply to "<title>" (item <id>): <text> [[board:...]]
Board: I have done "<title>" (item <id>). [[board:...]]
Board: an agent marked "<title>" (item <id>) as done. [[board:...]]
Board: an agent marked "<title>" (item <id>) as done: <note> [[board:...]]
Board: deploy requested: <PR URL> (deployment <id>) [[board:...]]
Board: deploy requested, with a note: <PR URL> (deployment <id>) [[board:...]]
Board: note changed: <PR URL> (deployment <id>) [[board:...]]
Board: go on: <PR URL> (deployment <id>) [[board:...]]
Board: called off: <PR URL> (deployment <id>) [[board:...]]
Board: deployments left unfinished: <number> [[board:...]]
```

The item shows how far your answer got, with "Copy answer" to copy it, or "Copy reply" on a
report:

| Shown                | Meaning                                                                               |
| -------------------- | ------------------------------------------------------------------------------------- |
| Claude has seen it.  | The session got it, and the item is still open.                                       |
| Sending.             | The message is on its way.                                                            |
| Delivered.           | The session got it, and the item is closed.                                           |
| Could not deliver.   | The board could not write it to the session, for example because the program is gone. |
| Sent, not confirmed. | It was written, and after 30 seconds the session has not shown that it got it.        |

While the session has ended, an answer it did not get says so instead. One that could not be
delivered or was not confirmed has to be sent again once the session is resumed; one that was never
tried is typed then.

The board never sends a message again by itself. "Send again", on the last two, does; an ended session
has nothing to type into, so it is offered once the session is live again. A decision also offers
"Close" while it waits for your answer, on the last two states and while an ended session did not get
the answer: it closes the item with the note "closed by the user", records no answer and types
nothing. A decision you settle in the terminal
stays open on the board until you close it there or the session closes it.

After a restart of the board server, what is still due is typed then. A message that was already on
its way is not sent again.

**Nothing is checked before typing.** The board does not look at what the terminal shows, so what the
message does depends on what is open there. Most of this was seen only once, with one version of
Claude Code:

| In the terminal                          | What happens to the message                                                              |
| ---------------------------------------- | ---------------------------------------------------------------------------------------- |
| An empty prompt                          | It starts a turn.                                                                        |
| Claude is working                        | It is queued and taken in the same turn. A running `Bash` call may go to the background. |
| A permission prompt or a plan approval   | It is queued and the dialog stays.                                                       |
| A draft, or a prompt called back with Up | It is joined to that text, with the mark behind the other text.                          |
| A question dialog                        | It becomes the dialog's answer. No mark comes back.                                      |
| The transcript view (Ctrl+O)             | It is dropped.                                                                           |
| A typed `/`                              | It is an unknown command, and lost.                                                      |
| The `!` shell mode                       | It is run as a shell command.                                                            |
| The `/model` picker                      | Its Enter confirms the selected model, which is saved as your default.                   |
| An empty `/resume` picker                | Nothing happens.                                                                         |

The board's own writes do not cross: an answer given while the page is putting an image into the
prompt waits and is typed after that image's message. The page renews that wait at each step, and it
ends at the latest 120 seconds after the last one, so a page that went to sleep does not keep it back.
An image you pasted without sending it stays a draft, and a later answer goes out joined to it.

**What you typed outlives its page.** When a page is closed or its connection dies, the board still
types all the input it had received from it, and an answer that waits for the page is typed only
after that. It gives up after 60 seconds, or earlier once the session has taken nothing for 10
seconds; what is left then is dropped, and the server's log says how much, never what. Stopping the
board server, or revoking the page's device, cuts the wait to 1 second. A backlog too large for
these limits and a stop of the server can therefore still lose input of that page, and an answer is
then typed without it.

A page that comes back types after the old one, so what you type there can take as long to show. So
can what you type in any page opened on that session since, and any page that puts an image into the
prompt meanwhile waits too. A connection that dies without saying so is noticed after up to 6
seconds, and what a page that came back sends before that can be typed first.

A page that falls so far behind the session's output that the board shows it the session anew keeps
its input as well: it is typed once the old connection is done, within the same limits. Until then,
and until the session is joined again, the page's picture can stand still. Input typed while a page
connects for the first time, or while the board has lost the session and looks for it, is still
dropped.

## A message from the reading view

The message box of the reading view writes to a session without its terminal on the screen:

- **On a phone or tablet** (below 900 px) a round button beside
  [the bar of the places](control-view.md#on-a-desk-and-on-a-phone) opens it in the Inbox and Initiative. The box grows
  out of the button and stands in the place of the bar and the button: "Close the message box", "Add
  images", the field and "Send", with the focus in the field. "Close the message box", Escape or a tap
  beside the box closes it and keeps its text. Such a tap does nothing else, and scrolling leaves the
  box open. Going to another session or place closes it too, as does opening a sheet, the menu or the
  settings. Where the system asks for reduced motion, it comes and goes at once. The list of sessions,
  the settings and the start form have no button.
- **At a desk** it stands under the reading view while the Control view is
  [closed](control-view.md#both-views-side-by-side). While the Control view is open, its own message box is the one
  to use. It covers no content, a sheet lies over it, and while another field has the on-screen
  keyboard, it is not shown.
- It is one line and grows while you write in it. While the on-screen keyboard is open for it, it
  stands directly above the keyboard.
- Enter starts a new line, and "Send" or Ctrl+Enter (Cmd+Enter) sends. At a desk `m` moves the focus
  into the message box in sight, and Escape leaves the box of the reading view and keeps its text.
- While there is nothing to send, "Send" looks quiet and does nothing, here and in the Control view.

A live session that takes typed messages has the box, a paused one too. A live session that takes
none has a line that says so instead. A session that is not running has no box; on a phone a line may
say why it has no terminal. Messages that did not arrive stay listed there without a box too, with
"Copy" and "Discard", so their text is not lost when the session ends.

The text is yours until it is delivered: the page keeps what you write, and each message you sent,
until the session has it or you decide what to do with it. **Reloading or closing the page loses
it.** The board server keeps messages in memory only, so a restart loses those it has not typed yet.
Input that begins with `/` or `!` is not sent from here: it goes to the terminal, and the box offers
"Open Control". Pictures go to Control too, so "Add images" opens it.

On a phone or tablet the button also tells what waits there. A dot says that the box holds a draft,
and a mark with "!" that a message was not delivered or not confirmed; the button's name says which.
Where no message can be written, the button is dimmed: a press opens the line in the box's place and
the messages that did not arrive, and does nothing where there are neither or while the session is
ending. In Control the button puts the focus into Control's own message box and shows no draft.

The board types the message into the session at once, asking for a [report](#reports) as the answer:

```text
Message from the user, sent from the board (answer with a report): <text> [[board:...]]
```

Control characters other than new lines and tabs are removed, and a `[[board:` in your text gets a
space, so that it is no mark. **This wording has not been tried on a real session.** Answers and
messages are typed in the order you gave them, after a pause or resume message that is due. A
message ends a [pause](control-view.md#pausing-and-silencing-a-session).

Each message not yet delivered has a line by the box:

| The line says                        | What it offers                        |
| ------------------------------------ | ------------------------------------- |
| "Sending."                           | Nothing to do.                        |
| "Delivered."                         | Nothing; it goes when you write on.   |
| "Could not deliver." with the reason | "Send again", "Copy", "Discard".      |
| "Sent, not confirmed."               | The same, and "Open Control" to look. |
| "Not known whether it arrived."      | "Send again", "Copy", "Discard".      |

"Not known" is for a message the board no longer knows about, as after a restart of the server. The
board never sends a message again by itself. "Send again" is offered only while the session takes
messages, and "Open Control" only while it has a terminal.

**Where a message lands.** Nothing is checked before typing, so what is open in the terminal decides,
as in the table under [Answers from the page](#answers-from-the-page). A message is typed also while
a dialog is open, and the page warns that it would answer it. While the view of a subagent is open in
the terminal, the message goes to that subagent and is never confirmed.

## Pull requests that list themselves

A session with the hook set (see [What a launched session
reports](sessions.md#what-a-launched-session-reports)) need not put its pull requests on the board. When its
`gh pr create` opens one, or fails because the branch has one already, the board server adds it as a
`pr` item, unless the board has a `pr` item of that pull request already, open or closed. When the
session writes a `pr` item of its own for the same pull request, that one takes the place of the one
the server added; what the session writes to the server's item (a note, an order, a title) stays on
it.

Not seen, and so not listed:

- a call run in the background;
- a subagent's call in a session that has no board tab yet;
- `gh api`, other tools than `Bash`, and commands that neither are `gh pr create` nor are named by
  the setting below (a script that runs `gh pr create` itself is such a command);
- anything on another host than `github.com`;
- a call that ends while the board server is not running.

Such a pull request gets no `pr` item unless the session adds one (`agent-board item --help` says
how); the start note has the session record one that you must merge as an `action`. A pull request
that is reopened after its item was closed stays closed on the board until the item is opened again. The page has no control for that:
ask the session to set the item's `status` back to `open`.

### Pull requests opened by another command

`AGENT_BOARD_PR_COMMANDS` in the board's environment file
(`~/.config/agent-board/agent-board.env`, under `$XDG_CONFIG_HOME` when it is set) names further
commands that open pull requests. It is empty by default, and `install` does not add it to the file.
For a script called `create-pr` that is run by its name:

```sh
AGENT_BOARD_PR_COMMANDS=Bash(create-pr *)
```

The value is a list of patterns separated by commas, spaces around them ignored. Each has the form
`Bash(<command> *)`: `<command>` is one or more words without `(`, `)`, `,`, `*` or control
characters, with no space around it inside the parentheses, and it may start with `*/`, which stands
for any path: `Bash(*/create-pr *)`. A list element may not be empty, so there is no trailing comma.

The launcher reads the file at each launch, so the setting applies to the sessions launched after it
is set, with no restart. Claude Code decides which calls a pattern matches, so a way of running the
script (by name, by a path, through `bash`) may need a pattern of its own. The script has to print
the pull request's address on its standard output. A failed call counts only when its error says
`a pull request for branch ... already exists` and gives the address after that.

To see that it works, launch a new session and have it open a pull request with the script: the pull
request appears on the board although the session did not add it.

A value of another form never stops a launch: the session gets its hook set without the further
commands, and one line on standard error says why before it starts: `launch: no further pull request
commands for this session: <reason>`.

### State and checks

The board server keeps the state and the checks of the open `pr` items current, those a session
added itself included, on every running session that has the hook set. It asks GitHub through `gh`
(see [Prerequisites](developing.md#prerequisites)), at most 4 pull requests at a time, and again one minute after
it has asked about all of them; a pull request it has just added is asked about without that wait.
It does not ask about closed items, or about the pull requests of sessions that have ended or have
no hook set.

A merged pull request's item is closed as done, one closed without a merge as dropped, and an item
with no note gets one that says which.

The page says "Unknown" for a pull request whose state nobody has told the board: one that was not
read yet, or that cannot be read (no `gh`, no login, no access to the repository, no answer within
10 seconds). When a read fails, a state and checks that the server read earlier are removed, and
ones that the session wrote and the server never replaced stay. The server's log gets one line for a
pull request when reading it starts to fail.
