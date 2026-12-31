//! The subcommands of `agent-board`.
//!
//! The arguments are read the way the shell launcher read them: every positional is optional and
//! may start with a hyphen, a missing one is the same as an empty one, and what is left over is
//! ignored. `deployment` and `show` are strict about their arguments. The commands on the board of
//! the current session take the option `--session` besides.

pub mod callers;
pub mod cleanup;
pub mod current_session;
pub mod deployment;
pub mod devices;
pub mod done;
pub mod event;
pub mod finished;
mod help;
pub mod initiative;
pub mod item;
pub mod lifeline;
pub mod noctalia;
pub mod pair;
pub mod push;
mod running_server;
pub mod serve;
pub mod session_host;
pub mod show;
pub mod start_note;
pub mod usage;
pub mod waiting;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{ArgAction, ColorChoice, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::cage;
use crate::client::RequestError;
use crate::context::Context;
use current_session::{SessionOption, ignored_argument};
use help::USAGE;

/// The commands that have a `--help` and usage errors of their own.
const COMMANDS_WITH_HELP: [&str; 19] = [
    "launch",
    "list",
    "attach",
    "detach",
    "kill",
    "cleanup",
    "item",
    "show",
    "done",
    "finished",
    "initiative",
    "deployment",
    "push",
    "pair",
    "devices",
    "usage",
    "callers",
    "waiting",
    "noctalia",
];

const OLDER_SERVER: &str = "the board server is older than this command and has to be restarted";

/// Why a command failed, and with what exit status.
///
/// The message is printed by `main`, prefixed with the program name. A command that has already
/// written its own explanation to stderr reports [`Failure::silent`], so that nothing is printed
/// twice.
#[derive(Debug, thiserror::Error)]
#[error("{}", .message.as_deref().unwrap_or_default())]
pub struct Failure {
    message: Option<String>,
    code: u8,
}

impl Failure {
    /// A failure with exit status 1.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self::with_code(message, 1)
    }

    #[must_use]
    pub fn with_code(message: impl Into<String>, code: u8) -> Self {
        Self {
            message: Some(message.into()),
            code,
        }
    }

    /// A failure that has been explained already, which only sets the exit status.
    #[must_use]
    pub fn silent(code: u8) -> Self {
        Self {
            message: None,
            code,
        }
    }

    /// What `main` prints, if anything.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    #[must_use]
    pub fn code(&self) -> u8 {
        self.code
    }
}

/// What a command says of a request the server did not carry out.
fn server_failure(error: &RequestError) -> Failure {
    if error.is_unknown_route() {
        Failure::new(OLDER_SERVER)
    } else {
        Failure::new(error.to_string())
    }
}

/// The command line. Help and version flags are not options of the board's commands, so they are
/// arguments like any other, and end up as a usage error where they are not a positional. The
/// commands which [`command`] gives a help flag are the exception.
#[derive(Debug, Parser)]
#[command(
    name = "agent-board",
    disable_help_flag = true,
    disable_help_subcommand = true,
    disable_version_flag = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// What `agent-board` is asked to do.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Run the board server in the foreground
    Serve {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Make the home directory use this checkout (run on the host)
    Install,
    #[command(
        about = help::LAUNCH_ABOUT,
        override_usage = help::LAUNCH_USAGE,
        help_template = help::LAUNCH_TEMPLATE,
        after_help = help::LAUNCH_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Launch {
        /// Run claude-cage, in a new cage (the default)
        #[arg(long)]
        cage: bool,
        /// Run claude on the host instead
        #[arg(long, conflicts_with = "cage")]
        host: bool,
        #[arg(long, value_name = "NAME", help = help::LAUNCH_NAME_HELP)]
        name: Option<String>,
        /// Start in DIR instead of the current directory
        #[arg(long, value_name = "DIR")]
        cwd: Option<PathBuf>,
        #[arg(long, help = help::LAUNCH_NO_TERMINAL_HELP)]
        no_terminal: bool,
        #[arg(long, hide = true)]
        record: Option<PathBuf>,
        #[arg(long, hide = true)]
        resumed_start: Option<String>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, help = help::LAUNCH_ARGS_HELP)]
        args: Vec<OsString>,
    },
    #[command(
        about = help::LIST_ABOUT,
        help_template = help::LIST_TEMPLATE,
        after_help = help::LIST_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    List,
    #[command(
        about = help::ATTACH_ABOUT,
        help_template = help::ATTACH_TEMPLATE,
        after_help = help::ATTACH_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Attach {
        // The word of the opening of a window that started this `attach`. The board tells the
        // process apart by it, and `attach` attaches only while that opening is not given up.
        #[arg(long, hide = true)]
        opening: Option<String>,
        #[arg(help = help::SESSION_NAME_HELP)]
        name: String,
    },
    #[command(
        about = help::DETACH_ABOUT,
        help_template = help::DETACH_TEMPLATE,
        after_help = help::DETACH_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Detach {
        #[arg(help = help::SESSION_NAME_HELP)]
        name: String,
    },
    #[command(
        about = help::KILL_ABOUT,
        override_usage = help::KILL_USAGE,
        help_template = help::KILL_TEMPLATE,
        after_help = help::KILL_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Kill {
        #[arg(
            value_name = "NAME",
            required_unless_present = "all",
            conflicts_with = "all",
            help = help::KILL_NAMES_HELP
        )]
        names: Vec<String>,
        #[arg(long, help = help::KILL_ALL_HELP)]
        all: bool,
        #[arg(long, help = help::KILL_FORCE_HELP)]
        force: bool,
    },
    #[command(
        about = help::CLEANUP_ABOUT,
        override_usage = help::CLEANUP_USAGE,
        help_template = help::CLEANUP_TEMPLATE,
        after_help = help::CLEANUP_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Cleanup {
        #[arg(
            long,
            value_name = "AGE",
            default_value = "7d",
            allow_hyphen_values = true,
            help = help::CLEANUP_OLDER_THAN_HELP
        )]
        older_than: cleanup::Age,
        #[arg(long, help = help::CLEANUP_DRY_RUN_HELP)]
        dry_run: bool,
        #[arg(long, help = help::CLEANUP_YES_HELP)]
        yes: bool,
    },
    #[command(
        about = help::PUSH_ABOUT,
        override_usage = help::PUSH_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::PUSH_AFTER_HELP,
        arg_required_else_help = false,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Push {
        #[command(subcommand)]
        verb: push::Verb,
    },
    #[command(
        about = help::PAIR_ABOUT,
        override_usage = help::PAIR_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::PAIR_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Pair {
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
    },
    #[command(
        about = help::DEVICES_ABOUT,
        override_usage = help::DEVICES_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::DEVICES_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Devices {
        #[command(subcommand)]
        verb: Option<devices::Verb>,
    },
    #[command(
        about = help::USAGE_REPORT_ABOUT,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::USAGE_REPORT_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Usage,
    #[command(
        about = help::CALLERS_ABOUT,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::CALLERS_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Callers,
    #[command(
        about = help::WAITING_ABOUT,
        override_usage = help::WAITING_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::WAITING_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Waiting {
        #[arg(long)]
        json: bool,
    },
    #[command(
        about = help::NOCTALIA_ABOUT,
        override_usage = help::NOCTALIA_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::NOCTALIA_AFTER_HELP,
        arg_required_else_help = false,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Noctalia {
        #[command(subcommand)]
        verb: noctalia::Verb,
    },
    /// Host a shell in the foreground, without a terminal
    #[command(hide = true)]
    LaunchShell {
        #[arg(long)]
        name: String,
        /// The directory the program runs in
        #[arg(long, value_name = "DIR")]
        cwd: Option<PathBuf>,
        /// The program, then what it is given verbatim, after a `--`
        #[arg(required = true, last = true, allow_hyphen_values = true)]
        program_and_args: Vec<OsString>,
    },
    /// Make a pseudo-terminal the terminal of a program and run it, for the session host
    #[command(hide = true)]
    PtyTrampoline {
        /// Leave the program's process id out of its environment
        #[arg(long)]
        without_program_pid: bool,
        slave: PathBuf,
        /// The program, then what it is given verbatim, after a `--`
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        program_and_args: Vec<OsString>,
    },
    /// Put the launching terminal back in order if the session host is killed, for the session
    /// host
    #[command(hide = true)]
    TerminalGuard,
    /// `SessionStart` hook of a launched session: gives the session its start note
    StartNote {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Hook of a launched session: reports a session event to the board server
    Event {
        #[arg(allow_hyphen_values = true)]
        name: Option<OsString>,
        /// The further command whose calls the hook entry is for
        #[arg(allow_hyphen_values = true)]
        further_command: Option<OsString>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<OsString>,
    },
    #[command(flatten)]
    Client(ClientCommand),
}

