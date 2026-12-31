# The initiative plan

A session that carries out an initiative names a directory with a `PHASES.json` and, in one directory
per phase, a `TASKS.json`. The board reads both and never writes them. This document is the plan
contract: what the board reads of the two files, who writes each field and when, and what the
initiative section says of a phase and of a task.

Words used here:

- **closing step**: a task after the phase's last verification.
- **user task**: a task of type `user`.
- **coordinating session**: the session that carries out the phase and launches its agents.

## The fields

Any other field is ignored. A text longer than its bound is cut. "Word" is a text of at most 80
characters; a word the board does not know is kept as written.

### `PHASES.json`

The planner is the skill `plan-phases`, the coordinating session follows `implement-phase`.

| Field                   | Form                                                         | Written by, and when                                                                         |
| ----------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------------------------------- |
| `initiative`            | text, at most 300 characters; else the directory's name      | planner, when it creates the file                                                            |
| `phases`                | list, at most 500 entries                                    | planner                                                                                      |
| `phases[].id`           | number or text, at most 80 characters; required              | planner                                                                                      |
| `phases[].title`        | text, at most 300 characters                                 | planner                                                                                      |
| `phases[].dir`          | name of one directory beside the file                        | planner                                                                                      |
| `phases[].blockedBy`    | list of phase ids                                            | planner                                                                                      |
| `phases[].upstreamGate` | word: `none`, `merged`, `deployed`                           | planner                                                                                      |
| `phases[].status`       | word: `pending`, `in_progress`, `completed`                  | planner: `pending`; coordinating session: when the first task starts and when all are closed |
| `phases[].branch`       | text, at most 300 characters, or null                        | planner: null; coordinating session: when the phase is pushed; read to find the changes      |
| `phases[].prUrl`        | `http` or `https` address, at most 2,048 characters, or null | planner: null; coordinating session: when the pull request is opened                         |
| `phases[].commitUrl`    | `https://github.com/<owner>/<repo>/commit/<sha>`; optional   | coordinating session: when a phase without a pull request is pushed                          |
| `phases[].startedAt`    | time; optional                                               | coordinating session: with the status `in_progress`                                          |
| `phases[].completedAt`  | time; optional                                               | coordinating session: with the status `completed`                                            |
| `phases[].description`  | text, at most 300 characters; optional                       | planner                                                                                      |
| `phases[].baseCommit`   | commit id; optional                                          | coordinating session: when the phase starts, and again at each rebase                        |
| `phases[].repository`   | absolute path; optional                                      | planner                                                                                      |

`dropped` and `reverted` are further words for a phase's `status`, written by hand.
The board shows such a phase in no list and no count.

### `TASKS.json`

The splitter is the skill `split-phase`, the reviewer the agent `prd-phase-verifier`. The reviewer
also appends the fix tasks and the next verification once its findings are approved, with the same
fields as the splitter.

| Field                     | Form                                                                    | Written by, and when                                                                                                 |
| ------------------------- | ----------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------- |
| `tasks`                   | list, at most 200 entries                                               | splitter, when it splits the phase; empty from the start of a split until then, and after a split that was given up  |
| `splitStartedAt`          | time; optional                                                          | splitter, at its first step, into a file with an empty `tasks`, when the phase has no task file or one without tasks |
| `tasks[].id`              | number or text, at most 80 characters; required                         | splitter                                                                                                             |
| `tasks[].title`           | text, at most 300 characters                                            | splitter                                                                                                             |
| `tasks[].type`            | word: `implementation`, `verification`, `user`, `delivery`, `check`     | splitter                                                                                                             |
| `tasks[].model`           | word; absent on `user` and `delivery` tasks                             | splitter                                                                                                             |
| `tasks[].blockedBy`       | list of task ids of the same phase                                      | splitter                                                                                                             |
| `tasks[].status`          | word: `pending`, `in_progress`, `completed`, `dropped`                  | splitter: `pending`; coordinating session: at each start, end and drop                                               |
| `tasks[].review.outcome`  | word: `passed`, `issues_found`                                          | reviewer, when the review is finished                                                                                |
| `tasks[].review.decision` | text, at most 300 characters: `pending`, `approved`, `ignored`, or null | reviewer: `pending`, or null when passed; coordinating session: when the findings are decided                        |
| `tasks[].startedAt`       | time; optional                                                          | coordinating session: with the status `in_progress`                                                                  |
| `tasks[].completedAt`     | time; optional                                                          | coordinating session: with the status `completed`                                                                    |
| `tasks[].description`     | text, at most 300 characters; optional                                  | splitter                                                                                                             |
| `tasks[].workspace`       | absolute path; optional                                                 | coordinating session: when the task's own `-task-<id>` workspace is created                                          |
| `tasks[].baseCommit`      | commit id; optional                                                     | coordinating session: when that workspace is created, and again when the commit is rewritten; unused                 |
| `tasks[].commitId`        | commit id; optional                                                     | coordinating session: when the task's report is accepted, and again when it is rewritten                             |
| `tasks[].commitMessage`   | one line, at most 300 characters; optional                              | splitter                                                                                                             |
| `tasks[].result`          | text, at most 300 characters; optional                                  | coordinating session: when it accepts the task as done                                                               |
| `now.text`                | text, at most 300 characters; optional                                  | coordinating session: with `now.since`, when it stops at a gate; it removes `now` when work goes on                  |
| `now.since`               | time; required with `now.text`                                          | coordinating session: with `now.text`                                                                                |

