//! The texts `agent-board` prints for people: the top-level usage and the help of the
//! commands that have one.
//!
//! The help of a command is laid out by `clap`; what it cannot lay out itself is here, with the
//! templates that order the sections.

use board_core::deployments::{RowState, RunState};
use board_noctalia::PLUGIN_ID;

/// What a usage error prints, and what `agent-board --help` prints.
pub const USAGE: &str = "usage: agent-board <command> [arguments]

Sessions you can leave and rejoin:
  launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--] [ARGS]...
  list
  attach <NAME>
  detach <NAME>
  kill [--force] <NAME>... | --all

Tidying up:
  cleanup [--older-than <AGE>] [--dry-run] [--yes]
See 'agent-board <command> --help' for any of these six, and for item,
show, done, finished, initiative and deployment below.

Push notifications:
  push list | status | test [<id>] | remove <id>
      the devices subscribed to them; see 'agent-board push --help'

Paired devices:
  pair [--name <name>]    devices [revoke <name>]
      see 'agent-board pair --help' and 'agent-board devices --help'

Usage of the Claude subscriptions:
  usage
      the last reading the board holds; see 'agent-board usage --help'

Callers of the board server:
  callers
      who called which route with which credential since it started; see
      'agent-board callers --help'

The widget on the Noctalia bar:
  waiting [--json]
      what waits for you on the board; see 'agent-board waiting --help'
  noctalia install | status | uninstall
      its files for Noctalia; see 'agent-board noctalia --help'

The board:
  item <id> [json]        show                      done <id> [note]
  finished [<one line>]
      say that the session's work is complete, until its next turn
  initiative <dir> | --none
      show the phases and tasks of the initiative in this directory on the
      session's tab
  deployment <verb> ...
      the deploy queue: hub, add, show, state, hold, run, note, list, find, wait
  --session <SID>, with any of these six:
      another session than the one this runs in
  serve  event  start-note";

pub const LAUNCH_ABOUT: &str =
    "Start Claude Code in this terminal as a session you can leave and rejoin.";

pub const LAUNCH_USAGE: &str = "agent-board launch [OPTIONS] [--] [ARGS]...";

pub const LAUNCH_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}{after-help}";

pub const LAUNCH_AFTER_HELP: &str = r#"Examples:
  agent-board launch                  claude-cage in this directory
  agent-board launch --host           claude on the host
  agent-board launch --resume         claude-cage, resuming a conversation
  agent-board launch --host -c "fix it"
                                      claude on the host, with -c "fix it"
  agent-board launch --name api --cwd ~/code/api
                                      claude-cage named api in ~/code/api
  agent-board launch --name api -- --name x
                                      -- before claude's own --name, --cwd,
                                      --host, --cage or --help

Good to know:
  Closing the terminal does not end the session: it carries on.
    Find it with: agent-board list
    Rejoin it with: agent-board attach <NAME>
  The session ends when claude-cage or claude exits.
  Run this on the host, not inside a cage.
  Do not press Ctrl+Z in a launched session: it does not suspend to the
  shell, and it can hang the session or leave the terminal broken."#;

pub const LIST_ABOUT: &str = "List the running sessions started with agent-board launch.";

pub const LIST_TEMPLATE: &str = "{about}

{usage-heading} {usage}

For each session: its name, its kind (claude or shell), where it runs (host or
cage), its size, the terminals and browsers showing it, and its directory.

{all-args}{after-help}";

pub const LIST_AFTER_HELP: &str = "Example:
  agent-board list

Good to know:
  Run this on the host, not inside a cage.
  A session started by an agent-board this one cannot talk to is listed
  with a note; it keeps running.";

pub const ATTACH_ABOUT: &str = "Join a running session from this terminal.";

pub const ATTACH_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}

Shows the session's current screen and lets you type into it, next to the
terminal it was launched from and any other. Typing here gives the session
this terminal's size. If this terminal is smaller than the session, you see
a notice instead until you type or enlarge the window.{after-help}";

pub const ATTACH_AFTER_HELP: &str = "Example:
  agent-board attach api

Good to know:
  No key detaches. Close this terminal, or run agent-board detach <NAME>
  from another one: the session carries on either way.
  Run this on the host, not inside a cage.
  Do not press Ctrl+Z in the session.";

pub const DETACH_ABOUT: &str = "Make every terminal let go of a session, which carries on.";

pub const DETACH_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}

