# The initiative section

A session that carries out an initiative, work planned as phases with tasks in files, names the
initiative's directory once. The board server then reads the planning files itself, and the session's
tab shows the phases and tasks. It only reads them and never writes to them.

```sh
agent-board initiative <absolute directory>
agent-board initiative --none
```

The first form names the directory, which must hold a readable `PHASES.json`; the second takes it
back. The section is one of the board's custom views, the blocks of the reading view that only some
sessions have; [docs/custom-views.md](custom-views.md) describes them and how to add one.

Both forms are silent on success. A refusal prints the server's reason and exits with status 1. A
board server older than the command has to be restarted first, which the command says. The server
checks the path on the host, so a session in a cage has to give a directory by the path it has there:
one that exists only in the cage is refused.

A launched session keeps the directory when `/clear` or a resume inside the running program moves it
to a new id, unless the session under the new id has named a directory or taken one back itself. One
that was taken back is not carried over, and the earlier session keeps its own. In any other case
where a session goes on under a new id (a plain `claude`, or a newly started program that resumes
under another id), it runs the command again.

## What the section shows

It is the session's place Initiative, beside the Inbox. Its head has the initiative's name, a meter with
how many phases are done, such as `40 of 52 completed`, and the number of phases "Waiting for you",
"In work" and "To come". Under them stands at most one warning: what kept the files from being read
whole, with the times of day, or else which phase, or how many phases, have a warning.

Below the head, the phases stand in groups:

- "Waiting for you": the phases whose sentence asks you for something;
- "In work": those in progress or with work under way, and first the completed ones whose row warns;
- "To come": the others;
- "Completed" with their number, closed until you open it.

