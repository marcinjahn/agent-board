# Deploys

Pull requests that wait to be deployed stand in one queue of the board, whichever session opened
them. A deploy hub, a session that drives deployments for others, works on it. The board keeps the
queue, tells the hub what you ask and starts one when there is none; it merges and deploys nothing
itself.

## The place Deploys

The first row of the list of sessions, "Deploys", opens it, once there is a queue or an offer. The
row says such as "1 waits for you" and "2 under way", with an amber number of what waits for you. Its
address is `#deploys`, and `#deploys/<id>` for one deployment. The page of the hub's session has a
row "Deploys" that leads there too, and says when a deployment waits for you.

The place starts with a line on the hub, followed by:

- "Waiting for you": a session to accept as the hub, then the deployments that need you. The amber
  number counts these, except a deployment whose question already counts on its session. A deployment
  that no hub can be told about says what happened: "Needs a hub: ready to merge", "Needs a hub: a
  gate waits" or "Needs a hub: a run failed". "Start a hub" is on the hub's line above.
- "Offered": pull requests that sessions offer. They are not in the number.
- "Under way", numbered in the order of the queue.
- "Not queued: followed for a waiting session": merged pull requests that are not in the queue and
  that the board reads because a session waits until they are deployed. It shows their steps and who
  waits, and has no buttons for them.
- "Deployed": the finished ones, the cancelled among them. It is folded, shows the newest five and
  has "Show more".

A row of a deployment whose runs were read from GitHub shows their jobs as steps, with what is still
expected and, where the board can estimate it, the time left. Where the run of these steps was
matched by guess, the row says so. Where the steps have no room in one line, the earliest are left
out first, then the last, and the line says how many on each side, for example "+1 earlier". The
current step stays: where it would be cut, a number gives way. A phone shows the current step in
full, with what it waits for on a line of its own, and the others as marks. A deployment opens in a sheet with your note, what the
hub says, where it stands on GitHub, the workflow runs, your signals and what was typed to the hub.
Under each run stand its jobs, each with its state and, below, its times and the step at which it
failed. What was typed to the hub stands with its time and whether the hub received it; a line about
a gate or a failed run links the run. Under "Who waits" stand the sessions that wait for the pull
request, such as "checkout-redesign waits until it is deployed", and the name opens that session.

What calls for you there (a deployment that waits for you, or a hub to accept) also counts in the number on the icon
and in the browser tab's title, and notifies under "Something needs you", even while the hub's
session is silenced. A deployment that needs a hub is notified once for each thing that happens to
it, in the words of the place: "Needs a hub: ready to merge", "Needs a hub: a gate waits" or "Needs a
hub: a run failed". Where nothing on GitHub asks for the hub, the notification says "Deploy needs a
hub".

## Queueing a pull request

A session may offer its own open pull request, an item of kind `pr`, with `agent-board item <id>
--deploy-ready` (`--no-deploy-ready` takes the offer back). That queues nothing. You queue it with
"Deploy", on the offer in the place or on the sheet of the item, or with the "Send to deploy-hub"
userscript on GitHub. A request is taken for pull requests of `AGENT_BOARD_DEPLOY_OWNERS` only.

The page's "Deploy" opens a form with a note for the hub, at most 500 characters, such as "stop
before the production deploy and wait for my signal". You can change the note of a deployment that
is not finished. A hub has to declare that it reads notes. With one that does not, a note on a
deployment it has taken is refused, and one already there makes the deployment wait for you with
"This hub does not read notes", until you deploy without it or a hub that reads notes takes over.

## While it runs

- **Held, "Go on".** When the note says to stop before something, the hub says that it holds the
  deployment and before what. "Go on" sends it your signal. A hold is the hub following your note:
  the board cannot stop a pipeline, and cannot check that the hub stopped.
