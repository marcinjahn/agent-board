# Installing, updating and cleaning up

## Installing

The board runs from `~/code/agent-board`. Run this once on the host, never inside an
agent cage, where it refuses to run:

```sh
~/code/agent-board/.bin/agent-board install
```

Before anything changes it checks that systemd user services (`systemctl --user show-environment`)
are available; if they are not, it stops there. It also stops there while any controllable session
runs, one that does not answer or cannot be read included: it names each with its state, and changes
nothing until you have ended them (`agent-board kill <name>`, or `agent-board kill --force <name>`
for one that does not answer). Then it does the following:

1. Points the `deploy-watch` skill's test support (`~/.claude/skills/deploy-watch/tests/support.py`),
   where that skill is there, at the checkout's `tests/support.py`, the Python fixture, by its
   absolute path.
2. Writes the unit `~/.config/systemd/user/agent-board.service` (under `$XDG_CONFIG_HOME` when it
   is set) and creates the environment file `~/.config/agent-board/agent-board.env` when there
   is none, with every setting commented out (see [Opening the board on a
   phone](phone-and-network.md#opening-the-board-on-a-phone)). An existing environment file is never overwritten.
3. Reloads systemd, enables the unit, and stops a board server that the unit does not run, waiting
   until it no longer answers and its state directory is free.
4. Restarts the unit and waits until the board answers.

It is safe to run again, and every later run restarts the unit, which is how a new build goes live.
The board then runs as `agent-board.service` on the same port (7433) and with the same state
directory (`~/.claude/agent-board`).

## The board service

- Status: `systemctl --user status agent-board.service`.
- Logs: `journalctl --user -u agent-board.service`. A server started by hand with
  `agent-board serve` logs to its standard error.
- Settings go into the environment file `~/.config/agent-board/agent-board.env`; then run
  `systemctl --user restart agent-board.service`.
- The service restarts by itself after a crash and after `POST /api/shutdown`.
- On the host, an `agent-board` command that needs the board server starts the service when the
  server does not answer. Inside a cage it only talks to the server, and fails with a message naming
  the service.
- `AGENT_BOARD_SERVICE` names the service explicitly. A process with its own `AGENT_BOARD_STATE`
  or `AGENT_BOARD_PORT` and no `AGENT_BOARD_SERVICE` never starts, stops or restarts a service;
  run `agent-board serve` for such a board, which runs a server in the foreground. That is about
  service control only: any board server reads the user manager's environment
  (`systemctl --user show-environment`) when a session is started from the page (see
  [Starting a session from the page](starting-sessions.md)).

## Updating

Before an update that changes what the board stores or how sessions are started, copy the state
directory first:

```sh
cp -a ~/.claude/agent-board ~/agent-board-copy
```

Build the new version before moving the default checkout to it, so the binary is already in place
when the checkout changes. On the host:

```sh
cd ~/code/agent-board
jj git fetch
jj workspace add --name board-build -r main@origin ~/code/agent-board-build
~/code/agent-board-build/scripts/build --into ~/code/agent-board
jj new main@origin
~/code/agent-board/.bin/agent-board install
jj workspace forget board-build
rm -rf ~/code/agent-board-build
```

When `install` asks you to end the sessions (see [Installing](#installing)), end them and run that
step again. Keep the build workspace until both have succeeded.

`install` restarts the service, which runs the new build. Open pages and devices take up the new page
by themselves, a page in sight within about a minute (see [What the device
keeps](phone-and-network.md#what-the-device-keeps)).

To go back to an earlier version: end every session, check out the earlier commit, build it with
`scripts/build`, and run that build's `.bin/agent-board install`.

## Cleaning up

`agent-board cleanup` removes what the board keeps for sessions that are gone. It lists what it
would remove, with sizes and a total, and asks before it removes exactly that. Each session is listed
with its last change, size and id, and with "archived" when it is archived on the board. Run
it on the host; it refuses inside a cage, which cannot tell which of the host's sessions are running.

```sh
agent-board cleanup --dry-run          # list only, remove nothing
agent-board cleanup                    # list, ask, remove
agent-board cleanup --older-than 36h   # a lower age than the default of 7 days
```

`--yes` removes without asking. Without a terminal it is the only way to remove anything.

**Dead sessions.** A session is dead when nobody holds its lifeline, its board's link names no session
host that is there, and the board server remembers no start of it. A session that is not dead is never
touched, however old it is. Where this cannot be told (a board or its link cannot be read, the
lifeline cannot be probed, or there is no telling whether the session host is there), everything of
the session stays, and the listing names it under "Staying". A board whose link cannot be read may
link any session host, so the files of all session hosts stay as well, as they do when there is no
telling which session hosts are there. The listing says so when that keeps files that are old enough
to go, and names the boards that cause it.

**Age.** `--older-than` takes days or hours (`7d`, the default, or `36h`). A session's age is measured
from the last change of its board file, not from the moment the session ended:

- a session that was not touched for ten days and ended yesterday goes at once;
- archiving a session, ticking one of its items or setting its [session tag](control-view.md#the-session-tag)
  changes the board, so its age starts again.

A tag keeps no board: a tagged session goes like any other. A board with a tag holds content, so it
is removed by age only.

Whatever the age asked for, nothing changed within the last 60 seconds goes, as it may be being
written.

The record of a shell that has ended goes by age too, counted from its last change.

**Paused sessions.** A session with a [pause](control-view.md#pausing-and-silencing-a-session) is kept, however old
it is. The listing and the report of a removal count those that would otherwise go, as "1 paused
session kept" or "3 paused sessions kept". To give one up, choose "Give up the pause" in its menu on
the page, or end its pause with `POST /api/sessions/<sid>/ending`. A silenced session is removed as
any other.

A dead session goes with its board, registration record, lifeline and images, so its ended tab
disappears from the board. Leftovers of the same age go too: files and directories of the board that
belong to nothing any more (the table below).

**With and without the board server.** When the server is running, the command asks it to list and to
remove over the owner's channel only (`POST /api/cleanup`, see [Pairing and
callers](phone-and-network.md#pairing-and-callers)). A server older than the command does not know that request: nothing
is removed, and the command says to restart the service. A server that runs without the owner's
channel refuses it, and nothing is removed either. When the server is not running, the command
works on the state directory itself and never starts it; while the question is open it holds the state
directory's lock, so the server cannot start before you answer. Either way it looks at every entry
again right before removing it. One that came into use since it was listed is kept and reported.

**Exit codes.** 0 when it listed (`--dry-run`), found nothing, was told no, or removed everything it
could, entries kept because they came into use included. 1 when something could not be removed, when
it needed `--yes`, or when it could not do its work at all (a cage, a server that is too old, say).

## What the board writes

`<state>` is the state directory (`~/.claude/agent-board`), `<runtime>` is
`$XDG_RUNTIME_DIR/agent-board`, `<private>` is the private directory (`~/.local/state/agent-board`,
or `AGENT_BOARD_PRIVATE_DIR`), which is made with mode 0700, its files with mode 0600, only once
something is written there.

| What                  | Where                                                                                                                    | What bounds it                                                                                                          | Removed by `cleanup`                                 |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Boards                | `<state>/boards/<sid>.json`                                                                                              | The server's start removes bare ones and those of sessions dead for 30 days.                                            | Yes, of dead sessions.                               |
| Registration records  | `<state>/sessions/<sid>.json`                                                                                            | Nothing writes them any more.                                                                                           | Yes, with a dead session, or when there is no board. |
| Lifeline files        | `<state>/lifelines/<sid>`                                                                                                | They go with a board the server removes.                                                                                | Yes, with a dead session, or when there is no board. |
| Images                | `<state>/images/<session host>/`                                                                                         | See [Images](images.md): 24 hours, 20 per session host, 200 MiB in all.                                                   | Yes, with a dead session, or when no board links it. |
| Watcher directories   | `<state>/watchers/<watcher>/`                                                                                            | Nothing writes them any more.                                                                                           | Yes, when unmarked for over an hour.                 |
| Window layout notes   | `<state>/layouts/<window>.json`                                                                                          | Nothing writes them any more.                                                                                           | Yes.                                                 |
| Unfinished writes     | `*.tmp` in `boards`, `sessions` and `layouts`, and `<state>/recent-directories.tmp`                                      | The server's start removes those of boards.                                                                             | Yes.                                                 |
| Session host files    | `<runtime>/<name>.sock`, `.lock`, `.error`, `.record`, and an unfinished `.<name>.error.<pid>` or `.<name>.record.<pid>` | A session host removes its own when it ends, but for the record of a shell; the runtime directory is emptied at logout. | Yes, when nothing holds or answers to the name.      |
| Opening marks         | `<runtime>/.<word>.opening`                                                                                              | One a window being opened, removed by its viewer or when the opening fails; emptied at logout as above.                 | Yes.                                                 |
| Event log             | `<state>/events.jsonl`, `events.jsonl.1`                                                                                 | Rotated at 4 MiB, with one previous file.                                                                               | No.                                                  |
| Recent directories    | `<state>/recent-directories.json`                                                                                        | The ten most recent.                                                                                                    | No.                                                  |
| Server lock           | `<state>/server.lock`                                                                                                    | One empty file.                                                                                                         | No.                                                  |
| Settings and the unit | `~/.config/agent-board/`, `~/.config/systemd/user/`                                                                      | One file each.                                                                                                          | No.                                                  |
| Push key              | `<private>/push-key.json`                                                                                                | One file, made on first use and never replaced.                                                                         | No.                                                  |
| Push subscriptions    | `<private>/push-subscriptions.json`                                                                                      | At most 8; see [Push notifications](notifications.md#push-notifications).                                                               | No.                                                  |
| Switches for reports  | `<private>/report-notifications.json`                                                                                    | At most one entry a subscription.                                                                                       | No.                                                  |
| Deploy queue          | `<private>/deploy-queue.json`                                                                                            | The server's start removes deployments finished for more than 30 days.                                                  | No.                                                  |
| Deploy readings       | `<private>/deploy-readings.json`                                                                                         | A reading goes with its entry; a workflow's jobs are forgotten after 90 days unused.                                    | No.                                                  |
| Deploy lines          | `<private>/deploy-lines.json`                                                                                            | What the hub declared and was told; what concerns a deployment goes with its entry.                                     | No.                                                  |
| Paired devices        | `<private>/paired-devices.json`                                                                                          | One entry a device, until `devices revoke`.                                                                             | No.                                                  |
| Timeline files        | `<private>/timelines/<sid>.jsonl`                                                                                        | 5,000 entries. The server's start removes those without a board, and all with the setting off.                          | Yes, with the session's board.                       |
| Repository reads      | `<private>/repository-reads/read-<random>/`                                                                              | One a running read, removed after it; the server's start removes what was left.                                         | No.                                                  |
| Owner's channel       | `<runtime>/owner-<port>.channel`                                                                                         | One a port; the next start replaces a left one.                                                                         | No.                                                  |
| Recordings            | the directory given to `launch --record`                                                                                 | Nothing.                                                                                                                | No.                                                  |

Outside these, `agent-board noctalia install`, which only you run, writes the plugin's files into
`noctalia/plugins/agent-board/` of your data directory (see [On the Noctalia
bar](noctalia.md)). `agent-board noctalia uninstall` removes them; `cleanup` does not.

The record of a shell (`.record`) never holds a keystroke, anything the shell or its programs
printed, or a title.

The directory of a read of [a task's or a phase's changes](initiatives.md#the-changes-of-tasks-and-phases) is a
small `git` directory with a fixed configuration, rebuilt indexes and tree objects: they hold names,
modes and ids, never the content of a file. Where there is no private directory, or the directory
cannot be made in it, commits are read through such a directory in the system's temporary directory,
and working files are not read. The server's start does not remove one left there.

A server without a deploy queue makes it from the deploy rows of the boards. One that cannot use the
file leaves it as it is, says why in its log and deploys nothing until you mend it or move it away
and restart it. A server without a private directory deploys nothing either.

A server that cannot use the file of the deploy lines says so in its log, leaves it as it is and
keeps what it learns in memory: the hub has to declare `--lines` again after a restart.

The list of paired devices holds a digest of each device token, not the token. Pairing codes and
terminal tickets are kept in memory only.

`cleanup` also never removes what is not the board's own: Claude Code's files (its settings and
transcripts, for example) and the files of other tools.

**Running it regularly.** A `systemd` user timer, or a cron job, can call
`~/code/agent-board/bin/agent-board cleanup --yes`; the board installs nothing of the
kind, and without a terminal `--yes` is needed. cron sets no `XDG_RUNTIME_DIR`, so a run from it while
the server is stopped keeps every board that has a link.