A row has the number and title of a phase or a task and a line under them. A phase's line says what
is told [below](#what-a-phase-and-a-task-are-doing), a task's what it is doing, its type unless it is
`implementation`, its model and its review result. The title and the line are read whole. Only two
texts are limited, and the sheet has them whole: what a phase in progress asks of you, to three
lines, and what the agents of a task in progress call their running work, to two. A button shows the
tasks of a phase under it; those of the first phase in progress are shown at first, and the
browser remembers what you showed and hid, for the 50 initiatives used last. A press on the row, or
Enter, opens the phase or the task by itself in a sheet, as an [item](items.md#items-on-the-page) opens. Its
head has the control that [copies a reference](items.md#items-on-the-page) to it. The sheet has the whole
sentence, the description as text, a task's directly under the sentence and a phase's at the end,
and the facts: of a phase what it waits for, its
tasks, its times, its pull request or else its branch and a link to its commit, how much of its files
could not be read, since when a file has been unreadable and of when the reading shown in its place
is, and when its files last changed; of a task its type, model, review result, decision and times.
The pull request shows the state and checks of the session's `pr` item with the same address. A phase
that is being split into tasks says so, and since when; once that is more than 24 hours ago, it says
that its split into tasks is not finished.

A task's sheet also shows its recorded result, "Activity" (what its agents do now and did so far)
and "Timeline" (their calls line by line); a phase's sheet says how many agents worked for it. While
the task or phase is in progress and the page is in sight, the page asks about them every 10 seconds.
Both sheets can have "Changes", the changed files with their diffs, a phase's also by task. It is
folded at first, and the server reads the repository for it only once you open it, and again when you
press "Read again". A file whose content the board does not show is listed by its name, with
`not shown`. A number of edited files counts the agents' edits, not what their commands changed, and
is left out where it would not be exact. With `AGENT_BOARD_TASK_ACTIVITY=off` the timeline has no commands, no number of edited
files is given and "Changes" says that it is switched off (see [The changes of tasks and
phases](#the-changes-of-tasks-and-phases)).

The rows are not items: they have no item numbers and no search applies to them. The keyboard cursor
walks them, and Space shows or hides a phase's tasks.

The order within a group: first those in progress, then the others, each behind the phases it waits
for. A phase that waits for one the plan does not have, or in a circle, comes last. Those in progress
go from the one with the largest share of its tasks done to the one with the smallest, so tasks added
to a phase can move it down. Phases that this leaves equal stay in the order of the file. The
completed ones are ordered by when they ended. Where
that is not recorded, the time the phase's `TASKS.json` last changed stands in for it, for the order
only.

The line of a phase says first how many of its tasks are done, then, while it is worked on, for how
long, and in short what it is doing. A phase in progress has a thin bar of the share done between its
title and its line. It ends a little short of the title's column, clear of the outline of a
selected row, at the same place on every row, so that the bars of the list stand under each
other. Its count leaves out the word "tasks" (`9 of 16 · working for 2 h`); without tasks the bar
is empty and there is no count. A completed phase with
nothing else to say says how long ago it finished. The line of a task that is running says for how
long (`running for 4 h`). That of another task says when it started or finished, such as
`started 42 min ago` for one in progress that waits, or `finished 2 h ago`, and that of a finished
task also how long it ran (`ran 1 h 20 min`), as a sheet does: the time from start to finish on the clock, waits
included, rounded down to the minute. Only recorded times are shown: a task without both a start and
a finish says nothing of how long it ran, and a completed phase whose row warns shows no finish.

A phase or a task with the status `reverted` or `dropped` is not shown at all, in no list and no
count. Only `completed` counts as done.

While a page asks, the server looks at the files at most once every 2 seconds and reads again only
those that changed. A file that can no longer be read or parsed (half written, gone, too large)
leaves what was last read on the page, with the reason and, for `PHASES.json`, since when. The
readings are kept in memory only, so after a restart the files are read anew.

## What a phase and a task are doing

Each phase and task has one sentence with a mark, such as `waiting for Phase 39 to be merged`,
`waits for you: the decision on the review`, `CI failed`, `working: ` and a task's title, or `marked
done, but Task 13 is not`. The row of a phase says it in short, such as `after 39 is merged`, and
leaves out what the row shows already; its sheet has the sentence whole, and for a phase that waits
for you the whole of what is asked. The server derives the sentence from the files, from GitHub and
from the session. The one exception is the `now` line that a phase's `TASKS.json` can hold, the plan's own
sentence on what the phase waits for, which is said only while nothing in the phase's tasks
contradicts it. The task that the phase stands at says it too. [docs/initiative-plan.md](initiative-plan.md) has the tables, in the order in
which they apply, and what writes each field of the files.

A phase in progress whose session is idle says so first, such as `its session is idle · ` and a
task's title, and a task in progress says `its session is idle`. Once nothing has worked on the phase for 10 minutes it warns, such as `nothing has
worked on this since 14:05`, where the board can know that. A phase with no task left says
`next step not planned yet`, then which one finished.

An item can name the phase it is about, with `"phase"` in its JSON or with
`agent-board item <ID> --phase <ID of the phase>`. While such a `decision` or `action` is open and
you have not answered it, the phase can say `waits for you: ` and the item's title.

It can also name a task of that phase, with `"task"` in its JSON or with
`agent-board item <ID> --phase <ID of the phase> --task <ID of the task>`. Once you have ticked or
answered such an item for a task of type `user` in a phase in progress, the phase and the task say
that you did or answered it and that this is not recorded yet, such as `you did Task 13, but the
session has not recorded it`. Recording it is up to the session: the board never writes the planning
files.

Three limits:

- A step of yours that has an older task type reads `next: Task 7` and its title, not `waits for
  you`. An open item that names the phase does say it.
- With the gate `deployed` the board cannot know whether the deployment happened. Once the phases it
  waits for are completed, the row says `not started`.
- A review whose findings are all required can briefly read `waits for you: the decision on the
  review`, until the approval is recorded.

A task that is running also says what its agents do, such as `Run the parser tests`, `read 4
files` or `nothing heard for 12 min`, and `waits for you: a permission in the terminal` while a
permission dialog is open for them, which its phase then says too. Below what a call does, the row
says how long that step has lasted and then how long the task has run, such as
`this step for 3 min · running for 4 h`; the first starts again with each step of the agent, and
is left out under one minute. The board tells which agents are a
task's by the jj workspaces they enter or edit in; [docs/initiative-plan.md](initiative-plan.md)
says where those lie and what the server answers about a task's timeline and a phase's agents. A
session launched before an update shows less until it is launched again.

A task that waits says what for, in a phase in progress: `waits for you: ` and the title of an open
item that names it, or the phase's `now` line and `· since 16:04`. A task that is ready and not
started says since when, and `ready since 16:04 · its session is idle` (or `has ended`) when that
holds it up. Where its session is at work, nothing in the phase has been in progress for 10 minutes
and the board knows no reason, it says `ready since 15:01, not started; the plan does not say why`.

## What it asks GitHub

The server asks through `gh`, as for [the `pr` items](items.md#state-and-checks), for the plans of sessions
that are running and have the hook set:

- the state of each phase's pull request (`prUrl`), until it is merged or closed. Where a phase that
  is not completed has no `commitUrl`, its checks are asked too, and a merged pull request is asked
  again until they passed or none are reported;
- the checks of the commit (`commitUrl`) of each phase that is not completed, until they passed.
  Checks that failed are asked again, so that a re-run shows.

Nothing is asked for a phase that is `dropped` or `reverted`, and an address that the session's `pr`
items already have is not asked for twice. A round asks at most 30 of the addresses that only plans
name, the longest unasked first, at most 4 at a time, and the next round starts one minute later.

What the board cannot tell reads "not known": without `gh` or a login, after a failed reading, and
for a pull request address that is not one of GitHub. The answers are kept in memory only. After a
restart a plan's addresses are asked again once the plan has been read, because a page asked for the
board or a session named the directory, so for a moment they are not known.

The server also reads GitHub for the deploy queue, with a budget of its own:
[What it reads of a deployment](deploys.md#what-it-reads-of-a-deployment).

## The files it reads

Only these fields are read, and anything else in the files is ignored:

- `<directory>/PHASES.json`: `initiative` (the name shown; without it the directory's name) and
  `phases`, each with `id`, `title`, `dir`, `status`, `blockedBy`, `upstreamGate`, `branch`,
  `prUrl`, `commitUrl`, `startedAt`, `completedAt`, `description`, `repository` and `baseCommit`.
- `<directory>/<dir>/TASKS.json`: `tasks`, each with `id`, `title`, `type`, `model`, `status`,
  `blockedBy`, `startedAt`, `completedAt`, `description`, `workspace`, `commitId`,
  `commitMessage`, `result` (what came of the task, which the server answers with the task) and
  `review` with `outcome` and `decision`; beside `tasks`, `splitStartedAt`, when the splitting of the
  phase into tasks started, and `now` with `text` and `since`.
  A phase without the file, or with an empty `tasks`, is not split into tasks yet, or is being
  split.

`startedAt` and `completedAt` are times such as `2026-01-01T10:00:00Z`. A `description` is free text
of at most 300 characters. Whoever reaches the page can read it, so it must hold no secret.

A phase or task without an `id`, and a value that cannot be used, is left out, and the page says
how many entries and fields could not be read.

The limits:

- `dir` is the name of one directory in the initiative directory. No symlink below the initiative
  directory is followed, and only regular files are read.
- `PHASES.json` holds at most 4 MiB and 500 phases, each `TASKS.json` at most 1 MiB and 200 tasks,
  and all `TASKS.json` of one initiative at most 16 MiB together.
- Texts are cut at 300 characters, ids, statuses and other single words at 80. `prUrl` is kept only
  as an `http` or `https` address of at most 2,048 characters, `commitUrl` only in the form
  `https://github.com/<owner>/<repo>/commit/<40 hexadecimal digits, lower case>`.
- At most 4 directories are looked at at once, and 2 more are checked while being named. A reply
  waits 500 ms for a look and then shows the last reading; naming gives up after 5 seconds.

A file or directory outside these rules is reported with a fixed sentence, such as `PHASES.json is
missing`, `PHASES.json is too large` or `TASKS.json is not valid JSON`, which holds no path and
nothing from the file. A problem with `PHASES.json` refuses the naming, or later shows in the
place's head; one with a phase's directory or `TASKS.json` shows in that phase's row and sheet, and
the rest of the plan is shown.

## The changes of tasks and phases

The server tells which files a task or a phase of the plan has changed, with their diffs; [the plan
document](initiative-plan.md#what-is-told-of-the-changes) has the addresses and the answers. It
reads them only when a request asks for them, and keeps nothing for the next one:

- a task's from the working files of its workspace, or from its commit;
- a phase's from the commits of the plan's `repository`, between the phase's base and its head.

The host needs `git` 2.45 or later. With an older one, or one whose version the server cannot
understand, the changes are answered as ones that cannot be read, with the reason `gitTooOld`. The
server never runs `jj` for this, changes nothing in the repository or the workspace, and runs no
program that a repository names in its configuration, attributes or hooks. With
`AGENT_BOARD_TASK_ACTIVITY=off` it reads none.

To tell which files are new, the server also reads your own list of ignored files as ignore rules:
the one that `core.excludesFile` of your `git` configuration names, or else `git/ignore` in your
configuration directory, unless the repository names a list among its own files. Nothing of it
reaches an answer.

**The deny list.** The content of these files is never shown:

`.env`, `.env.*`, `*.pem`, `*.key`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `*.kdbx`, `id_rsa*`,
`id_dsa*`, `id_ecdsa*`, `id_ed25519*`, `credentials*`, `secrets*`, `*.secret`, `.npmrc`, `.netrc`,
`.pypirc`, `*.tfvars`, `*.tfstate*`, and everything below a directory `.ssh/`, `.aws/` or `.gnupg/`.

`*` stands for any characters, and case does not matter. A pattern without `/` is matched against the
file's own name only, so `secrets*` does not cover `secrets/token.txt`. A renamed file is denied when
either of its names is. `AGENT_BOARD_CHANGES_DENY` only adds to the list; nothing takes an entry off
it. A denied file is still listed, with its name and, where `git` counts them, its added and removed
lines. The list goes by names: **a secret inside a file of another name is shown.**

When a denied file that `git` tracks is gone from the workspace, or from the commits that are shown,
files that share its content are not shown either. Where the server cannot be sure, it shows no diff
at all.

A denied file's content is **not** recognised under another name in these cases:

- a file that `git` never tracked;
- a copy whose original still stands, also when the original was overwritten in place;
- only a small part of it, less than about a quarter, carried into a larger change;
- one deleted in an earlier commit than those shown, such as one deleted in one task's commit and
  brought back under another name in a later task's (the phase's answer recognises that);
- a plain file moved to a denied name that `git` has not seen: the deletion of the plain file still
  shows its old content;
- content that is encoded or mostly rewritten;
- a `filter` attribute removed together with the file;
- a change in the short moment of the read.

Whoever can reach the board can read the changes of a session's initiative, as they can read its plan
today.
