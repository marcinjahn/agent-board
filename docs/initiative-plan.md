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
| `phases[].branch`       | text, at most 300 characters, or null                        | planner: null; coordinating session: when the phase is pushed                                |
| `phases[].prUrl`        | `http` or `https` address, at most 2,048 characters, or null | planner: null; coordinating session: when the pull request is opened                         |
| `phases[].commitUrl`    | `https://github.com/<owner>/<repo>/commit/<sha>`; optional   | coordinating session: when a phase without a pull request is pushed                          |
| `phases[].startedAt`    | time; optional                                               | coordinating session: with the status `in_progress`                                          |
| `phases[].completedAt`  | time; optional                                               | coordinating session: with the status `completed`                                            |
| `phases[].description`  | text, at most 300 characters; optional                       | planner                                                                                      |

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
- A `user` task is set `completed` only on the user's word or on a fact that shows it, noted with the
  task. A step the user declines, and a closing step replaced by a fix round, is `dropped`. The board
  does not show a dropped task, in no list and no count; it stays in the file, and it satisfies a
  `blockedBy` as a completed one does.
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
- No field says what a phase or a task waits for. The board derives it, so it cannot lag behind a
  status.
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

| #  | When                                                                                                                                 | Text                                                                                                                                                                                                                  | Mark                                                               |
| -- | ------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| 1  | its `TASKS.json` cannot be read                                                                                                      | the problem's text and since when; if an earlier reading is shown, also its time                                                                                                                                      | `warn`                                                             |
| 2  | `completed`, a task neither `completed` nor `dropped`                                                                                | "marked done, but Task 13 is not", "marked done, but Tasks 13 and 14 are not"                                                                                                                                         | `warn`                                                             |
| 3  | `completed`, GitHub says its pull request is open or closed unmerged                                                                 | "done, pull request not merged", "done, pull request closed"                                                                                                                                                          | `done`                                                             |
| 4  | `completed`, its pull request's state could not be read                                                                              | "done, state of the pull request not known"                                                                                                                                                                           | `done`                                                             |
| 5  | `completed`                                                                                                                          | "done"                                                                                                                                                                                                                | `done`                                                             |
| 6  | `pending`, a task in progress or done                                                                                                | "marked not started, but Task 2 is in progress", "marked not started, but Task 1 is done": the first in progress, else the first done                                                                                 | `warn`                                                             |
| 7  | `pending`, a blocker neither `completed` nor dropped, or the gate is `merged` and GitHub says a blocker's pull request is not merged | "waiting for Phase 4 and 5", with " to be merged" or " to be deployed" by the gate, and an ending of the note on lines 7, 8 and 10                                                                                    | `waiting`                                                          |
| 8  | `pending`                                                                                                                            | "not started", with an ending of the note on lines 7, 8 and 10                                                                                                                                                        | `open`                                                             |
| 9  | `in_progress`, a blocker not finished                                                                                                | "in progress, but Phase 5 is not done", "in progress, but Phases 4 and 5 are not done": every unfinished blocker is named                                                                                             | `warn`                                                             |
| 10 | `in_progress`, no task list                                                                                                          | "in progress, not split into tasks yet"; while the phase is being split, "in progress, being split into tasks" or "in progress, its split into tasks is not finished"                                                 | `running`                                                          |
| 11 | `in_progress`, an unrecorded step (see the note on line 11)                                                                          | "you did Task 13, but the session has not recorded it", for a `decision` "you answered Task 14, but the session has not recorded it"; with several, "you did Task 13 and 1 more, but the session has not recorded it" | `waiting`; `warn` once closed and the session is idle or has ended |
| 12 | a review with findings and no decision                                                                                               | "waits for you: the decision on the review"                                                                                                                                                                           | `waiting`                                                          |
| 13 | a `user` task that is ready                                                                                                          | "waits for you: " and the task's title                                                                                                                                                                                | `waiting`                                                          |
| 14 | a `delivery` task in progress, or all tasks done with a `commitUrl`; the checks are not green                                        | "waits for CI: running", "CI failed", "no checks reported yet", "waits for CI: state not known"                                                                                                                       | `waiting`; "CI failed" is `warn`                                   |
| 15 | a task in progress                                                                                                                   | "working: " and the task's title, then ", its session has ended" or ", its session is idle"                                                                                                                           | `running`                                                          |
| 16 | an open item of the session names the phase                                                                                          | "waits for you: " and the item's title                                                                                                                                                                                | `waiting`                                                          |
| 17 | tasks left, none in progress                                                                                                         | "next: Task 7 " and its title: the first that is ready, else the first left                                                                                                                                           | `open`                                                             |
| 18 | all tasks done, none of the above                                                                                                    | "every task is done; the plan does not say what the phase waits for"                                                                                                                                                  | `warn`                                                             |

- Lines 3, 4 and 14: what has not been read or cannot be read is not known, and so is a `prUrl`
  that is not a GitHub pull request address.
- Lines 7 and 8 end with ", not split into tasks yet" when the phase has no task list. A list that is
  empty in the file counts as none. A phase whose tasks were all dropped is split: it does not say
  so, and in progress it says line 18 unless an earlier line applies. Both are sent as an empty list;
  the sentence tells them apart.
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
- Line 15: several tasks in progress give the first and " and 2 more". The session is the one that
  named the initiative. It has ended when it is not live, and is idle when its state is `your_turn`.
  Any other state, or none, adds nothing.