Every terminal showing the session lets go of it, the one it was launched
from included: that one shows a note and can then be closed. Rejoin with
agent-board attach <NAME>.{after-help}";

pub const DETACH_AFTER_HELP: &str = "Example:
  agent-board detach api

Good to know:
  Run this on the host, not inside a cage.";

pub const KILL_ABOUT: &str =
    "End sessions: their programs are asked to end, and killed if they do not.";

pub const KILL_USAGE: &str = "agent-board kill [--force] <NAME>...
       agent-board kill [--force] --all";

pub const KILL_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}

Each session named ends for every terminal and viewer showing it, the one it
was launched from included, and each gets its prompt back as when the program
exits on its own. The program is asked to terminate first (a shell is hung up
instead), and is killed if it has not ended after 10 seconds. For a cage
session the container is removed.

The program is not asked about unsaved work. To end one session politely
instead, attach to it and exit the program: agent-board attach <NAME>.
--all ends every running session at once, Claude sessions and shells alike,
without asking.

Use --force when kill says that it could not reach a session or that the
session has not ended. The way above is tried first. Only when it fails is the
agent-board process that hosts the session ended itself. The program loses
its terminal then and normally ends with it, but that is not checked, and the
container of a cage session may keep running.{after-help}";

pub const KILL_AFTER_HELP: &str = "Examples:
  agent-board kill api
  agent-board kill api web
  agent-board kill --all
  agent-board kill --force api

Good to know:
  Run this on the host, not inside a cage.
  It returns when the sessions are gone. Its status is 0 only when every
  session ended.";

pub const LAUNCH_ARGS_HELP: &str = "Passed to claude-cage or claude unchanged, from the first
word this command does not know (its own options first)";

pub const LAUNCH_NAME_HELP: &str = "Name the session (letters, digits, . _ -); it must not be
in use [default: the directory's name, made unique]";

pub const LAUNCH_NO_TERMINAL_HELP: &str = "Run the session with no terminal of its own; join it
with agent-board attach <NAME>. The board uses this to
start a session without a window";

pub const SESSION_NAME_HELP: &str = "The session's name, as agent-board list shows it";

pub const KILL_NAMES_HELP: &str = "The sessions' names, as agent-board list shows them";

pub const KILL_ALL_HELP: &str = "End every running session, shells too";

pub const KILL_FORCE_HELP: &str = "Also end a session that cannot be reached or does not go";

pub const CLEANUP_ABOUT: &str = "Remove what the board keeps for sessions that are gone.";

pub const CLEANUP_USAGE: &str = "agent-board cleanup [--older-than <AGE>] [--dry-run] [--yes]";

pub const CLEANUP_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}

It lists what would go, with each size, and asks before it removes anything.
What goes are dead sessions and leftovers: files of the board that belong to
nothing any more. A dead session is one whose lifeline nobody holds, and whose
link names no session host that is there and no start the board server
remembers. Archived or not makes no difference, and whatever cannot be told
counts as not dead.

The age is the time since the session's board file last changed. So:
  - a session left untouched for ten days that ended yesterday goes at once;
  - archiving a session or ticking an item starts its age again.
Nothing that changed within the last minute is ever removed.{after-help}";

pub const CLEANUP_AFTER_HELP: &str = "Examples:
  agent-board cleanup --dry-run       list what would go, remove nothing
  agent-board cleanup                 list, then ask
  agent-board cleanup --older-than 36h
                                      what is older than 36 hours
  agent-board cleanup --yes           without a terminal, as in a script

Never removed:
  Anything of a session that is not dead; events.jsonl, events.jsonl.1,
  recent-directories.json and server.lock; and everything outside the state
  directory and the runtime directory, such as the environment file, the unit,
  browser profiles, recordings and Claude Code's files.
  A session with a pause is kept as well, however old it is, until its pause
  is ended (see docs/updating.md).

Good to know:
  Run this on the host, not inside a cage.
  It never starts the board server. Without a running one it works on the
  state directory itself, and the server cannot start until you answer.
  Without a terminal, only --yes removes anything.";

pub const CLEANUP_OLDER_THAN_HELP: &str = "Take only what last changed at least this long ago, in
whole days (7d) or hours (36h)";

pub const CLEANUP_DRY_RUN_HELP: &str = "List what would go, and remove nothing";

pub const CLEANUP_YES_HELP: &str = "Remove what is listed without asking";

