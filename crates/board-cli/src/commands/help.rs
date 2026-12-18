//! The texts `session-board` prints for people: the top-level usage and the help of the
//! launcher's commands.
//!
//! The help of a command is laid out by `clap`; what it cannot lay out itself is here, with the
//! templates that order the sections.

/// What a usage error prints, and what `session-board --help` prints.
pub const USAGE: &str = "usage: session-board <command> [arguments]

Sessions you can leave and rejoin:
  launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--] [ARGS]...
  list
  attach <NAME>
  detach <NAME>
See 'session-board <command> --help' for any of these four.

The board:
  session <sid> [json]    item <sid> <id> [json]    show <sid>
  done <sid> <id> [note]  watch <sid>               stats [sid]
  start  stop  serve  toggle  relink  ended  register";

pub const LAUNCH_ABOUT: &str =
    "Start Claude Code in this terminal as a session you can leave and rejoin.";

pub const LAUNCH_USAGE: &str = "session-board launch [OPTIONS] [--] [ARGS]...";

pub const LAUNCH_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}{after-help}";

pub const LAUNCH_AFTER_HELP: &str = r#"Examples:
  session-board launch                  claude-cage in this directory
  session-board launch --host           claude on the host
  session-board launch --resume         claude-cage, resuming a conversation
  session-board launch --host -c "fix it"
                                        claude on the host, with -c "fix it"
  session-board launch --name api --cwd ~/code/api
                                        claude-cage named api in ~/code/api
  session-board launch --name api -- --name x
                                        -- before claude's own --name, --cwd,
                                        --host, --cage or --help

Good to know:
  Closing the terminal does not end the session: it carries on.
    Find it with: session-board list
    Rejoin it with: session-board attach <NAME>
  The session ends when claude-cage or claude exits.
  Run this on the host, not inside a cage.
  Do not press Ctrl+Z in a launched session: it does not suspend to the
  shell, and it can hang the session or leave the terminal broken."#;

pub const LIST_ABOUT: &str = "List the running sessions started with session-board launch.";

pub const LIST_TEMPLATE: &str = "{about}

{usage-heading} {usage}

For each session: its name, where it runs (host or cage), its size, the
terminals and browsers showing it, and its directory.

{all-args}{after-help}";

pub const LIST_AFTER_HELP: &str = "Example:
  session-board list

Good to know:
  Run this on the host, not inside a cage.
  A session started by a session-board this one cannot talk to is listed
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
  session-board attach api

Good to know:
  No key detaches. Close this terminal, or run session-board detach <NAME>
  from another one: the session carries on either way.
  Run this on the host, not inside a cage.
  Do not press Ctrl+Z in the session.";

pub const DETACH_ABOUT: &str = "Make every terminal let go of a session, which carries on.";

pub const DETACH_TEMPLATE: &str = "{about}

{usage-heading} {usage}

{all-args}

Every terminal showing the session lets go of it, the one it was launched
from included: that one shows a note and can then be closed. Rejoin with
session-board attach <NAME>.{after-help}";

pub const DETACH_AFTER_HELP: &str = "Example:
  session-board detach api

Good to know:
  Run this on the host, not inside a cage.";

pub const LAUNCH_ARGS_HELP: &str = "Passed to claude-cage or claude unchanged, from the first
word this command does not know (its own options first)";

pub const LAUNCH_NAME_HELP: &str = "Name the session (letters, digits, . _ -); it must not be
in use [default: the directory's name, made unique]";

pub const SESSION_NAME_HELP: &str = "The session's name, as session-board list shows it";