/// The commands that work on a board server through its endpoint, given by a [`Context`].
///
/// Every positional is optional and takes hyphen values, and each variant ends in a hidden
/// catch-all that takes the arguments the command does not use. [`ClientCommand::Deployment`] and
/// [`ClientCommand::Show`] are the exceptions: they take exactly the arguments `clap` knows.
#[derive(Debug, PartialEq, Eq, Subcommand)]
pub enum ClientCommand {
    #[command(
        about = help::INITIATIVE_ABOUT,
        override_usage = help::INITIATIVE_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::INITIATIVE_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Initiative {
        #[command(flatten)]
        session: SessionOption,
        /// The absolute directory of the initiative, or `--none` to take it back
        #[arg(allow_hyphen_values = true)]
        directory: Option<OsString>,
        /// Refused, unlike the further arguments of the other commands
        #[arg(hide = true, allow_hyphen_values = true)]
        extra: Vec<OsString>,
    },
    #[command(
        about = help::DEPLOYMENT_ABOUT,
        override_usage = help::DEPLOYMENT_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::deployment_after_help(),
        arg_required_else_help = false,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Deployment {
        #[command(subcommand)]
        verb: deployment::Verb,
    },
    #[command(
        about = help::ITEM_ABOUT,
        override_usage = help::ITEM_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::ITEM_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Item {
        #[command(flatten)]
        session: SessionOption,
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
        #[arg(allow_hyphen_values = true)]
        json: Option<String>,
        #[command(flatten)]
        options: item::FieldOptions,
        #[arg(
            hide = true,
            value_name = "IGNORED",
            allow_hyphen_values = true,
            value_parser = item::ignored_argument
        )]
        _extra: Vec<String>,
    },
    #[command(
        about = help::SHOW_ABOUT,
        override_usage = help::SHOW_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::SHOW_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Show {
        #[command(flatten)]
        session: SessionOption,
    },
    #[command(
        about = help::DONE_ABOUT,
        override_usage = help::DONE_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::DONE_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Done {
        #[command(flatten)]
        session: SessionOption,
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
        #[arg(allow_hyphen_values = true)]
        note: Option<String>,
        #[arg(
            hide = true,
            value_name = "IGNORED",
            allow_hyphen_values = true,
            value_parser = ignored_argument
        )]
        _extra: Vec<String>,
    },
    #[command(
        about = help::FINISHED_ABOUT,
        override_usage = help::FINISHED_USAGE,
        help_template = help::BOARD_TEMPLATE,
        after_help = help::FINISHED_AFTER_HELP,
        color = ColorChoice::Never,
        term_width = 80
    )]
    Finished {
        #[command(flatten)]
        session: SessionOption,
        #[arg(allow_hyphen_values = true)]
        note: Option<String>,
        /// Refused, as a line that was not quoted
        #[arg(hide = true, allow_hyphen_values = true)]
        extra: Vec<String>,
    },
    /// Keep a session's lifeline held for as long as the process runs
    #[command(hide = true)]
    Lifeline {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(allow_hyphen_values = true)]
        pid: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
}

/// What a command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    /// Run the command.
    Run(Command),
    /// Print this text on standard output and succeed, without running anything.
    Help(String),
}

/// The command line as `clap` knows it: [`COMMANDS_WITH_HELP`] and their subcommands have the
/// help flag that the other commands, which read `--help` as an argument, do not.
fn command() -> clap::Command {
    COMMANDS_WITH_HELP
        .into_iter()
        .fold(Cli::command(), |command, name| {
            command.mut_subcommand(name, with_help)
        })
}

fn with_help(command: clap::Command) -> clap::Command {
    command
        .arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .action(ArgAction::Help)
                .help("Print this help"),
        )
        .mut_subcommands(with_help)
}