`now` is the plan's own sentence on what the phase waits for, and `result` says in one sentence what
came of a task. The board says `now` on the phase, and on the task the phase stands at (see
[What a task's row says](#what-a-tasks-row-says)). A program that does not know them ignores them.
A `now` that lacks a `text` that is
not blank, or a `since` that is a time, cannot be used and counts as one field left out. The board's
answer about a plan has no `now`; a task there has `result` where the file has one.

A commit id is 40 or 64 lower-case hexadecimal digits. A `commitMessage` is the subject that the
task's commit is to have; it is compared whole, so a longer one, or one with a control character,
counts as left out. The server sends none of `repository`, `baseCommit`, `commitId`, `commitMessage`
and `workspace` to a page; [What is told of the changes](#what-is-told-of-the-changes) says what
they are read for. A task's `baseCommit` is accepted and not used to find its commit.

## The rules

- A task's `type` says who does it. `implementation` and `verification` are the work and its review.
  `user` is what only the user can do: a choice, an install, a go, applying a text. `delivery` is
  the coordinating session's own closing step: the push or the pull request, and the wait for CI.
  `check` is an agent's check that changes no source, such as a check on the host. `user` and
  `delivery` tasks have no `model` and no commit. A `check` task has a `model` and no commit of its
  own.
- The tasks after the last verification are the phase's closing steps. A verification is blocked by
  every earlier `implementation` and `verification` task, and by a `user` task only where the
  reviewed work needs it. It never needs a closing step closed.
- A `user` task is set `completed` only on the user's word or on a fact that shows it, said in its
  `result`. A step the user declines, and a closing step replaced by a fix round, is `dropped`. The board
  does not show a dropped task, in no list and no count. It may stay in the file or be removed from
  it, and the board reads both. One that stays satisfies a `blockedBy` as a completed one does. The
  id of a removed task is taken out of every `blockedBy` and is not used again. A phase in progress
  with an empty `tasks` reads "not split into tasks yet", so a session never leaves the list empty.
- A phase is `in_progress` from the moment its first task is. It is `completed` only when every task
  is `completed` or `dropped`, the closing steps and the user's among them.
- **A phase starts only once each phase in its `blockedBy` is fully finished**, that is `completed`.
  The gates `merged` and `deployed` ask for more: the pull requests of those phases are merged, or
  their work is deployed. They are gates of the later phase, not closing steps of the earlier one.
  For a phase without a pull request, `merged` is satisfied when the commit of its `commitUrl` is on
  the default branch. Whoever starts the later phase checks that; the board does not, and counts
  such a blocker as satisfied once it is `completed`.
  A dropped or reverted phase satisfies a `blockedBy` as a completed one does, whatever the gate.
- A dropped or reverted phase is removed from the files in this order: its id out of every other
  phase's `blockedBy`, then its entry out of `PHASES.json`, then its directory. A blocker that no
  entry has counts as unfinished, so a phase that still named the removed one would wait for ever.
  Ids are not reused, so they may have gaps. The board removes nothing itself.
- A phase delivered without a pull request records `commitUrl`, the pushed commit's address, beside
  `branch`.
- The splitter writes `splitStartedAt` at its first step into a file with an empty `tasks`, and the
  file with the tasks replaces that one at the end of the split. The field may stay there and then
  means nothing. A splitter that gives up writes the file back to an empty `tasks` without the field.
  It never deletes the file: a file that is gone makes the row warn "TASKS.json is missing". A later
  split writes the time anew.
- No work of a phase is outside its task list, and no agent starts on a task that the file does not
  show as `in_progress`.
- No field says what a task waits for. The board derives that, and what a phase waits for, so it
  cannot lag behind a status. The one exception is the `now` line of a `TASKS.json`, which the board
  says only while nothing contradicts it (see the note on line 14a, and for a task
  [What a task's row says](#what-a-tasks-row-says)).
- A file without the newer fields and types is valid and means what it always meant. A value that
  cannot be used, such as a time or a `description` that is not one, is counted as left out.

## Times, descriptions and the order

- Times are RFC 3339 in UTC, taken from the system clock with `date -u +%Y-%m-%dT%H:%M:%SZ` in the
  step that sets the status: `startedAt` with `in_progress`, `completedAt` with `completed`. If it
  happens again, the time is written again. The board also reads another UTC offset.
- `splitStartedAt` is taken from the system clock with the same command, at the splitter's first
  step. A value that is no time, or is more than 5 minutes ahead when the file is read, is left out
  and counted as one field, and stays so until the file changes. `null` is no value and is not
  counted.
- The board's answer gives a phase `splitStartedAt`, as `YYYY-MM-DDTHH:MM:SSZ`, only while the phase
  is being split, also when its sentence says that the split is not finished. An older server sends
  none.
- They are wall-clock times of when the status was recorded. The end of a `user` task is when it was
  recorded, a `delivery` includes the wait for CI, a verification stays started while its decision is
  awaited, tasks side by side can share an end, and a phase's times span its waits.
- A `description` is 1 to 3 plain sentences on what the reader gets, without file names or paths, at
  most 300 characters, text only. Whoever reaches the page can read it, so it holds no secret.
- The board's answer gives a completed phase `ended`, the key of its order, which is never shown. It
  is the recorded `completedAt`, else the time the phase's `TASKS.json` last changed, else left out.
  So it may be estimated: a later edit or a copy of an old `TASKS.json` lifts that phase in the
  order.
- The answer gives every phase that is not `completed` the list `waitsFor`, empty where it waits for
  nothing: the blockers that line 7 below counts as not satisfied. The order of open phases comes
  from these. Phases of equal depth have no recorded order, and the board cannot know whether
  something is deployed.

## What a phase's row says

The first line that applies wins. The mark is one of `done`, `running`, `waiting`, `open`, `warn` and
`other`.

The page takes a sentence, of a phase or of a task, as asking the user where its mark is `waiting`
and it opens with "waits for you" (`web/src/rules/step-sentences.ts`). A new wording for that needs a
change of the page's rule. So a `now` line that opens with "waits for you" is drawn as asking the
user, as the board's own such lines are.

| #   | When                                                                                                                                 | Text                                                                                                                                                                                                                  | Mark                                                               | Short form                                                                           |
| --- | ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| 1   | its `TASKS.json` cannot be read                                                                                                      | the problem's text and since when; if an earlier reading is shown, also its time                                                                                                                                      | `warn`                                                             | as the text                                                                          |
| 2   | `completed`, a task neither `completed` nor `dropped`                                                                                | "marked done, but Task 13 is not", "marked done, but Tasks 13 and 14 are not"                                                                                                                                         | `warn`                                                             | as the text                                                                          |
| 3   | `completed`, GitHub says its pull request is open or closed unmerged                                                                 | "done, pull request not merged", "done, pull request closed"                                                                                                                                                          | `done`                                                             | as the text                                                                          |
| 4   | `completed`, its pull request's state could not be read                                                                              | "done, state of the pull request not known"                                                                                                                                                                           | `done`                                                             | as the text                                                                          |
| 5   | `completed`                                                                                                                          | "done"                                                                                                                                                                                                                | `done`                                                             | empty                                                                                |
| 6   | `pending`, a task in progress or done                                                                                                | "marked not started, but Task 2 is in progress", "marked not started, but Task 1 is done": the first in progress, else the first done                                                                                 | `warn`                                                             | as the text                                                                          |
| 7   | `pending`, a blocker neither `completed` nor dropped, or the gate is `merged` and GitHub says a blocker's pull request is not merged | "waiting for Phases 4 and 5", with " to be merged" or " to be deployed" by the gate, and an ending of the note on lines 7, 8 and 10                                                                                   | `waiting`                                                          | "after 4 and 5", every blocker named, with an ending of the note on the short forms  |
| 8   | `pending`                                                                                                                            | "not started", with an ending of the note on lines 7, 8 and 10                                                                                                                                                        | `open`                                                             | "not started", with an ending of the note on the short forms                         |
| 9   | `in_progress`, a blocker not finished                                                                                                | "in progress, but Phase 5 is not done", "in progress, but Phases 4 and 5 are not done": every unfinished blocker is named                                                                                             | `warn`                                                             | as the text                                                                          |
| 10  | `in_progress`, no task list                                                                                                          | "in progress, not split into tasks yet"; while the phase is being split, "in progress, being split into tasks" or "in progress, its split into tasks is not finished"                                                 | `running`; `other` while the session is idle or has ended          | the text without "in progress, ", with an ending of the note on the short forms      |
| 11  | `in_progress`, an unrecorded step (see the note on line 11)                                                                          | "you did Task 13, but the session has not recorded it", for a `decision` "you answered Task 14, but the session has not recorded it"; with several, "you did Task 13 and 1 more, but the session has not recorded it" | `waiting`; `warn` once closed and the session is idle or has ended | "you did Task 13, not recorded yet"; more in the note on the short forms             |
| 12  | a review with findings and no decision                                                                                               | "waits for you: the decision on the review"                                                                                                                                                                           | `waiting`                                                          | as the text                                                                          |
| 13  | a `user` task that is ready                                                                                                          | "waits for you: " and the task's title                                                                                                                                                                                | `waiting`                                                          | "waits for you: " and the whole title                                                |
| 13a | a task in progress whose agents wait at a permission dialog (see the task's rows)                                                    | "waits for you: a permission in the terminal"                                                                                                                                                                         | `waiting`                                                          | "waits for you: a permission"                                                        |
| 14  | a `delivery` task in progress, or all tasks done with a `commitUrl`; the checks are not green                                        | "waits for CI: running", "CI failed", "no checks reported yet", "waits for CI: state not known"                                                                                                                       | `waiting`; "CI failed" is `warn`                                   | as the text, but "waits for CI" while they run                                       |
| 14a | `in_progress`, the file's `now` line still holds (see the note on line 14a)                                                          | the line's `text`                                                                                                                                                                                                     | `waiting`                                                          | as the text                                                                          |
| 14b | `in_progress`, nothing has worked on the phase for 10 minutes (see the note on line 14b)                                             | "nothing has worked on this since 14:05", then, with tasks in progress, " · Task 13 Fix Pane Keys" or " · 3 tasks in progress"                                                                                        | `warn`                                                             | "nothing has worked on this since 14:05"                                             |
| 15  | a task in progress                                                                                                                   | "working: " and the task's title; "its session is idle · " or "its session has ended · " and the title; or "nothing heard for 12 min", " · " and the title                                                            | `running`; `other` where it says no "working"                      | empty; or "its session is idle", "its session has ended", "nothing heard for 12 min" |
| 16  | an open item of the session names the phase                                                                                          | "waits for you: " and the item's title                                                                                                                                                                                | `waiting`                                                          | "waits for you: " and the whole title                                                |
| 17  | tasks left, none in progress                                                                                                         | "next: Task 7 " and its title: the first that is ready, else the first left                                                                                                                                           | `open`                                                             | "next: Task 7"                                                                       |
| 18  | all tasks done, none of the above                                                                                                    | "next step not planned yet · Task 5 Add The Parser finished at 14:05"; without a recorded time "… · Task 5 Add The Parser finished", without a finished task "… · no task is left"                                    | `open`                                                             | "next step not planned yet"                                                          |

- **The short forms.** `says` of a phase holds the sentence as `text`, the `mark`, and `short`: what is
  left to say where the page already shows the phase's title, status and tasks. It is always there,
  and empty where nothing is left to say. A task's `says` that ends in how long it has been true, of
  a running call whose start is known or of a report not recorded yet, also holds that sentence in
  two halves: `short`, without the time, and `since`. Any other task's `says` and a timeline's `now`
  have no `short`. An older server sends none at all.
  - Line 7 says the gate only where the `pending` phases that wait for others do not all have the
    same one: "after 99 is deployed", "after 117 and 122 are merged". A phase without a gate still
    says "after 117" there.
  - Lines 7 and 8 end with " · being split into tasks" or " · its split into tasks is not finished"
    while the phase is being split, and with nothing when it is merely not split yet.
  - Line 10 ends with " · its session is idle" or " · its session has ended" when that is so.
  - Line 11 with several steps: "you did Task 13 and 1 more, not recorded yet". One answer alone is
    "you answered, not recorded yet", several are "you answered Task 14 and 1 more, not recorded yet".
  - The last "and" and the number after it are joined by a no-break space, as a number and its unit
    are.
- Any other `status` has its text as its short form.
- **What the page adds to the short form** on a phase's row: before it the task count, such as "9 of
  16 tasks", and then "working for 2 h" where the phase is in progress with the mark `running`,
  counted from `startedAt`, and while it is being split from `splitStartedAt`. A completed phase with
  an empty `short` says "finished 2 d ago", or "done" without a recorded end. The `short` of a phase
  in progress with the mark `waiting` has three lines at most on the row; the phase's sheet has it
  whole.
- Lines 3, 4 and 14: what has not been read or cannot be read is not known, and so is a `prUrl`
  that is not a GitHub pull request address.
- Lines 7 and 8 end with ", not split into tasks yet" when the phase has no task list. A list that is
  empty in the file counts as none. A phase whose tasks are all listed as dropped is split: it does
  not say so, and in progress it says line 18 unless an earlier line applies. Both are sent as an
  empty list; the sentence tells them apart.
- Lines 7, 8 and 10: a phase is **being split** when its status is `pending` or `in_progress`, it has
  no task, listed or dropped, and its task file has a usable `splitStartedAt`. Then ", not split
  into tasks yet" is ", being split into tasks" instead, and, when that time is more than 24 hours
  old, ", its split into tasks is not finished". The mark of the row does not change. A split that
  waits for an approval overnight reads as not finished, which is true and does not say that it died.
- Line 7: a dropped or reverted blocker is satisfied under every gate and is not named. One that no
  entry has is not satisfied.
- Any other `status` is shown as written, with underscores as spaces, and a missing one as "no
  status". The mark is `other`. A dropped or reverted phase has no row, so this is never said of
  one.
- `completed` is done. `dropped` is neither left nor open, and a task `reverted` counts as `dropped`.
  A dropped task has no row.
- A task is ready when it is `pending` or `in_progress`, each of its blockers is `completed` or
  `dropped`, and the phase itself has nothing to wait for by line 7. A blocker that no entry has is
  not satisfied.
- Line 9: a blocker is finished when it is `completed`, `dropped` or `reverted`. One that no entry has
  is not finished. The gate plays no part.
- Line 11: an item can name, with `task`, the id of a task of the phase it names with `phase`. A step
  is unrecorded when its `user` task is neither `completed` nor `dropped` (`reverted` counts as
  `dropped`), an item of the phase which the user handed back (ticked or answered) names it, and no
  open item of the phase which the user has not handed back does: the open question wins, by the lines
  that say "waits for you". The task need not be ready.
  - An item counts as handed back when its kind is `action` or `decision`, it names both `phase` and
    `task`, the user handed it back and its `status` is not `dropped`.
  - Left out are an action an agent marked done (`user.by` is `agent`), an item of which it cannot be
    told whether it was handed back, one whose `task` is the id of no task of the phase, and one of a
    phase without a task list.
  - With several such tasks, the first in the order of the task list gives the verb, followed by
    " and 1 more" with the number of the others.
  - The mark is `warn` when the item is closed (`status` `done`) and the session has ended or is
    idle, as the note on line 15 has these words, and `waiting` otherwise. A closed item alone does
    not warn, since the board closes a handed-back item when its message reaches the session, which
    may only then begin to work on the step. With several tasks the mark is `warn` if that holds for
    any of their items. Where several handed-back items name one task, the first in the board's order
    gives the verb, and the mark is `warn` if it holds for any of them.
- Line 12 is a `verification`, not dropped, whose review has an `outcome` other than `passed` and
  whose `decision` is absent or `pending`.
- Line 14 asks for the checks of `commitUrl`, without one for those of `prUrl`. Without either it does
  not apply. Green checks say nothing, and the next lines are tried.
- Line 14a: the `now` line is said as written, cut at 300 characters. It no longer holds once any of
  these is so, and the next lines are tried:
  - a `startedAt` or `completedAt` of a task of the phase, dropped ones included, is at or after
    `since`, in whole seconds;
  - a task agent of the phase, or a helper of one, was heard of after `since`, or a call of one still
    runs. The phase's coordinating agent and its helpers do not count: that agent writes the line. A
    helper of it that enters a task's workspace is tied to that task and does count.

  A line whose `since` lies ahead is said once that time comes, and is not counted as left out. With
  `AGENT_BOARD_TASK_ACTIVITY=off` the agents are followed all the same, so a task agent still ends
  the line. Lines 9 to 14 come before it.

- Line 14b needs all of these:
  - the session is idle, as the note on line 15 has the word, and sends an event of every call;
  - the session's last turn was neither interrupted nor ended in a failure;
  - `AGENT_BOARD_TASK_ACTIVITY` is not `off`;
  - no open item of line 16 names the phase;
  - at least one agent is tied to the phase, the coordinating agent and helpers included, and no call
    of any of them runs;
  - none of their calls that the board lost sight of began at or after the time the session became
    idle.

  The time it names is the latest of: the last event of those agents, the time the session became
  idle, and every `startedAt` and `completedAt` of the phase's tasks, dropped ones included. The line
  is said once that time is 10 minutes old. After the time, with one task in progress it names that
  task, with more their number. It comes before lines 15 to 18, so it also stands in place of
  "next: …".

- Lines 14b and 18 give a time as "14:05" in the host's time zone, with the date before it,
  "2026-03-04 14:05", when that is not today.
- Line 15: several tasks in progress give the first and " and 2 more". The session is the one that
  named the initiative. It has ended when it is not live, and is idle when its state is `your_turn`.
  Any other state, or none, counts as at work. An idle or ended session is named first, "its session
  is idle · " and the title, and the mark is `other`.
- Line 15, when the agents of every task in progress are silent, so that by itself each of their
  rows says "nothing heard for 12 min": the phase says "nothing heard for 12 min · ", with the minutes of the one heard
  last, then the title, or for several tasks their number as "3 tasks". The mark is `other`.
- Line 15, otherwise, while a task in progress has agents at work, as the note under the task's rows
  has it: one task in progress gives "working: ", its title, then " · " and what the task says by
  itself, left out where that is "in progress". Several give "working: 3 tasks".
- Line 18: of the `completed` tasks it names the one with the latest `completedAt`, and where none
  has one, the last in the order of the task list.
- Lines 13, 14b, 15, 17 and 18: a task's title is whole in the `text` of the phase. Where a text is
  cut at its bound, the cut never parts a grapheme and leaves no space before the `…`.
- Line 16 is an item of kind `action` or `decision` that is open and not handed back yet, and whose
  `phase` is the phase's id. Its title, or without one its id, is cut at 300 characters in `text`;
  the short form has it whole.

## The groups of the phases

The summary counts the phases as `groups`: `waiting`, `work`, `next` and `completed`. Each phase is in
exactly one, so the four add up to `total`. The page puts its rows under the same four labels
(`groupOf` in `web/src/rules/initiative-section.ts`), and both sides are tested with the cases of
`web/tests/fixtures/initiative-groups.json`. The first that applies wins:

| Group       | Which phases                                                                                                                                                 |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `completed` | `completed`, and the mark is not `warn`                                                                                                                      |
| `waiting`   | the mark is `waiting` and the sentence opens with "waits for you"                                                                                            |
| `work`      | `completed` or `in_progress`; or the mark is `running`; or the sentence opens with "waits for CI: ", "no checks reported yet", "you did " or "you answered " |
| `next`      | any other                                                                                                                                                    |

An older server sends no `groups`.

## What a task's row says

The task's title is on its row already, so the text does not repeat it. Again the first line that
applies wins. The row of an unrecorded step has the mark of its own item, by the rule of the note on
line 11. A task blocked by that step keeps "waiting for Task 13". A dropped task has no row, so "the
status as written" is never said of one.

| When                                         | Text                                                                          |
| -------------------------------------------- | ----------------------------------------------------------------------------- |
| `completed`                                  | "done"                                                                        |
| an unrecorded step of a phase `in_progress`  | "done by you, not recorded", for a `decision` "answered by you, not recorded" |
| its own review has findings and no decision  | "waits for you: the decision on the review"                                   |
| a ready `user` task of a phase `in_progress` | "waits for you"                                                               |
| a `delivery` task in progress                | the text of line 14, else as any other task in progress                       |
| a permission dialog is open for its agents   | "waits for you: a permission in the terminal"                                 |
| an open item names it (see below)            | "waits for you: " and the item's title                                        |
| in progress, the `now` line holds (below)    | the line's `text`, then " · since 16:04"                                      |
| the turn of its task agent is over           | "its agent has reported, not recorded yet", then " · 6 min"                   |
| a command or a launch of its agents runs     | what it is for, else "a command" or "an agent", then " · 6 min"               |
| nothing heard of its agents for 10 minutes   | "nothing heard for 12 min"                                                    |
| reads and searches of an agent came last     | "read a file", "read 4 files"                                                 |
| any other call of its agents came last       | "edited a file", "last: " or "started: " and what it is for, "used WebFetch"  |
| any other task in progress                   | "its session is idle" or "its session has ended", else "in progress"          |
| `pending` with unsatisfied blockers          | "waiting for Tasks 3 and 4"; a dropped blocker is satisfied and not named     |
| `pending`, the `now` line holds (below)      | the line's `text`, then " · since 16:04"                                      |
| ready `pending`, the session idle or ended   | "ready since 16:04 · its session is idle" or "… · its session has ended"      |
| ready `pending`, left alone without a reason | "ready since 15:01, not started; the plan does not say why"                   |
| ready `pending`                              | "ready since 16:04"                                                           |
| `pending`, otherwise                         | "not started"                                                                 |
| anything else                                | the status as written                                                         |

- The rows of the permission dialog and of what the agents do, from the turn that is over to the
  last call, are those of a task in progress, other than a `delivery`, whose agents are at work: at least one agent is tied to it (see [Where a
  workspace lies](#where-a-workspace-lies)) and the session is neither ended nor idle. Otherwise the
  row reads as that of any other task in progress. It reads "in progress" also while no call of its
  agents is known.
- Their mark is `running`, that of the permission dialog `waiting` and that of the silence `other`.
  A row that says "its session is idle" or "its session has ended" has the mark `other`.
- The task agent meant is the one with the latest event. Among several open dialogs or running calls
  its own comes first. The minutes are whole ones, and are left out under one minute.
- In every sentence, the number and `min` are joined by a no-break space (U+00A0). So is the "·" to
  what stands before and after it in a task's "… · since 16:04" and "ready … · its session …", so
  that no line begins or ends with the dot. The dots of a phase's row have ordinary spaces.
- A call's description is whole, up to the 200 characters of a line, in the sentence of a task's row,
  and so of its phase, as in the timeline's lines and `waitsOn`; the minutes follow it. The page
  shows a running call's description in a task's row in two lines at most, and beside it how long the
  call has run, as a part of its own that is always in sight.
- A call that has ended is said by its description after "last: ", without minutes. One that still
  runs, and is neither a command nor a launch, is said by its description alone.
- The rows of an open item, of the `now` line and of a ready `pending` task are said only in a phase
  `in_progress`. A task is ready by the rule of the notes on a phase's row. "not started" is left
  for a `pending` task whose phase is not `in_progress` or itself waits for a phase.
- An open item is said on the task it names with `phase` and `task`, while that task is in progress
  or is ready and `pending`. It is an item as line 16 has it. Of several, the first in the board's
  order is said, with its title whole. A `pending` task with an unfinished blocker says "waiting for
  Task 3" instead.
- The `now` line holds by the rule of the note on line 14a. Its `text` is trimmed and loses one full
  stop at its end; the time is its `since`. Every task in progress says it. With no task in
  progress, only the first ready `pending` task of the list does. Tasks of every type count for
  that: where the first is a `user` task, which says "waits for you", no task says the line.
- The mark is `waiting` for an open item and for the `now` line, and `open` for a ready task. A text
  that opens with "waits for you" is drawn as asking the user, as for a phase (see
  [What a phase's row says](#what-a-phases-row-says)).
- The time of "ready since" is the latest `completedAt` of the task's `completed` blockers, and is
  given only if each of them has one that is not ahead. Without a `completed` blocker it is the
  `startedAt` of the phase. Without such a time the row says "ready", or for an idle session "ready ·
  its session is idle".
- "not started; the plan does not say why" needs all of these:
  - the task has a time of "ready since";
  - no task of the phase is in progress;
  - that time, and every `startedAt` and `completedAt` of the phase's tasks, dropped ones included,
    is at least 10 minutes old;
  - the phase has no review that awaits its decision, no unrecorded step and no ready `user` task;
  - its `now` line does not hold, and no open item names the phase;
  - the session is at work: it has not ended, and is not idle, waiting at a dialog or in an unknown
    state.

  Every ready task of the phase then says it, each with its own time of "ready since".

- A time is given as "16:04" in the host's time zone, with the date before it when that is not
  today. The rows of an open item, of the `now` line and of a ready task have no `short` and no
  `since` in the task's `says`.
- The phase's sentence and the `now` of a task's timeline go on telling what the task's agents do,
  whatever an open item or the `now` line puts on the task's row.
- The board loses sight of a call that was open when the server restarted. One that began at or after
  the last event told of its agent may still run and is said after "started: "; an earlier one is
  said after "last: ".

## Where a workspace lies

This is a contract between whoever makes the workspaces and the board. The board ties an agent to a
phase or a task by the workspaces the agent entered, with `workspace.sh enter`, or edited in, with
`Edit`, `Write` or `NotebookEdit`. Naming a workspace in a command, or reading in it, ties nothing. A
workspace is told by the form of its path alone, one of:

- `$HOME/code/.jj-workspaces/<group>/<repository>/<name>`
- `<parent>/.jj-workspaces/<repository>/<name>`
- `<repository>/.worktrees/<name>`

| Name                           | Whose                                           |
| ------------------------------ | ----------------------------------------------- |
| `<slug>-phase-<n>`             | the coordinating agent of phase `<n>`           |
| `<slug>-phase-<n>-task-<id>`   | the task agent of task `<id>` of that phase     |
| `<slug>-phase-<n>-fix-<id>`    | an agent that fixes what was found in that task |
| `<slug>-phase-<n>-review-<id>` | an agent that reviews for that task             |

- `<slug>` is `initiative` of `PHASES.json`, without it the directory's name.
- A task's `workspace` ties too: the workspace of exactly that path, and, where one of the two lies in
  `.worktrees`, one of the same name.
- An agent that used the workspace of one phase is its coordinating agent, whatever task workspaces it
  used besides. Else an agent that used the workspaces of one task is that task's agent.
- An agent that used none is a helper of the nearest agent above it, by who launched whom, that used
  one: of its task, or of its phase.
- An agent that used the workspaces of several tasks, or of several phases, has no tie.
- A dropped task keeps its ties: its agents count for its phase.

## What is told of the agents

Both answers are under `/api/sessions/<sid>/initiative/phases/<n>`. Times are
`YYYY-MM-DDTHH:MM:SSZ`. `stamp` changes when anything else in the answer does. Later versions only
add members and values.

### A task's timeline

`GET /api/sessions/<sid>/initiative/phases/<n>/tasks/<id>/timeline`, with `?before=` and the value of
`earlier` for the lines before those of an answer.

```json
{
  "stamp": "5f0c2a9b7d41e386",
  "reports": true,
  "setting": "full",
  "tied": true,
  "now": {
    "text": "Run the parser tests · 3\u00a0min",
    "mark": "running",
    "since": "2026-03-04T10:12:00Z"
  },
  "lastEventAt": "2026-03-04T10:12:00Z",
  "waitsOn": null,
  "calls": { "edits": 3, "commands": 1, "failedCommands": 0, "readsAndSearches": 5, "others": 1 },
  "launches": 1,
  "agents": { "taskAgents": 1, "helpers": 1, "atLeast": [], "sum": 2 },
  "lines": [
    {
      "kind": "reads",
      "at": "2026-03-04T10:01:00Z",
      "agent": "a1",
      "text": "read 5 files",
      "count": 5,
      "marks": []
    },
    {
      "kind": "edit",
      "at": "2026-03-04T10:05:00Z",
      "durationMs": 12,
      "agent": "a1",
      "text": "edited a file",
      "count": 3,
      "marks": [],
      "file": "src/parser.rs"
    },
    {
      "kind": "launch",
      "at": "2026-03-04T10:09:00Z",
      "durationMs": 40,
      "agent": "a1",
      "text": "Check the error texts",
      "marks": []
    },
    {
      "kind": "helper",
      "at": "2026-03-04T10:09:01Z",
      "agent": "b2",
      "text": "Check the error texts",
      "marks": []
    },
    {
      "kind": "command",
      "at": "2026-03-04T10:12:00Z",
      "agent": "a1",
      "text": "Run the parser tests",
      "marks": ["running"],
      "command": { "text": "cargo test parser" }
    }
  ],
  "callsNotKept": 0,
  "earlier": null
}
```

| Member         | What it says                                                                                                                                           |
| -------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `reports`      | whether the session reports what its agents do at all                                                                                                  |
| `setting`      | `full`, or `off` while `AGENT_BOARD_TASK_ACTIVITY` has paths and command text dropped                                                                  |
| `tied`         | whether any agent is tied to the task                                                                                                                  |
| `now`          | what the task says by itself, with its mark, only for a task in progress, else null; `since` where the sentence tells of agents and a time is known    |
| `lastEventAt`  | the latest event of the task's agents; left out when there is none                                                                                     |
| `waitsOn`      | null, `{"kind": "permission", "since", "tool", "description"}` (the last two where known), or `{"kind": "record", "since"}` for an unrecorded report   |
| `calls`        | the calls of its agents and helpers, those no longer kept included; `failedCommands` is left out while the session does not send an event of each call |
| `launches`     | the number of its task agents                                                                                                                          |
| `agents`       | `taskAgents`, `helpers`, their `sum`, and `atLeast` (below)                                                                                            |
| `lines`        | at most 500, the newest last                                                                                                                           |
| `callsNotKept` | how many calls of its agents are not kept any more                                                                                                     |
| `earlier`      | what to ask with for the lines before these, or null                                                                                                   |

A line has:

- `kind`: `edit`, `command`, `launch` or `call` for a call; `reads` for reads and searches of an agent
  in a row; `launchedAgain` for a further task agent; `helper`; `resumed` for an agent that was
  started again; `unreadable` for a message of the session that could not be read.
- `at`, when it began, and `text`, what it says.
- `durationMs`, for a call whose duration is known.
- `agent`, the agent's id; `unreadable` has none.
- `launchedBy`, on a `helper` line whose helper was launched by another helper of the task: the id of
  that one.
- `count`: the reads and searches of a `reads` line, or the edits of one file in a row that a line
  stands for when they are more than one.
- `marks`: `running`, `failed`, `interrupted`, `denied` (by the permission rules), `refused` (by the
  user), `unknown` and `outsideWorkspace` (an edit of a file in no workspace).
- `command`: `text`, one line of at most 500 characters, with `cut: true` where it was cut.
- `file`: the path of the edited file in its workspace.

A task that is not in the plan has no timeline, and neither has a dropped one: the answer is 404. A
`before` that is no `earlier` of an answer gives 400, and a plan that has not been read yet 503.

### A phase's agents

`GET /api/sessions/<sid>/initiative/phases/<n>/agents`

```json
{
  "stamp": "1b7e4c0a92d65f38",
  "coordinatingAgents": 1,
  "agentsOfTasks": 7,
  "helpers": 2,
  "atLeast": ["startNotSeen"],
  "sum": 10
}
```

`agentsOfTasks` are the task agents and helpers of its tasks, dropped ones included. `helpers` are
those of its coordinating agents that have no tie to a task. A phase that is not in the plan gives 404.

### When a count is "at least"

`atLeast` is empty when the counts are exact as far as the board can tell, else it says why there can
be more agents:

| Value                  | Why                                                                                                   |
| ---------------------- | ----------------------------------------------------------------------------------------------------- |
| `openLaunch`           | one of the counted agents has a launch whose agent is not known: it still runs, or its end was missed |
| `notEveryCallReported` | the session does not send an event of every call                                                      |
| `startNotSeen`         | one of the counted agents is known without its start                                                  |
| `tooManyAgents`        | the session had more agents than are kept                                                             |
| `begunAnew`            | after a restart of the server nothing of the session's earlier activity could be taken up             |

A count can be short without saying so:

- A helper that a coordinating agent launched for a task, and that never entered or edited in the
  task's workspace, is counted with the phase.
- An agent that worked in the workspaces of several tasks is counted with none.
- Agents whose events were lost while the server was down are not counted.
- Events that came before the session named the initiative are not kept.
- An agent that has used no workspace of the plan, and was launched by none that has, is not counted.

### What is kept

At most 1,000 entries of an agent and 5,000 of a session, an entry being a call or a folded run of
reads and searches. Beyond that the oldest reads and searches are folded into one entry, else the
oldest entry goes; the calls stay counted. At most 2,000 agents of a session are known. An answer has
at most 500 lines. After a restart a call that was open reads as `unknown`, and an open permission
dialog is lost.

## What is told of the changes

The files that a task or a phase has changed are read from the phase's repository when a request asks
for them. These are the four addresses, under `/api/sessions/<sid>/initiative/phases/<n>`; all are
read with `GET`:

| Address                    | Query          | Answers with                                           |
| -------------------------- | -------------- | ------------------------------------------------------ |
| `/tasks/<id>/changes`      |                | the changes of the task                                |
| `/tasks/<id>/changes/file` | `path`         | one file of them, with its diff                        |
| `/changes`                 |                | the changes of the phase, and the files of each commit |
| `/changes/file`            | `path`, `task` | one file of the phase, or, with `task`, of that task   |

A request that is wrong is refused: 404 `this session names no initiative`, `the plan has no such
phase` or `the plan has no such task` (the last also where a task's address names an unknown phase),
400 `path must name a changed file` or `the file is not one of the changed ones`, and 503 `the
initiative has not been read yet`. A phase or task id in the address that does not decode matches no
address. Everything else is answered as `changes`, `file` or `unavailable`.

### The answers

A task, still in its working files. From a commit, `from` is `commit`, `subject` is the commit's
subject and `url` is its page, where there is one:

```json
{
  "changes": {
    "from": "workingFiles",
    "files": [
      {
        "path": "src/greeting.txt",
        "change": "modified",
        "added": 1,
        "removed": 1,
        "diff": { "state": "shown", "text": "diff --git a/src/greeting.txt ..." }
      }
    ],
    "moreFiles": 0,
    "sum": { "files": 1, "added": 1, "removed": 1, "uncounted": 0 }
  }
}
```

A phase. `endsAt` is the subject of its last commit and `compareUrl`, where there is one, the page
that compares its head with its base. `tasks` has one entry for each commit, the oldest first;
`task` is left out where it is not certain whose commit it is. The files of an entry have their
states and never the text of a diff:

```json
{
  "changes": {
    "endsAt": "Add a greeting",
    "compareUrl": "https://github.com/example/demo/compare/<base>...<head>",
    "files": [
      {
        "path": "greeting.txt",
        "change": "added",
        "added": 1,
        "removed": 0,
        "diff": { "state": "shown", "text": "diff --git a/greeting.txt ..." }
      }
    ],
    "moreFiles": 0,
    "sum": { "files": 1, "added": 1, "removed": 0, "uncounted": 0 },
    "tasks": [
      {
        "task": "1",
        "subject": "Add a greeting",
        "url": "https://github.com/example/demo/commit/<id>",
        "files": [
          {
            "path": "greeting.txt",
            "change": "added",
            "added": 1,
            "removed": 0,
            "diff": { "state": "onRequest" }
          }
        ],
        "moreFiles": 0,
        "sum": { "files": 1, "added": 1, "removed": 0, "uncounted": 0 }
      }
    ]
  }
}
```

One file. `path` in the query has to be exactly that of a changed file. A diff that was `folded` or
`onRequest` comes with its text, unless it may not be shown after all; any other state comes as it
is. With `task`, `/changes/file` finds that task's changes as the task's own address does.

```json
{
  "file": {
    "path": "new-name.txt",
    "oldPath": "old-name.txt",
    "change": "renamed",
    "added": 0,
    "removed": 0,
    "diff": { "state": "shown", "text": "diff --git a/old-name.txt b/new-name.txt ..." }
  }
}
```

Where there is nothing to show:

```json
{ "unavailable": { "kind": "notRecorded", "reason": "commitNotFound" } }
```

### A file

- `path` is relative to the top of the repository, and `oldPath` is there for a rename. What is not
  UTF-8 in a name is replaced, so such a file cannot be asked for.
- `change` is `added`, `modified`, `deleted`, `renamed` or `typeChanged`; a file in conflict reads
  `modified`.
- `added` and `removed` count lines. They are left out together where the lines are not counted: a
  binary file, a submodule, a file that a filter transforms, one that is not read, and a new file on
  the deny list.
- `sum` is over all changed files, those not listed included. `uncounted` says how many of them have
  no counts. `moreFiles` says how many are not listed.

The states of `diff`:

| `state`     | Meaning                                                                                                                   |
| ----------- | ------------------------------------------------------------------------------------------------------------------------- |
| `shown`     | `text` is the diff.                                                                                                       |
| `folded`    | Kept until asked for, as it is seldom read: lock files, minified files, `vendor/`, `dist/` and files marked as generated. |
| `onRequest` | Kept until asked for, as the answer holds no more.                                                                        |
| `tooLarge`  | Over the limits of one diff, or the file is too large to read.                                                            |
| `binary`    | Not text; `before` and `after`, each where known, are sizes in bytes.                                                     |
| `notShown`  | Not shown, whatever is asked; `reason` says why.                                                                          |

The reasons of `notShown`: `denied` (the deny list, or content that is or may be that of a denied
file that is gone), `filtered` (a filter transforms the file), `submodule`, `conflict`, `directory`
(it took the place of a directory or gave way to one, whose files its diff would hold) and `notRead`
(it could not be read, or there were too many new files to read them all). The initiative section
has [the deny list and what it does not recognise](initiatives.md#the-changes-of-tasks-and-phases).

The kinds of `unavailable`:

| `kind`         | Meaning                                                                             |
| -------------- | ----------------------------------------------------------------------------------- |
| `notStarted`   | `git` could not be started.                                                         |
| `timedOut`     | A call took too long.                                                               |
| `failed`       | `git` failed.                                                                       |
| `cannotBeRead` | The repository or the workspace cannot be read; `reason` says why where it can.     |
| `notRecorded`  | The plan and the repository do not tell which changes are meant; `reason` says why. |
| `hasConflict`  | A commit that would be shown has a conflict.                                        |
| `switchedOff`  | `AGENT_BOARD_TASK_ACTIVITY` is `off`; nothing of the repository is read.            |
| `busy`         | Other reads of the repository did not end in time.                                  |

The reasons of `cannotBeRead`: `gitTooOld` (the host's `git` is older than 2.45, or its version
cannot be understood) and `privateDirectoryOpen` (working files are compared in a directory of the
server's own, which others can open). Every other `cannotBeRead` has no `reason`.

The reasons of `notRecorded`: `nothingKnown` (no `repository`, or no workspace and no commit are
known), `commitNotFound` (no commit of the task is found), `commitAmbiguous` (a commit has the task's
subject, but the subject does not tell that it is the task's), `baseNotRecorded` and `baseDoesNotFit`
(no base gives commits that can be taken as the phase's; the second where a `baseCommit` is
recorded).

### How the changes are found

Both need the phase's `repository`.

**A task.** Its workspace is the recorded `workspace`, unless that is the workspace of a fix or a
review. Else it is the directory named `<phase's workspace>-task-<id>` that an agent of the task
entered or edited in. Where this is a workspace of the repository, other than the main one:

- If the subject of its `HEAD` is not the task's `commitMessage`, the changes are those of the working
  files against `HEAD`, new files included.
- Else they are those of that commit against its first parent.

Otherwise the task's commit is looked for among the phase's commits, found as below. It is the only
one whose subject is the task's `commitMessage`, unless another task of the phase has that subject
too. Where the subject does not tell, it is the one that `commitId` names, if it is among them. A
rebase keeps the subject, so it does not hide a commit.

**A phase.** Its recorded head is the commit of its `commitUrl`, else the head of its pull request as
last asked from GitHub, whichever the repository holds first. Its own workspace, as far as a
coordinating agent used one, is read while the phase is `in_progress`. Where the repository holds no
recorded head, the head is the `HEAD` of that workspace. Its commits are those between its base and
its head, and the changes of the whole phase are those of the head against the base.

**After a rebase.** A rewritten head is shown in place of the recorded one only if it was committed
later than that one; where both were committed at the same time, the recorded one stays. Neither may
be an ancestor of the other, the range of the rewritten one must be trusted, and it must have the
subject of every commit of the recorded head's range; where that range is not trusted, the new one
must hold the subject of every `completed` task of the type `implementation`. Looked at are the
`HEAD` of the phase's workspace, then the branch of the remote that `branch` names.

**When a range of commits is trusted.** The base is an ancestor of the head, there are at least 1 and
at most 200 commits between them, and each has as its subject the `commitMessage` of a task of the
phase, dropped tasks included. The base is the recorded `baseCommit` if the repository holds it and
it gives such a range. Else it is the merge base of the head and the default branch of the remote
(`origin`, or the only one), and then the range must also hold the subject of every `completed` task
of the type `implementation`. The default branch is the one that the remote's `HEAD` names. Where
that is missing or leads to no commit, the remote's `branch` of the phase, `main` and `master` are
tried in this order, until one gives a trusted range. A `branch` that is no plain ref name is not
used.

A commit, or the commit it is compared with, that has a `jj` conflict is not shown. `url` and
`compareUrl` are given only for commits that the remote is known to have, which are those of a
recorded head or of what the remote's `branch` of the phase holds, and for a repository on GitHub, as
the phase's `commitUrl` or `prUrl` names it.

### Limits of an answer

- An answer has about 1 MB of JSON, and a list at most 2,000 files. The diffs that no longer fit are
  `onRequest`.
- `git` is asked for at most 200 diffs in one answer; the rest are `onRequest`.
- One diff is shown up to 2,000 added and removed lines and 200,000 bytes.
- At most 2,000 new files, and 16 MiB of them, are read for one answer; a new file is read up to
  1 MiB. The rest are `notRead`, a larger one is `tooLarge`.
- A changed file above 16 MiB, or beyond 64 MiB of changed content in one read, is told as changed,
  without its lines and its diff.
- An ignore or attribute file above 1 MiB fails the read. A split index is not supported.
- One call of `git` is given 10 seconds. One read of a repository runs at a time, and 4 repositories
  are read at once; a request waits at most 10 seconds for its turn.
- The diffs are those of `git`, with two differences: the attributes `ident` and
  `working-tree-encoding` are not applied to working files.

## When the checks are asked for again

The board asks GitHub about the pull request of every phase that is not `dropped` or `reverted`, and
about the checks of a phase's commit while the phase is open, within the same bounds as the other
questions to GitHub: at most 30 addresses that only plans name in one round, the longest unasked
first. An address that a `pr` item of the session already has is not asked for twice.

- A pull request is asked for until it is merged or closed. Where an open phase has no `commitUrl`,
  its checks are told by the pull request's, and a merged pull request is final only once those
  checks passed or none are reported.
- The checks of a commit are final once they passed. Checks that ended as failed keep being asked
  for, so that a re-run on the same commit shows, and so do running ones and a commit with none
  reported.
- A completed phase is not asked for checks. A `delivery` task of it that is still in progress reads
  "waits for CI: state not known", or the checks as last read, while the phase's row says by line 2
  that it is not done.
- The answers are kept in memory only. After a restart nothing of a plan is asked for until the plan
  has been read again, and until then its states are not known.

## Limits

- A step of the user that has an older task type reads "next: Task 7" and its title, not "waits for
  you". An open item that names the phase does say it, since line 16 comes before line 17. Once such
  a task is in progress, the phase's row speaks of it by line 15.
- The board says that nothing works on a phase (line 14b) only where it can know. It says nothing
  with `AGENT_BOARD_TASK_ACTIVITY=off`, of a session not started with the launcher, of a phase that
  no agent is tied to, of an ended session, and after a call it lost sight of that may still run.
  Where the session's timeline could not be read, no agent is tied until one is heard of again. It
  also says nothing while the session is at work, be that for hours on another phase, or after a
  turn that ended with a background task still running. Nor does it say it after a turn that was
  interrupted or ended in a failure: it cannot know then whether a background task still runs.
- A coordinating session that works on without starting a task and leaves its `now` line in place
  keeps the line standing.
- "ready since" is taken from when the session recorded the ends of the blockers. A task added by a
  later replanning can show a time from before it was written.
- A wait of one task while its phase goes on with other tasks is not said. Such a task says "ready
  since".
- A phase has one `now` line. Where two of its tasks wait for different things, it is said on the
  first.
- A call that the board lost sight of at a restart does not end the `now` line.
- A task can say the `now` line while its session has ended.
- A task can say "waits for you: …" while its phase says "working: …".
- The board can tell that the user did a step and the session has not recorded it only for a `user`
  task, in a phase `in_progress`, that an item still on the board names. A step of the user's with an
  older task type and a phase still `pending` are not covered; such a phase goes on reading "not
  started".
- With the gate `deployed` the board cannot know whether the deployment happened. Once the blockers
  are `completed`, the row says "not started".
- A review whose findings are all required can briefly read "waits for you: the decision on the
  review", until the coordinating session has recorded the approval.
- The changes of a phase that was pushed without a recorded `baseCommit`, and is already on the
  default branch, read "not recorded": its merge base is its own head.
- A workspace whose commit was rewritten from elsewhere shows changes against the old parent until the
  next `jj` command in that workspace.
- A file whose content a filter transforms has no counts and no diff.
- The working files of a session whose workspace the host cannot open cannot be read.

## An example

The rule applied by hand to an invented plan. GitHub and the state of the session are not asked; what
only they could tell stands in brackets. Of its completed phases only Phase 1 has a pull request.

| Phase | Status        | What its row says                                                                                                                                                   |
| ----- | ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | `completed`   | done [only GitHub can tell whether its pull request is merged; if it is not, the row adds so]                                                                       |
| 2     | `completed`   | done                                                                                                                                                                |
| 3     | `completed`   | marked done, but Task 6 is not                                                                                                                                      |
| 4     | `in_progress` | working: Write The Importer [only the state of the session can tell whether "its session is idle · " or "its session has ended · " opens it]                        |
| 5     | `in_progress` | nothing has worked on this since 14:05 · Task 3 Add The Search Field [only the session can tell: said while it is idle after a finished turn, else line 15 applies] |
| 6     | `pending`     | waiting for Phase 4 to be merged                                                                                                                                    |
| 7     | `pending`     | waiting for Phase 6 to be merged, not split into tasks yet                                                                                                          |
| 8     | `pending`     | waiting for Phases 4, 5 and 7 to be deployed, not split into tasks yet                                                                                              |
| 9     | `pending`     | not started, not split into tasks yet                                                                                                                               |

The `TASKS.json` of another invented phase, which is `in_progress`, with the fields that the rows are
read from:

```json
{
  "now": {
    "text": "waits for the bookbinder, who has the cards of drawer 7",
    "since": "2026-03-04T15:40:00Z"
  },
  "tasks": [
    {
      "id": 1,
      "title": "Sort The Loose Cards",
      "status": "completed",
      "blockedBy": [],
      "completedAt": "2026-03-04T15:20:00Z"
    },
    { "id": 2, "title": "Return The Cards", "status": "pending", "blockedBy": [1] },
    { "id": 3, "title": "Count The Drawer", "status": "pending", "blockedBy": [2] }
  ]
}
```

On a host in UTC, later that day, with no open item and no agent of a task heard of since the line
was written, the phase's row says "waits for the bookbinder, who has the cards of drawer 7", and the
rows of its tasks say:

| Task | Status      | What its row says                                                     |
| ---- | ----------- | --------------------------------------------------------------------- |
| 1    | `completed` | done                                                                  |
| 2    | `pending`   | waits for the bookbinder, who has the cards of drawer 7 · since 15:40 |
| 3    | `pending`   | waiting for Task 2                                                    |