- Line 16 is an item of kind `action` or `decision` that is open and not handed back yet, and whose
  `phase` is the phase's id. Its title, or without one its id, is cut at 300 characters.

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
| a `delivery` task in progress                | the text of line 14, else "in progress"                                       |
| any other task in progress                   | "in progress", with the words of line 15 about the session                    |
| `pending` with unsatisfied blockers          | "waiting for Task 3 and 4"; a dropped blocker is satisfied and not named      |
| `pending`                                    | "not started"                                                                 |
| anything else                                | the status as written                                                         |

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
  a task is in progress, the row says "working" by line 15.
- The board can tell that the user did a step and the session has not recorded it only for a `user`
  task, in a phase `in_progress`, that an item still on the board names. A step of the user's with an
  older task type and a phase still `pending` are not covered; such a phase goes on reading "not
  started".
- With the gate `deployed` the board cannot know whether the deployment happened. Once the blockers
  are `completed`, the row says "not started".
- A review whose findings are all required can briefly read "waits for you: the decision on the
  review", until the coordinating session has recorded the approval.

## What the section says today

The rule applied by hand to the plan of the initiative `board-remote-control`, as its files stood on
2026-12-24. GitHub and the state of the session were not asked; what only they could tell stands in
brackets.

| Phase | Status        | What its row says                                                                                                                            |
| ----- | ------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| 1     | `completed`   | done [only GitHub can tell whether its pull request is merged; if it is not, the row adds so]                                                |
| 2     | `completed`   | done                                                                                                                                         |
| 3     | `completed`   | done                                                                                                                                         |
| 4     | `completed`   | done                                                                                                                                         |
| 5     | `completed`   | done                                                                                                                                         |
| 6     | `completed`   | done                                                                                                                                         |
| 7     | `completed`   | done                                                                                                                                         |
| 8     | `completed`   | done                                                                                                                                         |
| 9     | `completed`   | done                                                                                                                                         |
| 10    | `completed`   | done                                                                                                                                         |
| 11    | `completed`   | done                                                                                                                                         |
| 12    | `completed`   | done                                                                                                                                         |
| 13    | `completed`   | done                                                                                                                                         |
| 14    | `completed`   | done                                                                                                                                         |
| 15    | `completed`   | done                                                                                                                                         |
| 16    | `completed`   | done                                                                                                                                         |
| 17    | `completed`   | done                                                                                                                                         |
| 18    | `completed`   | done                                                                                                                                         |
| 19    | `completed`   | done                                                                                                                                         |
| 20    | `completed`   | done                                                                                                                                         |
| 21    | `completed`   | done                                                                                                                                         |
| 22    | `completed`   | done                                                                                                                                         |
| 23    | `completed`   | done                                                                                                                                         |
| 24    | `completed`   | done                                                                                                                                         |
| 25    | `completed`   | done                                                                                                                                         |
| 26    | `completed`   | done                                                                                                                                         |
| 27    | `completed`   | done                                                                                                                                         |
| 28    | `completed`   | done                                                                                                                                         |
| 29    | `completed`   | done                                                                                                                                         |
| 30    | `completed`   | done                                                                                                                                         |
| 31    | `completed`   | done                                                                                                                                         |
| 32    | `completed`   | done                                                                                                                                         |
| 33    | `completed`   | marked done, but Task 13 is not                                                                                                              |
| 34    | `pending`     | not started, not split into tasks yet                                                                                                        |
| 35    | `completed`   | done                                                                                                                                         |
| 36    | `completed`   | done                                                                                                                                         |
| 37    | `completed`   | done                                                                                                                                         |
| 38    | `completed`   | done                                                                                                                                         |
| 39    | `completed`   | done                                                                                                                                         |
| 40    | `completed`   | done                                                                                                                                         |
| 41    | `completed`   | done                                                                                                                                         |
| 42    | `completed`   | done                                                                                                                                         |
| 43    | `completed`   | done                                                                                                                                         |
| 44    | `completed`   | done                                                                                                                                         |
| 45    | `completed`   | done                                                                                                                                         |
| 46    | `pending`     | waiting for Phase 63 to be merged                                                                                                            |
| 47    | `completed`   | done                                                                                                                                         |
| 48    | `completed`   | done                                                                                                                                         |
| 49    | `pending`     | waiting for Phase 46 to be merged, not split into tasks yet                                                                                  |
| 50    | `pending`     | waiting for Phase 49 to be merged, not split into tasks yet                                                                                  |
| 51    | `pending`     | waiting for Phase 50 to be deployed, not split into tasks yet                                                                                |
| 52    | `completed`   | done                                                                                                                                         |
| 53    | `completed`   | done                                                                                                                                         |
| 54    | `completed`   | done                                                                                                                                         |
| 55    | `completed`   | done                                                                                                                                         |
| 56    | `pending`     | waiting for Phase 49, 50 and 51 to be deployed, not split into tasks yet                                                                     |
| 57    | `pending`     | waiting for Phase 56 to be deployed, not split into tasks yet                                                                                |
| 58    | `pending`     | waiting for Phase 56 and 57 to be deployed, not split into tasks yet                                                                         |
| 59    | `pending`     | waiting for Phase 57 and 58 to be deployed, not split into tasks yet                                                                         |
| 60    | `pending`     | waiting for Phase 56 and 57 to be deployed, not split into tasks yet                                                                         |
| 61    | `completed`   | done                                                                                                                                         |
| 63    | `in_progress` | working: Analyse Plan Contract [only the state of the session can tell whether ", its session is idle" or ", its session has ended" follows] |