/// Reads the command line, whose first element is the program's name.
///
/// # Errors
///
/// Any line that is not a known subcommand with its arguments fails. A command with help says what
/// is wrong with its own line and points to its help; any other line fails with the usage
/// message.
pub fn parse<I, T>(args: I) -> Result<Parsed, Failure>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();
    if is_top_level_help(&args) {
        return Ok(Parsed::Help(USAGE.to_owned()));
    }
    let read = command()
        .try_get_matches_from(&args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match read {
        Ok(cli) => Ok(Parsed::Run(cli.command)),
        Err(error) if error.kind() == clap::error::ErrorKind::DisplayHelp => Ok(Parsed::Help(
            error.render().to_string().trim_end().to_owned(),
        )),
        Err(error) => Err(command_with_help(&args).map_or_else(
            || Failure::new(USAGE),
            |names| usage_failure(&names, &error),
        )),
    }
}

/// `--help` or `-h` on its own asks for the top-level help; after a command it is that command's
/// argument.
fn is_top_level_help(args: &[OsString]) -> bool {
    matches!(args, [_, flag] if flag == "--help" || flag == "-h")
}

/// The command with help that a command line is for, which `clap`'s error does not say: the first
/// argument after the program's name, when it is exactly the name of one, followed by the
/// subcommands named after it.
fn command_with_help(args: &[OsString]) -> Option<Vec<String>> {
    let mut words = args.iter().skip(1).map(|word| word.to_str());
    let first = words.next()??;
    if !COMMANDS_WITH_HELP.contains(&first) {
        return None;
    }
    let cli = command();
    let mut current = cli.find_subcommand(first)?;
    let mut names = vec![first.to_owned()];
    for word in words.map_while(|word| word) {
        let Some(next) = current.find_subcommand(word) else {
            break;
        };
        names.push(word.to_owned());
        current = next;
    }
    Some(names)
}

/// What is wrong with a line of the command `names`, its usage, and where to read more.
fn usage_failure(names: &[String], error: &clap::Error) -> Failure {
    let rendered = error.render().to_string();
    let reason = rendered
        .split("\n\n")
        .next()
        .unwrap_or_default()
        .trim_start_matches("error: ")
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(" ");
    let mut full = command();
    full.build();
    let usage = names
        .iter()
        .try_fold(&mut full, |command, name| command.find_subcommand_mut(name))
        .map_or_default(|subcommand| subcommand.render_usage().to_string());
    let name = names.join(" ");
    Failure::new(format!(
        "{name}: {reason}\n{usage}\nsee 'agent-board {name} --help'"
    ))
}

/// Fails inside a cage for the command `command`, which works on the host only.
fn refuse_in_cage(command: &str, reason: &str) -> Result<(), Failure> {
    if !cage::in_this_cage() {
        return Ok(());
    }
    Err(Failure::new(format!(
        "{command}: this runs on the host, not inside a cage: {reason}; run it in a terminal on \
         the host"
    )))
}

/// Runs `command`, which returns the exit status of the process when it did not fail.
/// `environment` is the value of [`current_session::ENVIRONMENT_ID`].
///
/// # Errors
///
/// Returns the [`Failure`] of the command.
pub fn run(
    ctx: &Context,
    environment: Option<&str>,
    command: ClientCommand,
) -> Result<ExitCode, Failure> {
    match command {
        ClientCommand::Initiative {
            session,
            directory,
            extra,
        } => initiative::run(
            ctx,
            &session.resolve(environment)?,
            directory.filter(|directory| !directory.is_empty()),
            &extra,
        ),
        ClientCommand::Deployment { verb } => {
            let sid = verb.session().resolve(environment)?;
            deployment::run(ctx, &sid, verb)
        }
        ClientCommand::Item {
            session,
            id,
            json,
            options,
            ..
        } => item::run(
            ctx,
            &session.resolve(environment)?,
            non_empty(id),
            non_empty(json),
            // An empty phase or task is sent, for the server to refuse.
            options,
        ),
        ClientCommand::Show { session } => show::run(ctx, &session.resolve(environment)?),
        ClientCommand::Done {
            session, id, note, ..
        } => done::run(
            ctx,
            &session.resolve(environment)?,
            non_empty(id),
            non_empty(note),
        ),
        ClientCommand::Finished {
            session,
            note,
            extra,
        } => finished::run(
            ctx,
            &session.resolve(environment)?,
            non_empty(note).as_deref(),
            &extra,
        ),
        ClientCommand::Lifeline { sid, pid, .. } => {
            lifeline::run(ctx, non_empty(sid), non_empty(pid))
        }
    }
}

