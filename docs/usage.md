# Usage and this PC

## Usage of Claude subscriptions

The board can read how much of the 5-hour and weekly limits of your Claude subscriptions is used, as
another program, `cswap`, reports it. It is off by default, and while it is off the board starts no
process for it.

To switch it on, find the absolute path of `cswap` with `command -v cswap`, add these lines to the
environment file (see [The board service](updating.md#the-board-service)), with that path, and run `systemctl
--user restart agent-board.service`:

```sh
AGENT_BOARD_USAGE=1
AGENT_BOARD_USAGE_COMMAND=/absolute/path/to/cswap
```

`~` is not expanded there. To switch it off, remove the `AGENT_BOARD_USAGE` line, or set it to `0`,
and restart the board.

### What runs

With usage on, the board runs `cswap list --json` when it starts and then once every interval,
whether or not anyone looks. Nothing else causes a run: no page load, request or command. `cswap` can
refresh a login while it answers, so **switching usage on makes that occasional refresh of a login
automatic.** The board runs no other `cswap` command, never switches accounts and itself opens no
file of `cswap`'s or Claude's.

A refresh that is cut short can lose the login. Each run is therefore a transient user unit of its
own, `agent-board-usage`, outside the board's unit: the board never ends a run, and restarting the
board does not stop it. While one is alive, another board of the same user cannot start one beside it
and tries again at its next interval. The unit has a time limit: after 15 minutes `cswap` is
interrupted, and killed if it is still there 4 minutes later.

What remains:

- A logout without lingering, a shutdown or a power loss during a refresh can still lose a login.
- A run writes its output to the board. If the board is gone, after a restart for example, a
  program that writes in the middle of a run and does not handle the broken pipe could end there.
  Whether `cswap` does has not been tried.

### The interval

The interval is 5 minutes unless `AGENT_BOARD_USAGE_REFRESH_MINUTES` sets another, at least 4, since
`cswap` answers from its own cache for 180 seconds. In `cswap` each account also has its own time of
the next poll, roughly 3 to 10 minutes away, so not every run brings something new. With more
accounts choose a longer interval, as it is not known whether they share a request budget. After a
failed run the interval doubles, again after each further one, up to an hour (or the set interval, if
that is longer); the next successful run restores it.

### What the board tells

For each account: a label, how much of the 5-hour and of the weekly limit is used, when each resets,
how old those figures are and a status. At most 8 accounts are listed, in the order of `cswap`'s
slots, and the rest are only counted.

The label is the account's alias in `cswap`. It is "Account N", with the number of the slot, when
there is no alias, or the alias is longer than 24 characters, holds anything but letters, digits,
spaces, `-`, `_` and `.`, reads like "Account 2", or repeats the account's e-mail or organisation
name.

An account that must sign in again, one without credentials and an API key have no figures, and the
board says which of these it is. Nor are there figures for an account for which `cswap` gave no usage
or a status the board does not know. Where there is no current usage but an earlier one, that one is
shown as not current. A limit whose reset time has passed since the reading has no percentage. When
nothing newer has been read for three intervals, the whole reading is stale, and the board says why.
After the computer slept, a reading can be stale until the next run.

The board also tells which accounts are **active**: the used share of the 5-hour or of the weekly
limit of such an account rose in a reading within the last 20 minutes, or three refresh intervals if
that is longer. It does not mean that the next request goes to that account, that no other account is
in use, or that the use was this computer's: any machine or tool on that login moves the same figure.
Two accounts can be active at once, and use too small to move the figure is not seen. What it tells
lags by the refresh interval and `cswap`'s own wait, usually 5 to 15 minutes. It is not known after a
start until two readings could be compared, and whenever `cswap` gave nothing new for longer than
that span. For an account with status `ok`, `agent-board usage` then says that it is not known. For
an account with any other status, `stale` and `error` among them, the command gives the status or
the reason and says nothing on use, and the answer leaves `active` and `roseSecondsAgo` out. That
silence does not mean that the account is not in use; the board never says that of any account.

`GET /api/usage` has three fields for this:

- `activeWithinMinutes`, beside `intervalMinutes`: that span in whole minutes. It is absent only when
  usage is off.
- `active`, of an account: `true` if its share rose within the span, `false` if readings were
  compared within the span and none showed a rise. It is absent when this is not known: nothing was
  compared yet, the last comparison is older than the span, the account's status is not `ok` or the
  `state` of the answer is not `ok`.
- `roseSecondsAgo`, of an account: the whole seconds since the figures in which the last rise was
  seen. It stays after `active` has become `false` or absent. It is absent when no rise was seen
  since the board started or since it dropped what it had seen of the account, and when the account's
  status or the `state` is not `ok`.

`agent-board usage` prints what the running board holds, with times in local time. It runs nothing
and never starts the board; `GET /api/usage` answers the same as JSON. With made-up accounts:

```
$ agent-board usage
the board read the usage 2 minutes ago; it reads every 5 minutes
example-one  5 hours: 42%, resets 2030-01-01 15:00  week: 17%, resets 2030-01-05 09:00  2 minutes old  active: use last rose 2 minutes ago
example-two  5 hours: ended, nothing newer known  week: 61%, resets 2030-01-03 09:00  6 hours old  not current
Account 3  sign in again in cswap
example-four  5 hours: 3%, resets 2030-01-01 14:00  week: 9%, resets 2030-01-06 09:00  4 minutes old  no rise in the last 20 minutes
```

The widget [on the Noctalia bar](noctalia.md) shows the usage too.

The reading is kept in memory only: after a restart there is nothing until the first run ends. No
file and no log line of the board holds a label, a figure, the path of the program or what it
printed; the log says why reading failed when that begins or changes, and when it works again.

### Nearly used up and used up

The page tints what is running out: orange from `AGENT_BOARD_USAGE_WARN_PERCENT`, 80 by default, and
red at 100. Each of the two limits of each account is judged by itself, on the percentage as the page
shows it, so 99.9, shown as "99%", is not red. A tinted limit is marked on its bar and its
percentage, and the account's name takes the colour of the worse of its two limits. The usage line of
a phone shows one account: its "+N more" takes the colour of the worst of those it leaves out. The
"+N" of the strip on a desktop or a tablet takes it in the same way. An earlier usage is judged like
a current one, and a limit without a percentage is not judged. A screen reader is told "nearly used
up" or "used up". With 100 nothing turns orange; red cannot be moved.

`GET /api/usage` holds the setting as `warnAtPercent`, absent when usage is off. The widget on the
Noctalia bar is not tinted by it.

### What is not certain

The figures are another program's reading of an endpoint that is not documented. It may change or be
rate-limited, the terms of using it are unclear, and suspension or termination of an account is a
possible consequence.

## CPU and memory of this PC

The board can tell how much of the PC's CPU and memory is in use, and how much of that each running
session uses. The page [shows it](control-view.md#usage-and-this-pc), and `GET /api/machine` answers it as JSON.
There is nothing to switch on, and the board starts no program for it.

The first request starts the reading. It is repeated every 5 seconds for as long as somebody asks,
and stops 30 seconds after the last request, so nothing is read while no page asks. The PC's own
values of the last 5 minutes are kept, in memory only, and are gone after a restart.

### What the figures mean

- **CPU** is a percentage of all cores together, over the time between two readings: on a PC with 8
  cores, one fully busy core is 12.5%. The first reading has nothing to compare with, so a value is
  `measuring` until the second.
- **Memory** of the PC is what is in use: the total without what is still available to programs.
  What the system can give back at once, such as its cache of files, is not in it.
- **A session's CPU and memory** are those of its session host and of everything that runs below it.
  For a session in a cage, those of its container are added.
- **A session's memory is smaller than in a system monitor.** A monitor usually counts the program
  files that a process has mapped, and counts memory that several processes share once for each. The
  board leaves out the mapped files, which the PC's own figure does not count as in use either, and
  divides shared memory among the processes that share it. When reading the memory takes long, it is
  read less often than the CPU, at the least every 30 seconds.

`other`, "Other on this PC", is what is left of the PC's figures without those of the sessions, and
never below zero. It holds every other program, the system itself and the board. It also holds what
a session started that no longer runs below its session host, such as a program that detached
itself, and the whole use of a session whose figures cannot be read.

### When a session has no figures

Each running session has a `state`. With `ok` it has figures, with `measuring` they are still to
come, and with `cannot_be_read` there are none, for one of these reasons:

- The session has no session host that confirms it, for example because it was not started with
  `agent-board launch`.
- It runs in a cage whose container the board does not know. The board learns of the container from
  a record that agent-cage leaves in `$XDG_RUNTIME_DIR/agent-cage`. That takes an agent-cage that
  writes the record and a cage started since that agent-cage was installed. A cage without a record is `measuring` for its first minute.
- The board server has no `XDG_RUNTIME_DIR`, for a session in a cage.
- Two boards belong to one session host, when its program went on to another session. The one that
  changed last has the figures.

No process name, command line, path, process id or container id is in the answer or in the log. The
log says that something cannot be read when that begins or changes, and when it works again; it
names a session by its session id alone.