/// The layout of the help of a command on a session's board.
pub const BOARD_TEMPLATE: &str = "{about}

{usage-heading} {usage}{after-help}";

pub const ITEM_ABOUT: &str = "Add an item to a session's board, or change fields of one.";

pub const ITEM_USAGE: &str = "agent-board item <ID> [JSON]";

pub const ITEM_AFTER_HELP: &str = r#"  <ID>             a short slug such as merge-pr-412, the item's for good
  [JSON]           an object of the fields to set, else read from stdin;
                   fields left out keep their values
  --session <SID>  another session than the one this runs in
  --phase <ID>     the phase of the session's initiative it belongs to
  --task <ID>      the task of that phase it stands for
  --deploy-ready   offer your open pull request (kind pr) for deploying, when
                   it is ready to be merged; the user decides
  --no-deploy-ready
                   take the offer back
                   With either and no JSON, stdin is not read.

Kinds (kind):
  decision     the user chooses
  action       the user does it
  pr           a pull request
  waiting      blocked on someone else
  report       something for the user to read

Fields:
  title        imperative and specific
  why          why it exists, in a sentence or two
  unblocks     what can go on once it is done
  order        number: what comes first, or the merge order
  status       open (a new item), done or dropped
  url          an https link
  linkLabel    what the link leads to; required with url, but not for pr
  options      of a decision: [{"label": "Keep", "detail": "optional"}]
  recommended  the label of the option you recommend
  commands     for the user to run: [{"text": "make", "label": "On the host"}];
               at most 8; text up to 2000 characters, label one line up to 120
  note         merge conditions, or why the item is still open
  repo         of a pull request: "owner/name"
  number       of a pull request, as a number: 412
  body         of a report: Markdown, up to 8000 characters
  tone         of a report: "warning" for a warning, else left out

A pull request opened with gh pr create lists itself. Add one opened another
way with kind pr and its url.

Rules:
  Close an item of your own board yourself: status done.
  Set status dropped when something became unnecessary.
  An action that turns out not done is set to open again, with a note.
  A report is an answer to something the user typed, the result of work they
  asked for, what you decided without asking, or a warning. Write one per
  finished piece of work. A question is a decision, never a report.

Silent on success. A refusal prints the reason and exits with status 1.
Deployments are in a queue of their own: agent-board deployment --help.

Example:
  agent-board item merge-pr-412 <<'JSON'
  {"kind": "action", "title": "Merge shop#412", "why": "Approved and green."}
  JSON"#;

pub const SHOW_ABOUT: &str = "Print a session's board as JSON: the session and its items.";

pub const SHOW_USAGE: &str = "agent-board show";

pub const SHOW_AFTER_HELP: &str = "  --session <SID>  another session than the one this runs in

An item holds the fields written to it and those the server adds. Among them,
user is what the user handed back: the answer to a decision, the reply to a
report, or the done mark on an action.

A refusal prints the reason and exits with status 1.

Example:
  agent-board show";

pub const DONE_ABOUT: &str = "Hand an action back as done, as the agent that did its task.";

pub const DONE_USAGE: &str = "agent-board done <ID> [NOTE]";

pub const DONE_AFTER_HELP: &str = r#"  <ID>             the id of an open action
  [NOTE]           one quoted line on what you did
  --session <SID>  the session whose board has the action, when it is not the
                   one this runs in, which is the usual case

This counts as the user's tick: the session of the board checks the action and
closes it. Do the task and verify it first; if you could not do it, do not run
this. For an action of your own board, set status done with agent-board item
instead.

Prints what it did. A refusal prints the reason and exits with status 1.

Example:
  agent-board done rotate-key "Rotated the key and redeployed""#;

pub const FINISHED_ABOUT: &str = "Say that the session's work is complete.";

pub const FINISHED_USAGE: &str = "agent-board finished [<LINE>]";

pub const FINISHED_AFTER_HELP: &str = r#"  [<LINE>]         one quoted line on the outcome
  --session <SID>  another session than the one this runs in

Call it when your own part is done; items for the user can still be open.
The session's next turn takes it back by itself, so there is nothing to undo.

Prints what it did. A refusal, as for a session without a board, prints the
reason and exits with status 1.

Example:
  agent-board finished "The parser is merged and deployed""#;

pub const INITIATIVE_ABOUT: &str =
    "Show the phases and tasks of an initiative on the session's tab.";