/// An argument as the shell launcher read it, where one that is not given is the empty string.
fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use board_session_host::{host, pty};

    use super::item::FieldOptions;
    use super::*;

    fn parse_line_or_help(words: &[&str]) -> Result<Parsed, Failure> {
        parse(std::iter::once("agent-board").chain(words.iter().copied()))
    }

    fn parse_line(words: &[&str]) -> Result<Command, Failure> {
        parse_line_or_help(words).map(|parsed| match parsed {
            Parsed::Run(command) => command,
            Parsed::Help(_) => panic!("{words:?} is a request for help"),
        })
    }

    fn help(words: &[&str]) -> String {
        match parse_line_or_help(words) {
            Ok(Parsed::Help(text)) => text,
            other => panic!("{words:?} is not a request for help: {other:?}"),
        }
    }

    fn client(words: &[&str]) -> ClientCommand {
        match parse_line(words) {
            Ok(Command::Client(command)) => command,
            other => panic!("{words:?} is not a client command: {other:?}"),
        }
    }

    #[allow(
        clippy::unnecessary_wraps,
        reason = "it states the type of an optional field"
    )]
    fn some(value: &str) -> Option<String> {
        Some(value.to_owned())
    }

    fn extra(values: &[&str]) -> Vec<String> {
        values.iter().map(|&value| value.to_owned()).collect()
    }

    fn assert_usage_error(words: &[&str]) {
        let failure = parse_line(words).expect_err("not a command line");
        assert_eq!(failure.message(), Some(USAGE), "{words:?}");
        assert_eq!(failure.code(), 1, "{words:?}");
    }

    /// The message of the failure of a line of the launcher command `name`.
    fn launcher_error(words: &[&str], name: &str) -> String {
        let mut line = vec![name];
        line.extend_from_slice(words);
        let failure = parse_line(&line).expect_err("not a command line");
        assert_eq!(failure.code(), 1, "{line:?}");
        failure.message().expect("a message").to_owned()
    }

    #[test]
    fn the_usage_names_the_launcher_commands_and_the_board_commands() {
        assert_eq!(
            USAGE,
            "usage: agent-board <command> [arguments]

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
  serve  event  start-note"
        );
        assert!(USAGE.lines().all(|line| line.len() <= 80));
    }

    #[test]
    fn a_missing_unknown_or_help_subcommand_is_a_usage_error() {
        for words in [
            &[][..],
            &["nope"],
            &[""],
            &["--help", "x"],
            &["-h", "--help"],
            &["help"],
            &["--version"],
            &["-V"],
            &["-x", "show"],
            &["--", "show"],
            &["Show"],
        ] {
            assert_usage_error(words);
        }
    }

    #[test]
    fn serve_and_install_are_commands_of_their_own() {
        assert_eq!(
            parse_line(&["serve"]).expect("a command"),
            Command::Serve { _extra: vec![] }
        );
        assert_eq!(
            parse_line(&["serve", "-x", "y"]).expect("a command"),
            Command::Serve {
                _extra: extra(&["-x", "y"])
            }
        );
        assert_eq!(
            parse_line(&["install"]).expect("a command"),
            Command::Install
        );
    }

    #[test]
    fn the_commands_of_the_hooks_in_the_users_settings_are_gone() {
        for name in ["relink", "ended", "register", "instruction"] {
            assert_usage_error(&[name]);
        }
    }

    #[test]
    fn the_server_is_not_started_or_stopped_by_a_command_and_no_shortcut_opens_a_board() {
        for name in ["start", "stop", "toggle"] {
            assert_usage_error(&[name]);
        }
    }

    #[test]
    fn start_note_is_a_command_of_its_own_that_ignores_its_arguments() {
        assert_eq!(
            parse_line(&["start-note"]).expect("a command"),
            Command::StartNote { _extra: vec![] }
        );
        assert_eq!(
            parse_line(&["start-note", "a", "--b", "--help"]).expect("a command"),
            Command::StartNote {
                _extra: extra(&["a", "--b", "--help"])
            }
        );
    }

    #[test]
    fn event_takes_a_name_and_a_command_and_ignores_the_rest_of_its_arguments() {
        assert_eq!(
            parse_line(&["event"]).expect("a command"),
            Command::Event {
                name: None,
                further_command: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            parse_line(&["event", "api", "a", "--b", "c"]).expect("a command"),
            Command::Event {
                name: Some("api".into()),
                further_command: Some("a".into()),
                _extra: vec!["--b".into(), "c".into()]
            }
        );
        for flag in ["--help", "-h", "--version", "-V"] {
            assert!(
                matches!(parse_line(&["event", flag]), Ok(Command::Event { .. })),
                "event {flag}"
            );
        }
    }

    #[test]
    fn a_missing_positional_is_none() {
        assert_eq!(
            client(&["item"]),
            ClientCommand::Item {
                session: SessionOption::default(),
                id: None,
                json: None,
                options: FieldOptions::default(),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["show"]),
            ClientCommand::Show {
                session: SessionOption::default()
            }
        );
        assert_eq!(
            client(&["done", "i"]),
            ClientCommand::Done {
                session: SessionOption::default(),
                id: some("i"),
                note: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["lifeline", "s"]),
            ClientCommand::Lifeline {
                sid: some("s"),
                pid: None,
                _extra: vec![]
            }
        );
    }

    #[test]
    fn initiative_keeps_every_argument_it_is_given() {
        assert_eq!(
            client(&["initiative", "--none"]),
            ClientCommand::Initiative {
                session: SessionOption::default(),
                directory: Some("--none".into()),
                extra: vec![]
            }
        );
        assert_eq!(
            client(&["initiative", "/work/plan", "--none", "x"]),
            ClientCommand::Initiative {
                session: SessionOption::default(),
                directory: Some("/work/plan".into()),
                extra: os_strings(&["--none", "x"])
            }
        );
    }

    #[test]
    fn an_empty_positional_is_kept_where_it_is_given() {
        assert_eq!(
            client(&["item", "", "{}"]),
            ClientCommand::Item {
                session: SessionOption::default(),
                id: some(""),
                json: some("{}"),
                options: FieldOptions::default(),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["done", "i", ""]),
            ClientCommand::Done {
                session: SessionOption::default(),
                id: some("i"),
                note: some(""),
                _extra: vec![]
            }
        );
    }

    #[test]
    fn an_empty_argument_is_a_missing_one() {
        assert_eq!(non_empty(None), None);
        assert_eq!(non_empty(some("")), None);
        assert_eq!(non_empty(some("s")), some("s"));
    }

    #[test]
    fn show_takes_no_argument_but_the_session() {
        const SID: &str = "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d";
        for line in [
            &["show", "s"][..],
            &["show", SID],
            &["show", ""],
            &["show", "--all"],
            &["show", SID, "more"],
            &["show", "more", "--session", "s"],
        ] {
            let message = launcher_error(&line[1..], "show");
            assert!(
                message.starts_with("show: unexpected argument"),
                "{line:?}: {message}"
            );
            assert!(
                message.ends_with("\nsee 'agent-board show --help'"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn a_positional_may_start_with_a_hyphen() {
        for value in ["-x", "--x", "-", "--version", "-1"] {
            assert_eq!(
                client(&["done", "i", value]),
                ClientCommand::Done {
                    session: SessionOption::default(),
                    id: some("i"),
                    note: some(value),
                    _extra: vec![]
                },
                "{value}"
            );
        }
        assert_eq!(
            client(&["item", "--id", "-j"]),
            ClientCommand::Item {
                session: SessionOption::default(),
                id: some("--id"),
                json: some("-j"),
                options: FieldOptions::default(),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["done", "-i", "--note"]),
            ClientCommand::Done {
                session: SessionOption::default(),
                id: some("-i"),
                note: some("--note"),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["lifeline", "-s", "-1"]),
            ClientCommand::Lifeline {
                sid: some("-s"),
                pid: some("-1"),
                _extra: vec![]
            }
        );
    }

    #[test]
    fn the_session_option_is_found_before_between_and_after_the_arguments() {
        let named = ["--session", "s"];
        for line in [
            &["item", "a", "-j"][..],
            &["show"],
            &["done", "a", "--note"],
            &["initiative", "--none"],
            &["deployment", "hub", "--none"],
            &["deployment", "hub", "--notes"],
            &["deployment", "add", "url", "--title", "--t"],
            &["deployment", "show", "row"],
            &["deployment", "state", "row", "queued", "--note", "-n"],
            &["deployment", "hold", "row", "--before", "-b"],
            &["deployment", "run", "row", "url", "queued", "--stage", "-s"],
            &["deployment", "note", "row", "--text"],
            &["deployment", "list", "--all"],
            &["deployment", "find", "url"],
        ] {
            let command_words = if line[0] == "deployment" { 2 } else { 1 };
            let with_option_at = |place: usize| {
                let (before, after) = line.split_at(place);
                client(&[before, &named, after].concat())
            };
            let expected = with_option_at(command_words);
            assert_ne!(expected, client(line), "{line:?}");

            for place in command_words..=line.len() {
                // Right after an option that takes a value, a word is that value.
                if ["--title", "--stage", "--before"].contains(&line[place - 1])
                    || (line[0] == "deployment" && line[place - 1] == "--note")
                {
                    continue;
                }
                assert_eq!(with_option_at(place), expected, "{line:?} at {place}");
            }
        }
    }

    #[test]
    fn the_session_option_is_refused_where_it_would_be_ignored() {
        for (line, name) in [
            (&["item", "a", "{}", "more", "--session", "s"][..], "item"),
            (&["done", "a", "did", "it", "--session=s"], "done"),
        ] {
            let message = launcher_error(&line[1..], name);
            assert!(
                message.contains("--session goes before the arguments that are ignored"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn item_takes_a_phase_before_between_and_after_its_arguments() {
        for line in [
            &["item", "--phase", "63", "a", "{}"][..],
            &["item", "a", "--phase=63", "{}"],
            &["item", "a", "{}", "--phase", "63"],
        ] {
            assert_eq!(
                client(line),
                ClientCommand::Item {
                    session: SessionOption::default(),
                    id: some("a"),
                    json: some("{}"),
                    options: FieldOptions {
                        phase: some("63"),
                        ..FieldOptions::default()
                    },
                    _extra: vec![]
                },
                "{line:?}"
            );
        }
    }

    #[test]
    fn the_phase_option_is_refused_where_it_would_be_ignored() {
        for line in [
            &["a", "{}", "more", "--phase", "63"][..],
            &["a", "{}", "more", "--phase=63"],
        ] {
            let message = launcher_error(line, "item");
            assert!(
                message.contains("--phase goes before the arguments that are ignored"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn item_takes_a_task_before_between_and_after_its_arguments() {
        for line in [
            &["item", "--task", "13", "--phase", "63", "a", "{}"][..],
            &["item", "--phase=63", "a", "--task=13", "{}"],
            &["item", "a", "{}", "--phase", "63", "--task", "13"],
        ] {
            assert_eq!(
                client(line),
                ClientCommand::Item {
                    session: SessionOption::default(),
                    id: some("a"),
                    json: some("{}"),
                    options: FieldOptions {
                        phase: some("63"),
                        task: some("13"),
                        ..FieldOptions::default()
                    },
                    _extra: vec![]
                },
                "{line:?}"
            );
        }
    }

    #[test]
    fn the_task_option_is_refused_where_it_would_be_ignored() {
        for line in [
            &["a", "{}", "more", "--task", "13"][..],
            &["a", "{}", "more", "--task=13"],
        ] {
            let message = launcher_error(line, "item");
            assert!(
                message.contains("--task goes before the arguments that are ignored"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn item_offers_a_pull_request_or_takes_the_offer_back() {
        for (option, deploy_ready) in [("--deploy-ready", true), ("--no-deploy-ready", false)] {
            for line in [&["item", option, "a"], &["item", "a", option]] {
                assert_eq!(
                    client(line),
                    ClientCommand::Item {
                        session: SessionOption::default(),
                        id: some("a"),
                        json: None,
                        options: FieldOptions {
                            deploy_ready,
                            no_deploy_ready: !deploy_ready,
                            ..FieldOptions::default()
                        },
                        _extra: vec![]
                    },
                    "{line:?}"
                );
            }
            let ignored = launcher_error(&["a", "{}", "more", option], "item");
            assert!(
                ignored.contains(&format!(
                    "{option} goes before the arguments that are ignored"
                )),
                "{ignored}"
            );
        }
        let both = launcher_error(&["a", "--deploy-ready", "--no-deploy-ready"], "item");
        assert!(both.contains("cannot be used with"), "{both}");
    }

    #[test]
    fn a_session_that_is_no_hub_any_more_does_not_say_what_it_reads() {
        let message = launcher_error(&["hub", "--notes", "--none"], "deployment");
        assert!(message.contains("cannot be used with"), "{message}");
    }

    #[test]
    fn help_is_a_value_to_the_lifeline() {
        for flag in ["--help", "-h", "--version", "-V"] {
            assert!(
                matches!(parse_line(&["lifeline", flag]), Ok(Command::Client(_))),
                "{flag}"
            );
        }
    }

    fn os_strings(values: &[&str]) -> Vec<OsString> {
        values.iter().map(OsString::from).collect()
    }

    /// The command a `launch` line is read as, with the options of the launcher that it gives.
    fn launch(words: &[&str]) -> Command {
        let mut line = vec!["launch"];
        line.extend_from_slice(words);
        let command = parse_line(&line).expect("a command");
        assert!(matches!(command, Command::Launch { .. }), "{line:?}");
        command
    }

    fn launching(host: bool, cage: bool, name: Option<&str>, args: &[&str]) -> Command {
        Command::Launch {
            host,
            cage,
            name: name.map(str::to_owned),
            cwd: None,
            no_terminal: false,
            record: None,
            resumed_start: None,
            args: os_strings(args),
        }
    }

    #[test]
    fn launch_without_options_runs_in_the_cage_with_no_arguments() {
        assert_eq!(launch(&[]), launching(false, false, None, &[]));
    }

    #[test]
    fn launch_takes_a_location_a_name_and_a_hidden_recording() {
        assert_eq!(launch(&["--host"]), launching(true, false, None, &[]));
        assert_eq!(launch(&["--cage"]), launching(false, true, None, &[]));
        assert_eq!(
            launch(&["--name", "work", "--host"]),
            launching(true, false, Some("work"), &[])
        );
        assert_eq!(
            launch(&["--name=work"]),
            launching(false, false, Some("work"), &[])
        );
        assert_eq!(
            launch(&["--record", "/tmp/rec", "--cage"]),
            Command::Launch {
                host: false,
                cage: true,
                name: None,
                cwd: None,
                no_terminal: false,
                record: Some(PathBuf::from("/tmp/rec")),
                resumed_start: None,
                args: vec![],
            }
        );
        assert_eq!(
            launch(&["--record=/tmp/rec"]),
            Command::Launch {
                host: false,
                cage: false,
                name: None,
                cwd: None,
                no_terminal: false,
                record: Some(PathBuf::from("/tmp/rec")),
                resumed_start: None,
                args: vec![],
            }
        );
    }

    #[test]
    fn launch_takes_a_working_directory() {
        let api = Some(PathBuf::from("/work/api"));
        for words in [&["--cwd", "/work/api"][..], &["--cwd=/work/api"]] {
            let Command::Launch { cwd, args, .. } = launch(words) else {
                unreachable!("a launch command");
            };

            assert_eq!((cwd, args), (api.clone(), vec![]), "{words:?}");
        }
        assert_eq!(
            launch(&["--cwd", "rel/dir with 'quotes'", "--name", "x", "-c"]),
            Command::Launch {
                host: false,
                cage: false,
                name: Some("x".to_owned()),
                cwd: Some(PathBuf::from("rel/dir with 'quotes'")),
                no_terminal: false,
                record: None,
                resumed_start: None,
                args: os_strings(&["-c"]),
            }
        );
    }

    #[test]
    fn launch_takes_the_id_of_a_resumed_start_which_is_no_word_for_the_program() {
        let line = ["--resumed-start", "5eed", "--", "--resume", "x"];
        let Command::Launch {
            resumed_start,
            args,
            ..
        } = launch(&line)
        else {
            unreachable!("a launch command");
        };

        assert_eq!(resumed_start.as_deref(), Some("5eed"));
        assert_eq!(args, os_strings(&["--resume", "x"]));
    }

    #[test]
    fn launch_without_a_terminal_goes_with_every_other_option() {
        let all = [
            "--no-terminal",
            "--host",
            "--name",
            "work",
            "--cwd",
            "/work/api",
            "--record",
            "/tmp/rec",
            "--resumed-start",
            "5eed",
            "--",
            "-c",
        ];
        assert_eq!(
            launch(&all),
            Command::Launch {
                host: true,
                cage: false,
                name: Some("work".to_owned()),
                cwd: Some(PathBuf::from("/work/api")),
                no_terminal: true,
                record: Some(PathBuf::from("/tmp/rec")),
                resumed_start: Some("5eed".to_owned()),
                args: os_strings(&["-c"]),
            }
        );
        assert!(matches!(
            launch(&["--cage", "--no-terminal"]),
            Command::Launch {
                cage: true,
                no_terminal: true,
                ..
            }
        ));
    }

    #[test]
    fn launch_leaves_no_terminal_behind_a_double_hyphen_or_a_word_to_the_program() {
        assert_eq!(
            launch(&["--", "--no-terminal"]),
            launching(false, false, None, &["--no-terminal"])
        );
        assert_eq!(
            launch(&["foo", "--no-terminal"]),
            launching(false, false, None, &["foo", "--no-terminal"])
        );
    }

    #[test]
    fn launch_refuses_the_host_and_the_cage_together() {
        assert_eq!(
            launcher_error(&["--host", "--cage"], "launch"),
            "launch: the argument '--host' cannot be used with '--cage'\n\
             Usage: agent-board launch [OPTIONS] [--] [ARGS]...\n\
             see 'agent-board launch --help'"
        );
        let message = launcher_error(&["--cage", "--name", "x", "--host"], "launch");
        assert!(
            message.starts_with("launch: the argument '--cage' cannot"),
            "{message}"
        );
    }

    #[test]
    fn launch_gives_the_first_word_that_is_not_an_option_and_all_after_it_to_the_program() {
        assert_eq!(
            launch(&["foo", "--host", "--name", "x", "-c", "--", "bar"]),
            launching(
                false,
                false,
                None,
                &["foo", "--host", "--name", "x", "-c", "--", "bar"]
            )
        );
        assert_eq!(
            launch(&["--host", "foo", "--name", "x"]),
            launching(true, false, None, &["foo", "--name", "x"])
        );
        assert_eq!(
            launch(&["--name", "x", "host", "cage"]),
            launching(false, false, Some("x"), &["host", "cage"])
        );
    }

    #[test]
    fn launch_gives_an_unknown_option_and_all_after_it_to_the_program() {
        assert_eq!(
            launch(&["--resume", "x"]),
            launching(false, false, None, &["--resume", "x"])
        );
        assert_eq!(
            launch(&["--host", "-c", "fix it"]),
            launching(true, false, None, &["-c", "fix it"])
        );
        assert_eq!(
            launch(&["--hots"]),
            launching(false, false, None, &["--hots"])
        );
        assert_eq!(
            launch(&["--name", "x", "--resume", "--cage", "--name=y"]),
            launching(false, false, Some("x"), &["--resume", "--cage", "--name=y"])
        );
        assert_eq!(
            launch(&["--model=opus", "--record", "r"]),
            launching(false, false, None, &["--model=opus", "--record", "r"])
        );
    }

    #[test]
    fn launch_gives_an_unknown_short_option_or_cluster_to_the_program() {
        for word in ["-c", "-cx", "-xc", "-hx", "-ch", "-x=y"] {
            assert_eq!(
                launch(&[word, "y"]),
                launching(false, false, None, &[word, "y"]),
                "{word}"
            );
            assert_eq!(
                launch(&["--host", word]),
                launching(true, false, None, &[word]),
                "{word}"
            );
        }
    }

    #[test]
    fn a_launch_option_that_is_misused_is_a_failure_of_launch() {
        for words in [
            &["--host=x"][..],
            &["--host", "--host"],
            &["--name"],
            &["--name", "a", "--name", "b"],
            &["--record"],
            &["--cwd"],
            &["--cwd", "a", "--cwd", "b"],
            &["--cwd=a", "--cwd=b"],
        ] {
            let message = launcher_error(words, "launch");
            assert!(message.starts_with("launch: "), "{words:?}: {message}");
        }
    }

    #[test]
    fn launch_knows_no_abbreviations() {
        for word in [
            "--hos", "--ho", "--ca", "--nam", "--rec", "--he", "--cw", "--cwdx",
        ] {
            assert_eq!(
                launch(&[word, "x"]),
                launching(false, false, None, &[word, "x"]),
                "{word}"
            );
        }
    }

    #[test]
    fn a_leading_double_hyphen_ends_the_options_of_launch_and_is_not_passed_on() {
        assert_eq!(launch(&["--"]), launching(false, false, None, &[]));
        assert_eq!(
            launch(&["--", "host"]),
            launching(false, false, None, &["host"])
        );
        assert_eq!(
            launch(&["--name", "x", "--", "--name", "y"]),
            launching(false, false, Some("x"), &["--name", "y"])
        );
        assert_eq!(
            launch(&["--host", "--", "--help"]),
            launching(true, false, None, &["--help"])
        );
        assert_eq!(
            launch(&["--", "--host", "--cage", "--cwd", "d", "-h"]),
            launching(
                false,
                false,
                None,
                &["--host", "--cage", "--cwd", "d", "-h"]
            )
        );
    }

    #[test]
    fn launch_keeps_a_later_double_hyphen_among_the_program_s_arguments() {
        assert_eq!(
            launch(&["foo", "--", "bar"]),
            launching(false, false, None, &["foo", "--", "bar"])
        );
        assert_eq!(
            launch(&["--", "foo", "--", "--"]),
            launching(false, false, None, &["foo", "--", "--"])
        );
        assert_eq!(
            launch(&["--", "--", "x"]),
            launching(false, false, None, &["--", "x"])
        );
    }

    #[test]
    fn attach_takes_a_session_name() {
        assert_eq!(
            parse_line(&["attach", "work"]).expect("a command"),
            Command::Attach {
                opening: None,
                name: "work".to_owned()
            }
        );
        assert_eq!(
            parse_line(&["attach", "--opening", "0badc0de", "work"]).expect("a command"),
            Command::Attach {
                opening: Some("0badc0de".to_owned()),
                name: "work".to_owned()
            }
        );
        assert_eq!(
            launcher_error(&[], "attach"),
            "attach: the following required arguments were not provided: <NAME>\n\
             Usage: agent-board attach <NAME>\n\
             see 'agent-board attach --help'"
        );
        assert_eq!(
            launcher_error(&["a", "b"], "attach"),
            "attach: unexpected argument 'b' found\n\
             Usage: agent-board attach <NAME>\n\
             see 'agent-board attach --help'"
        );
    }

    #[test]
    fn detach_takes_a_session_name() {
        assert_eq!(
            parse_line(&["detach", "work"]).expect("a command"),
            Command::Detach {
                name: "work".to_owned()
            }
        );
        assert_eq!(
            launcher_error(&[], "detach"),
            "detach: the following required arguments were not provided: <NAME>\n\
             Usage: agent-board detach <NAME>\n\
             see 'agent-board detach --help'"
        );
        assert!(
            launcher_error(&["a", "b"], "detach").starts_with("detach: unexpected argument 'b'")
        );
    }

    #[test]
    fn kill_takes_session_names_or_all() {
        assert_eq!(
            parse_line(&["kill", "api", "web"]).expect("a command"),
            Command::Kill {
                names: extra(&["api", "web"]),
                all: false,
                force: false
            }
        );
        assert_eq!(
            parse_line(&["kill", "--all"]).expect("a command"),
            Command::Kill {
                names: vec![],
                all: true,
                force: false
            }
        );
    }

    #[test]
    fn kill_takes_force_with_names_and_with_all() {
        assert_eq!(
            parse_line(&["kill", "--force", "api"]).expect("a command"),
            Command::Kill {
                names: extra(&["api"]),
                all: false,
                force: true
            }
        );
        assert_eq!(
            parse_line(&["kill", "--force", "--all"]).expect("a command"),
            Command::Kill {
                names: vec![],
                all: true,
                force: true
            }
        );
        assert!(launcher_error(&["--force"], "kill").contains("required arguments"));
    }

    #[test]
    fn the_commands_that_mark_a_session_host_are_launch_and_launch_shell() {
        assert!(matches!(
            parse_line(&[host::LAUNCH_COMMAND]).expect("a command"),
            Command::Launch { .. }
        ));
        assert!(matches!(
            parse_line(&[host::LAUNCH_SHELL_COMMAND, "--name", "sh", "--", "sh"])
                .expect("a command"),
            Command::LaunchShell { .. }
        ));
    }

    #[test]
    fn a_shell_is_launched_with_a_name_and_a_program_after_a_double_hyphen() {
        assert_eq!(
            parse_line(&[
                "launch-shell",
                "--name",
                "sh",
                "--cwd",
                "/work",
                "--",
                "fish",
                "-i",
                "--",
                "x"
            ])
            .expect("a command"),
            Command::LaunchShell {
                name: "sh".to_owned(),
                cwd: Some(PathBuf::from("/work")),
                program_and_args: os_strings(&["fish", "-i", "--", "x"]),
            }
        );
        assert!(parse_line(&["launch-shell", "--", "fish"]).is_err());
        assert!(parse_line(&["launch-shell", "--name", "sh"]).is_err());
        assert!(parse_line(&["launch-shell", "--name", "sh", "fish"]).is_err());
    }

    #[test]
    fn the_trampoline_can_be_told_to_leave_the_process_id_out() {
        assert_eq!(
            parse_line(&[
                pty::TRAMPOLINE_COMMAND,
                pty::WITHOUT_PROGRAM_PID_OPTION,
                "/dev/pts/3",
                "--",
                "prog",
                pty::WITHOUT_PROGRAM_PID_OPTION
            ])
            .expect("a command"),
            Command::PtyTrampoline {
                without_program_pid: true,
                slave: PathBuf::from("/dev/pts/3"),
                program_and_args: os_strings(&["prog", pty::WITHOUT_PROGRAM_PID_OPTION]),
            }
        );
    }

    #[test]
    fn kill_needs_names_or_all_and_not_both() {
        assert_eq!(
            launcher_error(&[], "kill"),
            "kill: the following required arguments were not provided: <NAME>...\n\
             Usage: agent-board kill [--force] <NAME>...\n       \
             agent-board kill [--force] --all\n\
             see 'agent-board kill --help'"
        );
        assert!(
            launcher_error(&["--all", "api"], "kill")
                .starts_with("kill: the argument '--all' cannot be used with '[NAME]...'")
        );
        assert!(
            launcher_error(&["api", "--all"], "kill")
                .starts_with("kill: the argument '[NAME]...' cannot be used with '--all'")
        );
    }

    #[test]
    fn cleanup_takes_an_age_and_two_switches() {
        let age = |text: &str| text.parse().expect("an age");
        assert_eq!(
            parse_line(&["cleanup"]).expect("a command"),
            Command::Cleanup {
                older_than: age("7d"),
                dry_run: false,
                yes: false
            }
        );
        assert_eq!(
            parse_line(&["cleanup", "--yes", "--older-than=36h", "--dry-run"]).expect("a command"),
            Command::Cleanup {
                older_than: age("36h"),
                dry_run: true,
                yes: true
            }
        );
    }

    #[test]
    fn list_takes_no_arguments() {
        assert_eq!(parse_line(&["list"]).expect("a command"), Command::List);
        assert_eq!(
            launcher_error(&["--bogus"], "list"),
            "list: unexpected argument '--bogus' found\n\
             Usage: agent-board list\n\
             see 'agent-board list --help'"
        );
        assert!(launcher_error(&["work"], "list").starts_with("list: unexpected argument 'work'"));
    }

    #[test]
    fn help_on_its_own_is_the_top_level_usage() {
        assert_eq!(help(&["--help"]), USAGE);
        assert_eq!(help(&["-h"]), USAGE);
    }

    #[test]
    fn help_after_a_board_command_is_still_its_argument() {
        assert_eq!(
            client(&["lifeline", "--help"]),
            ClientCommand::Lifeline {
                sid: some("--help"),
                pid: None,
                _extra: vec![]
            }
        );
    }

    #[test]
    fn a_command_with_help_shows_it_for_either_spelling() {
        for name in COMMANDS_WITH_HELP {
            let long = help(&[name, "--help"]);
            assert_eq!(help(&[name, "-h"]), long, "{name}");
            assert!(
                long.contains(&format!("Usage: agent-board {name}")),
                "{name}"
            );
            assert!(long.lines().all(|line| line.len() <= 80), "{name}");
        }
        assert!(help(&["launch", "--host", "--name", "x", "--help"]).starts_with("Start Claude"));
    }

    #[test]
    fn a_double_hyphen_hands_help_to_the_program() {
        assert_eq!(
            launch(&["--", "--help"]),
            launching(false, false, None, &["--help"])
        );
        assert_eq!(
            launch(&["--", "-h"]),
            launching(false, false, None, &["-h"])
        );
        assert_eq!(
            launch(&["foo", "--help"]),
            launching(false, false, None, &["foo", "--help"])
        );
    }

    #[test]
    fn the_help_of_launch_does_not_show_its_internal_options() {
        let text = help(&["launch", "--help"]);
        for option in ["record", "resumed"] {
            assert!(!text.contains(option), "{text}");
        }
    }

    #[test]
    fn an_error_belongs_to_the_launcher_command_named_first() {
        let words = |line: &[&str]| -> Vec<OsString> { os_strings(line) };
        for name in COMMANDS_WITH_HELP {
            assert_eq!(
                command_with_help(&words(&["agent-board", name])),
                Some(vec![name.to_owned()])
            );
            assert_eq!(
                command_with_help(&words(&["agent-board", name, "x", "--bogus"])),
                Some(vec![name.to_owned()])
            );
        }
        assert_eq!(
            command_with_help(&words(&[
                "agent-board",
                "deployment",
                "state",
                "row",
                "add"
            ])),
            Some(vec!["deployment".to_owned(), "state".to_owned()])
        );
        for line in [
            &["agent-board"][..],
            &["agent-board", ""],
            &["agent-board", "Launch"],
            &["agent-board", "launch2"],
            &["agent-board", "--launch"],
            &["agent-board", "serve", "launch"],
            &["agent-board", "-x", "launch"],
            &["agent-board", "--", "list"],
            &["agent-board", "pty-trampoline", "list"],
        ] {
            assert_eq!(command_with_help(&words(line)), None, "{line:?}");
        }
    }

    #[test]
    fn a_board_command_that_is_misused_prints_the_top_level_usage() {
        assert_usage_error(&["terminal-guard", "extra"]);
        assert_usage_error(&["nope", "launch"]);
    }

    #[test]
    fn only_the_internal_commands_and_options_are_hidden() {
        let cli = command();
        for name in ["launch", "list", "attach", "detach", "kill", "cleanup"] {
            let command = cli.find_subcommand(name).expect("a subcommand");
            assert!(!command.is_hide_set(), "{name}");
        }
        for name in ["launch-shell", "pty-trampoline", "terminal-guard"] {
            let command = cli.find_subcommand(name).expect("a subcommand");
            assert!(command.is_hide_set(), "{name}");
        }
        let launch = cli.find_subcommand("launch").expect("a subcommand");
        for option in launch.get_arguments() {
            assert_eq!(
                option.is_hide_set(),
                ["record", "resumed_start"].contains(&option.get_id().as_str()),
                "{}",
                option.get_id()
            );
        }
    }

    #[test]
    fn the_trampoline_keeps_a_double_hyphen_among_the_program_s_arguments() {
        assert_eq!(
            parse_line(&[
                "pty-trampoline",
                "/dev/pts/3",
                "--",
                "prog",
                "-x",
                "--",
                "y"
            ])
            .expect("a command"),
            Command::PtyTrampoline {
                without_program_pid: false,
                slave: PathBuf::from("/dev/pts/3"),
                program_and_args: os_strings(&["prog", "-x", "--", "y"]),
            }
        );
    }

    #[test]
    fn the_trampoline_needs_a_slave_and_a_program() {
        assert_usage_error(&["pty-trampoline"]);
        assert_usage_error(&["pty-trampoline", "/dev/pts/3"]);
        assert_usage_error(&["pty-trampoline", "/dev/pts/3", "--"]);
    }

    #[test]
    fn the_trampoline_runs_a_program_without_arguments() {
        assert_eq!(
            parse_line(&["pty-trampoline", "/dev/pts/3", "--", "prog"]).expect("a command"),
            Command::PtyTrampoline {
                without_program_pid: false,
                slave: PathBuf::from("/dev/pts/3"),
                program_and_args: os_strings(&["prog"]),
            }
        );
    }

    #[test]
    fn the_terminal_guard_takes_no_arguments() {
        assert_eq!(
            parse_line(&["terminal-guard"]).expect("a command"),
            Command::TerminalGuard
        );
        assert_usage_error(&["terminal-guard", "extra"]);
    }

    #[test]
    fn a_failure_has_exit_status_1_unless_told_otherwise() {
        let failure = Failure::new("broken");
        assert_eq!((failure.message(), failure.code()), (Some("broken"), 1));
        assert_eq!(failure.to_string(), "broken");

        let failure = Failure::with_code("late", 3);
        assert_eq!((failure.message(), failure.code()), (Some("late"), 3));
    }

    #[test]
    fn a_silent_failure_has_nothing_to_print() {
        let failure = Failure::silent(2);
        assert_eq!((failure.message(), failure.code()), (None, 2));
        assert_eq!(failure.to_string(), "");
    }
}