- **Calling off.** "Call off" serves a deployment that is requested, held or failed, or one not
  finished while no accepted hub lives. A living hub that took it is told, and ends it. Otherwise it
  ends at once as cancelled, and a request that no hub took is removed. A pipeline that runs is not
  stopped. Calling off never starts a hub. For a deployment under way, the button is in its sheet.
- **Giving up and deploying again.** A failed deployment waits for you: "Give up" ends it as
  cancelled, and "Deploy again" queues it anew, at the end. A second request for a failed or
  cancelled one, such as the userscript's, does the same. A succeeded one is not queued again.
- **Send again.** A message that the hub did not confirm, whether of your press or of the lines
  below, is typed again only when you press "Send again", or when you accept another hub.

A request, a note, a signal or a call-off reaches the hub as a short message `Board: ...` that names
the pull request and the deployment, typed while its session runs; the hub reads the note itself from
the queue. A paused hub gets nothing typed: the messages wait, and no second hub is started.

## What the hub is told of a deployment

An accepted hub that declared `--lines` also gets four lines, so that it need not watch GitHub
itself. Each is typed once, when it becomes true:

| Line                                               | When                                                                                                      |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| `Board: ready to merge: <url> (deployment <id>)`   | The pull request is open, no draft, approved or in need of no review, and its checks pass or it has none. |
| `Board: gate waiting: <run url> (deployment <id>)` | A job of one of its runs waits for an approval.                                                           |
| `Board: run failed: <run url> (deployment <id>)`   | One of its runs failed.                                                                                   |
| `Board: finished: <url> (deployment <id>)`         | The deployment is done and no later reading can take that back, and neither the hub nor you ended it.     |

For a deployment with a note, `, it has a note` stands before the colon. "Ready to merge" comes again
when a pull request stops being ready and becomes ready again. A waiting gate is told once for each
approval that an attempt of a run waits for, a failed run once for each attempt. While a deployment is held or called off, no "ready to merge" and no "gate
waiting" is typed; "Go on" lets them be typed again. A line that no longer holds by the time it could
be typed is dropped. A hub that did not declare `--notes` gets no line about a deployment with a
note. A hub that takes over is told everything that still holds. The last three lines come from the
reading of GitHub, so there are none while `AGENT_BOARD_DEPLOY_FOLLOW=0`.

The line "finished" can come up to about five minutes after the page shows the deployment as done,
and so can the answer to a session that waits until it is deployed. A later workflow may start after
the last run ended: the board looks for it once more before it says that the deployment is done, and
those looks are up to five minutes apart. Where it cannot tell, because it could not read all of the later
runs or the run it follows was matched ambiguously, it says neither, and the hub finishes the
deployment.

With no hub, a deployment that is ready to merge, has a waiting gate or has a failed run waits for
you as "Needs a hub". The board starts no hub by itself for it.

## Waiting for a merge or a deployment

A session that cannot go on before a pull request is merged or live asks to be told:

```sh
agent-board deployment wait <url> merged    # or: deployed
agent-board deployment wait <url> --none    # take back both
```

It takes the addresses of pull requests only, queues nothing and gives the session no right. A wait
prints nothing. Where the board cannot type into the session, the command says so, and the session
has to watch the pull request itself. The answer is one of these lines, typed into the session:

- `Board: merged: <url>`
- `Board: deployed: <url>`
- `Board: will not be merged: <url> (closed)`
- `Board: will not be deployed: <url> (cancelled)`, or `(failed)` or `(closed)`
- `Board: no longer waiting after 14 days: <url>`

"Deployed" follows the pull request's deployment in the queue. A failed deployment of the queue gives
no answer until it is deployed again or given up. A merged pull request that is not in the queue is
followed on GitHub for the waiting session, without being queued; it is answered "failed" when the
failure has stood for five minutes. With `AGENT_BOARD_DEPLOY_FOLLOW=0`, a pull request outside the
queue is not followed, so a wait for "deployed" ends only when it is closed or after 14 days.