pub const INITIATIVE_USAGE: &str = "agent-board initiative <DIR>
       agent-board initiative --none";

pub const INITIATIVE_AFTER_HELP: &str =
    "  <DIR>            name the initiative's directory, an absolute path
  --none           take it back
  --session <SID>  another session than the one this runs in

The directory holds the initiative's PHASES.json. The board server reads it and
each phase's TASKS.json itself and follows their changes, so one call is enough.
It never writes to them.

Silent on success. A refusal prints the reason and exits with status 1.

Example:
  agent-board initiative /home/dev/initiatives/new-checkout

Good to know:
  From a cage, give the path the directory has on the host.
  After /clear or a resume in a launched session the directory is kept.";

pub const DEPLOYMENT_ABOUT: &str =
    "The deploy queue, which the session accepted as the deploy hub works on.";

pub const DEPLOYMENT_USAGE: &str = "agent-board deployment <VERB> ...";

/// The verbs, the states a session can write, as the server accepts them, and an example.
pub fn deployment_after_help() -> String {
    let row_states = RowState::words();
    let run_states = RunState::words();
    format!(
        "  hub [--notes] [--lines] declare you are the deploy hub; --notes: you read
                         notes; --lines: GitHub news is typed; --none: no more
  add <URL> [--title <TEXT>]
                         add a queued row and print its id
  show <ID>              print a row, the user's deploy note, which is theirs
                         and not yours to change, and the signals they gave
  state <ID> <STATE> [--note <TEXT>] [--question <ITEM>]
                         set the state; without --note your note stays;
                         --question, with needs_you: your item that asks
  hold <ID> --before <TEXT>
                         hold before this, until the user lets you go on
  run <ID> <RUN_URL> <RUN_STATE> [--label <TEXT>] [--stage <TEXT>]
                         add or update a run; without --stage it has no stage
  note <ID> <TEXT>       set your note on a row; \"\" removes it
  list [--all]           the queue's unfinished rows (--all: every row),
                         tab-separated: id, state, ended/all runs, title, note
  find <URL>...          what the queue says of these pull requests, as JSON
                         (null: no row); exit 3 refused, 4 no server answers
  wait <URL> merged|deployed|--none
                         have the board tell you then; --none: no more
  --session <SID>        another session than the one this runs in (any verb)

States:     {row_states}
Run states: {run_states}

<URL> is a GitHub pull request or workflow run, <RUN_URL> a workflow run
(https://github.com/<owner>/<repo>/actions/runs/<run id>).
The accepted hub alone works on the queue. The user accepts one on the Deploys
place, unless the board started it. Others may use only hub, find and wait.
succeeded and cancelled finish a row, and a cancelled one is not shown.
add of a finished row starts it anew; of a requested one (asked for by the user,
set by the server only) takes it over; of any other leaves it as it is and says
on stderr that it is under way.
Only add, show, list and find print on success. A failure prints why, exits 1.
An agent that is handed a row writes only that row: its state, runs and note.

Example:
  agent-board deployment add https://github.com/example-org/shop/pull/12
  agent-board deployment run deploy-example-org-shop-12 \\
    https://github.com/example-org/shop/actions/runs/901 running --label build
  agent-board deployment state deploy-example-org-shop-12 succeeded"
    )
}

pub const USAGE_REPORT_ABOUT: &str =
    "The usage of your Claude subscriptions, as the board last read it.";

pub const USAGE_REPORT_AFTER_HELP: &str =
    "Prints the last reading the board holds. It runs nothing, and it never starts
the board server.
\"active\" means that the account's use rose in a recent reading; it lags by the
time between readings.
Reading the usage must be switched on: set AGENT_BOARD_USAGE=1 for the board
server.";

pub const CALLERS_ABOUT: &str = "Who called which route of the board server with which credential.";

pub const CALLERS_AFTER_HELP: &str =
    "Prints what the running board server counted since it started, which it keeps
in memory only. First come the requests that would be refused once each route is
for its kinds of caller alone. Nothing is refused because of this record.

  for         the kinds of caller the route is for: session, device (a paired
              device) or owner (the owner's channel); - for anyone
  credential  what the request came with: a session key, a device token, a
              terminal ticket, the owner's channel or nothing
  program     the command line, the page in a browser, the userscript or other

A session key on a tab that is not its session's own is marked \"another's tab\".
This command never starts the board server.";

pub const WAITING_ABOUT: &str = "What waits for you on the board, session by session.";

pub const WAITING_USAGE: &str = "agent-board waiting [--json]";

pub const WAITING_AFTER_HELP: &str =
    "  --json  one JSON document instead of the words, whatever happened

Prints how many items wait for you, then a line for each session that has any.
The document of --json holds state (ok, unreachable or older board), boardUrl
and widgetVersion. With ok it also holds version, total and groups, each session
with the address of its tab, and usage where the board reads the usage of the
Claude subscriptions; with unreachable, the reason. Where the board's address
is not known, boardUrl is missing.

Exit status: 0 printed, 3 the board cannot be reached, 4 the board is older
than this command. Where the board's address is not known, --json ends with 3,
and the form in words with an error and 1.
This command waits 2 seconds at most and never starts the board server.";

pub const NOCTALIA_ABOUT: &str = "The files of the board's widget for the Noctalia bar.";

pub const NOCTALIA_USAGE: &str = "agent-board noctalia <VERB> [--data-dir <directory>]";

pub const NOCTALIA_AFTER_HELP: &str = "  install    write them, or bring them up to date
  status     say whether they are installed, and in which version
  uninstall  remove them
  --data-dir <directory>
             the data directory, instead of $XDG_DATA_HOME or ~/.local/share

The files go to noctalia/plugins/agent-board/ in the data directory. install
also writes installed.json there, which names this program, the version and the
files. A directory that holds another plugin is left as it is. Turning the
plugin on and putting it on a bar are left to you: install says how.

Exit status: 0 done, 1 refused or failed.
install and uninstall are refused inside a cage. No verb runs another program.";

pub const NOCTALIA_DATA_DIR_HELP: &str = "Instead of $XDG_DATA_HOME or ~/.local/share";

/// What stays with the user once the files are there.
pub fn noctalia_steps_after_install() -> String {
    format!(
        r#"Two steps are left, both in Noctalia:
  1. noctalia msg plugins enable {PLUGIN_ID}
  2. Settings, the bar, "Add widget", "agent-board"; or, in the configuration, a widget with
     type = "{PLUGIN_ID}:mark" named in a bar's start, center or end
"#
    )
}

pub fn noctalia_steps_after_uninstall() -> String {
    format!(
        "Two steps are left, both in Noctalia:
  1. take the widget off the bar
  2. noctalia msg plugins disable {PLUGIN_ID}
"
    )
}

pub const PUSH_ABOUT: &str = "The devices subscribed to the board's push notifications.";

pub const PUSH_USAGE: &str = "agent-board push <VERB> ...";

pub const PUSH_AFTER_HELP: &str =
    "  list           each subscription, with the address its device has the board at
  status         whether devices can be notified, and why not
  test [<ID>]    send the test notification to one device, or to every one
  remove <ID>    end the subscription of a device

<ID> is the first field of a subscription, as list and status print it.
status shows no key, no push address past its host and no address of the board,
so its output can be shared as it is.
These commands never start the board server.";

pub const PAIR_ABOUT: &str = "Make a pairing code, which pairs one new device with the board.";

pub const PAIR_USAGE: &str = "agent-board pair [--name <NAME>]";

pub const PAIR_AFTER_HELP: &str =
    "  --name <NAME>  what to call the device; without it the device can name itself

Prints the code and how long it is good for, then a pairing link and the link
as a QR code. The link is at the https address of AGENT_BOARD_HTTPS_ADDRESS;
without one it names this machine alone. A code works once, and a code made
before stays good. Give it only to the device you want to pair.
This command never starts the board server.";

pub const DEVICES_ABOUT: &str = "The devices paired with the board.";

pub const DEVICES_USAGE: &str = "agent-board devices [revoke <NAME>]";

pub const DEVICES_AFTER_HELP: &str =
    "Without a verb it lists each device with the day it was paired and its last use,
which is noted about once an hour.

  revoke <NAME>  end the pairing of a device

'agent-board pair' makes the code that pairs a new device.
These commands never start the board server.";

pub const DEVICES_REVOKE_AFTER_HELP: &str =
    "The device is refused from then on, and the terminals it opened are closed. To
use the board as a paired device again it needs a new pairing code.";

pub const PUSH_LIST_AFTER_HELP: &str =
    "The address holds this computer's name: leave it out of what you share.";

pub const PUSH_REMOVE_AFTER_HELP: &str =
    "A device whose switch is still on subscribes again when it next opens the board.";