A session can wait for 20 answers at a time. Asking the same again changes nothing while the wait is
open. An answer that the session did not confirm is not typed again by itself: the session asks
again. A wait goes with the session's board, after `/clear` too.

The lines to the hub need a hub whose skill declares `--lines` and acts on them: with one that does
not, the hub gets no lines. "Needs a hub", its notification and `deployment wait` need nothing of a
skill, but only a skill that runs `deployment wait` makes use of it.

## What it reads of a deployment

The server follows each deployment of the queue on GitHub, whether or not a hub works on it. It asks
through `gh`, with `gh`'s own login and nothing else, and only reads:

- the pull request of the deployment, once a minute until it is merged;
- the workflow runs of its merge commit;
- each run it knows, its jobs, and, while a job waits for approval, what it waits for; afterwards,
  who of the environments was approved;
- the later runs of a workflow that was part of the last deployment of the repository, and whether
  their commit contains the merge commit.

A run belongs to a deployment when a push of the merge commit started it, or the hub attached it. A
run started by another run, by hand, by a dispatch, a release or a deployment counts only as a guess,
through the workflows of the last deployment, and the sheet says so. So at a repository's first
deployment such runs are missing until the hub attaches them, and the board words the end "all runs
found succeeded". Where what GitHub says contradicts the hub for more than two minutes, the row shows
both.

The same thing is read at most every 20 seconds, and the jobs of a running run at most every 2 seconds
times the number of runs under way, if that is longer. A repeated read tells GitHub what it last
answered, so that an unchanged answer is not sent again and does not count against the hourly limit.
At most 60 reads start in a minute, at most 40 of them other than such unchanged ones, and at most 4
run at once, together with those of the plans. With 20 deployments that each have a run under way,
about a minute passes between two looks at the same thing, and with 50 about three minutes. The hourly
limit is shared with every other `gh` of your login: with fewer than 2000 calls left the server reads
the same thing at most once a minute and only 20 reads a minute may count, and with fewer than 500 it
reads nothing until the reset. The reading of a deployment ends once all its runs succeeded and no new
run came for two minutes after. After the hub or you finished it, the runs already known are read for
at most five more minutes.

While GitHub is not read, the place says why. What stops the reading of every deployment is said once,
above the lists:

- "GitHub is not read until 11:05: the hourly limit is nearly used."
- "GitHub is not read until 11:05: it turned the last read away." GitHub asked for a pause, or
  refused a read although calls were left, as it does for a right the login lacks.
- "GitHub is not read: the board has no login for it."

What befell one deployment is said in its row, while it is not finished:

- "GitHub is not read for now: it turned the last read away." The pause is over, and this deployment
  was not read again yet.
- "GitHub refused the last read."
- "GitHub did not answer the last read in time."
- "The last read of GitHub failed."
- "GitHub could not be read."

The sheet of a deployment says either.

What was read is kept in [`deploy-readings.json`](updating.md#what-the-board-writes) and shown after a restart,
where the time of the last reading can be older than it was. `AGENT_BOARD_DEPLOY_FOLLOW=0` switches
all of this off: nothing is read and no reading is shown, and the file stays. Deployments by
pipelines outside GitHub Actions and through a merge queue are not followed.

## The hub

A session says that it is the hub with `agent-board deployment hub --notes` (without `--notes` it
reads no notes; `hub --none` takes it back), and adds `--lines` to be told of its deployments (see
[What the hub is told](#what-the-hub-is-told-of-a-deployment)). A declaration without it takes that
back. It works on the queue only once you press "Accept" under
"Waiting for you" on the place. A hub that the board started needs no "Accept". The hub you accept takes over from the one
before.

"Deploy", "Deploy again", "Go on" and "Start a hub" start a hub when no accepted hub lives, none is
starting or waits to be accepted, and `AGENT_BOARD_DEPLOY_HUB_DIRECTORY` names a directory. It runs
in a cage without a terminal window, with `/deploy-hub` as its first prompt. This has been tried on a
real cage, with a skill that declares that its hub reads notes: the hub was running well under a
minute after the start, with no "Accept" needed. A hub needs a working `gh`, which a cage gets from
the login of the host. `gh auth status` is no test of it: in a cage it can fail although `gh` works.
Where a cage has none, `AGENT_BOARD_DEPLOY_HUB_LOCATION=host` starts the hub outside. If a hub does
not come up, set `AGENT_BOARD_DEPLOY_HUB_WINDOW=on` to watch it in a window. A hub that has not said
within 3 minutes that it is one counts as not started. With nothing to start it with, the hub's line
says what is missing, a request is kept, and its sender is told that no hub can be started.

## Settings of the deploys

In the environment file (see [The board service](updating.md#the-board-service)). A wrong value of a hub's
directory, location, mode, model or window, or of `AGENT_BOARD_DEPLOY_FOLLOW`, stops the server
with a configuration error.

| Setting                            | What it says                                                                             | Default                 |
| ---------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------- |
| `AGENT_BOARD_DEPLOY_OWNERS`        | The GitHub owners, separated by commas, whose pull requests can be deployed.             | None                    |
| `AGENT_BOARD_DEPLOY_HUB_DIRECTORY` | The directory a hub is started in, absolute or from `~`.                                 | None: no hub is started |
| `AGENT_BOARD_DEPLOY_HUB_LOCATION`  | `cage` or `host`.                                                                        | `cage`                  |
| `AGENT_BOARD_DEPLOY_HUB_MODE`      | The mode of its cage: `auto`, `default`, `accept-edits`, `plan`, `dont-ask` or `bypass`. | `auto`                  |
| `AGENT_BOARD_DEPLOY_HUB_MODEL`     | Its model, a name or alias as `claude --model` takes it.                                 | Claude Code's own       |
| `AGENT_BOARD_DEPLOY_HUB_PROMPT`    | Its first prompt.                                                                        | `/deploy-hub`           |
| `AGENT_BOARD_DEPLOY_HUB_WINDOW`    | `on` or `off`: whether it opens in a window, whatever `AGENT_BOARD_START_WINDOW` says.   | `off`                   |
| `AGENT_BOARD_DEPLOY_FOLLOW`        | `1` or `0`: whether the deployments of the queue are followed on GitHub.                 | `1`                     |

The model is that of the hubs the board starts: a hub you start by hand keeps its session's model,
and a running hub is not changed. Restart the board after changing the setting.

## Who may do what

- **You.** Queueing, the note, the signal, calling off, giving up, sending again, starting a hub and
  accepting one are your presses, and so is reading the whole queue. A caller that shows a session
  key is refused these. Until the board requires a credential, one that shows none is served, as
  everywhere on the port (see [Security](security.md)).
- **Any session** may offer its own pull request, say that it is a hub, ask `deployment find` and ask
  to be told of a merge or a deployment.
- **The accepted hub alone** reads and writes the queue's deployments, by its session key. It may
  also add one, which gives it no new power, as it is the session that deploys. A hub without a
  session key is refused and has to be started fresh.

## The hub's commands

`agent-board deployment` has `hub`, `add` (takes a requested pull request over, or queues a new one),
`show`, `state`, `hold` (says what it waits before), `run` (a workflow run), `note` (what is
happening) and `list` (the unfinished ones, with `--all` the succeeded too). `wait` is for any
session, see [Waiting for a merge or a deployment](#waiting-for-a-merge-or-a-deployment).
`agent-board deployment --help` gives the arguments and the states.

`agent-board deployment find <URL>...` prints, as JSON, what the queue says of each named pull
request: its state, title, note, run addresses and whether the hub's session runs, or `null` when it
is not queued. It shows nothing else of any board and takes at most 50 pull requests. It needs the
session key of the session it names, and exits with 3 when the board refuses it, 4 when no server
answers and 1 on any other failure. 
