//! The subcommands of `session-board`.
//!
//! The arguments are read the way the shell launcher read them: every positional is optional and
//! may start with a hyphen, a missing one is the same as an empty one, and what is left over is
//! ignored. `deployment` and `show` are strict about their arguments. The commands on the board of
//! the current session take the option `--session` besides.

pub mod cleanup;
pub mod current_session;
pub mod deployment;
pub mod done;
pub mod ended;
pub mod event;
pub mod finished;
mod help;
pub mod initiative;
pub mod instruction;
pub mod item;
pub mod lifeline;
mod older_form;
pub mod register;
pub mod relink;
pub mod serve;
pub mod session;
pub mod session_host;
pub mod show;
pub mod start;
pub mod start_note;
pub mod stats;
pub mod stop;
pub mod toggle;
pub mod watch;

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
const COMMANDS_WITH_HELP: [&str; 12] = [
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
    name = "session-board",
    disable_help_flag = true,
    disable_help_subcommand = true,
    disable_version_flag = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// What `session-board` is asked to do.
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
        #[arg(long, hide = true)]
        record: Option<PathBuf>,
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
    /// Make a pseudo-terminal the terminal of a program and run it, for the session host
    #[command(hide = true)]
    PtyTrampoline {
        slave: PathBuf,
        /// The program, then what it is given verbatim, after a `--`
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        program_and_args: Vec<OsString>,
    },
    /// Put the launching terminal back in order if the session host is killed, for the session
    /// host
    #[command(hide = true)]
    TerminalGuard,
    /// `SessionStart` hook: links a session started by `session-board launch` to its tab
    Register {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// `SessionStart` hook: tells the session how to use the board
    Instruction {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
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
    /// Create a session's board, or change fields of the session
    Session {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(allow_hyphen_values = true)]
        json: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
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
        #[arg(
            hide = true,
            value_name = "IGNORED",
            allow_hyphen_values = true,
            value_parser = ignored_argument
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
    /// Block until the user hands something back or requests a deployment
    Watch {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Summarise how fast the user's input reached the sessions
    Stats {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Start the board server unless it runs
    Start {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Stop the board server
    Stop {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Open or close the board of the session in view
    Toggle {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// `SessionStart` hook: tie a resumed session's board to its new terminal
    Relink {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// `SessionEnd` hook: take the session off the board's tabs
    Ended {
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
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
    let args = older_form::with_session_option(args.into_iter().map(Into::into).collect());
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
        "{name}: {reason}\n{usage}\nsee 'session-board {name} --help'"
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
        ClientCommand::Session { sid, json, .. } => {
            session::run(ctx, non_empty(sid), non_empty(json))
        }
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
            session, id, json, ..
        } => item::run(
            ctx,
            &session.resolve(environment)?,
            non_empty(id),
            non_empty(json),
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
        ClientCommand::Watch { sid, .. } => watch::run(ctx, non_empty(sid)),
        ClientCommand::Stats { sid, .. } => stats::run(ctx, non_empty(sid)),
        ClientCommand::Start { .. } => start::run(ctx),
        ClientCommand::Stop { .. } => stop::run(ctx),
        ClientCommand::Toggle { .. } => toggle::run(ctx),
        ClientCommand::Relink { .. } => relink::run(ctx),
        ClientCommand::Ended { .. } => ended::run(ctx),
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
    use board_session_host::host;

    use super::*;

    fn parse_line_or_help(words: &[&str]) -> Result<Parsed, Failure> {
        parse(std::iter::once("session-board").chain(words.iter().copied()))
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
            "usage: session-board <command> [arguments]

Sessions you can leave and rejoin:
  launch [--host | --cage] [--name <NAME>] [--cwd <DIR>] [--] [ARGS]...
  list
  attach <NAME>
  detach <NAME>
  kill [--force] <NAME>... | --all

Tidying up:
  cleanup [--older-than <AGE>] [--dry-run] [--yes]
See 'session-board <command> --help' for any of these six, and for item,
show, done, finished, initiative and deployment below.

The board:
  item <id> [json]        show                      done <id> [note]
  finished [<one line>]
      say that the session's work is complete, until its next turn
  initiative <dir> | --none
      show the phases and tasks of the initiative in this directory on the
      session's tab
  deployment <verb> ...
      the rows of a deploy hub: hub, add, state, run, note, list
  --session <SID>, with any of these six:
      another session than the one this runs in
  session <sid> [json]    watch <sid>               stats [sid]
  start  stop  serve  toggle  relink  ended  register  instruction  event
  start-note"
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
    fn register_is_a_command_of_its_own_that_ignores_its_arguments() {
        assert_eq!(
            parse_line(&["register"]).expect("a command"),
            Command::Register { _extra: vec![] }
        );
        assert_eq!(
            parse_line(&["register", "a", "--b", "-c"]).expect("a command"),
            Command::Register {
                _extra: extra(&["a", "--b", "-c"])
            }
        );
        for flag in ["--help", "-h", "--version", "-V"] {
            assert!(
                matches!(
                    parse_line(&["register", flag]),
                    Ok(Command::Register { .. })
                ),
                "register {flag}"
            );
        }
    }

    #[test]
    fn instruction_is_a_command_of_its_own_that_ignores_its_arguments() {
        assert_eq!(
            parse_line(&["instruction"]).expect("a command"),
            Command::Instruction { _extra: vec![] }
        );
        assert_eq!(
            parse_line(&["instruction", "a", "--b", "-c"]).expect("a command"),
            Command::Instruction {
                _extra: extra(&["a", "--b", "-c"])
            }
        );
        for flag in ["--help", "-h", "--version", "-V"] {
            assert!(
                matches!(
                    parse_line(&["instruction", flag]),
                    Ok(Command::Instruction { .. })
                ),
                "instruction {flag}"
            );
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
            client(&["session"]),
            ClientCommand::Session {
                sid: None,
                json: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["item"]),
            ClientCommand::Item {
                session: SessionOption::default(),
                id: None,
                json: None,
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
            client(&["watch"]),
            ClientCommand::Watch {
                sid: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["stats"]),
            ClientCommand::Stats {
                sid: None,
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
    fn arguments_beyond_the_command_s_own_are_ignored() {
        assert_eq!(
            client(&["session", "s", "{}", "more", "-x"]),
            ClientCommand::Session {
                sid: some("s"),
                json: some("{}"),
                _extra: extra(&["more", "-x"])
            }
        );
        let rest = || extra(&["a", "--b", "-c"]);
        for (name, expected) in [
            ("start", ClientCommand::Start { _extra: rest() }),
            ("stop", ClientCommand::Stop { _extra: rest() }),
            ("toggle", ClientCommand::Toggle { _extra: rest() }),
            ("relink", ClientCommand::Relink { _extra: rest() }),
            ("ended", ClientCommand::Ended { _extra: rest() }),
        ] {
            assert_eq!(client(&[name, "a", "--b", "-c"]), expected, "{name}");
        }
    }

    #[test]
    fn show_takes_no_argument_but_the_session() {
        const SID: &str = "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d";
        for line in [
            &["show", "s"][..],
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
                message.ends_with("\nsee 'session-board show --help'"),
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
            &["deployment", "add", "url", "--title", "--t"],
            &["deployment", "state", "row", "queued", "--note", "-n"],
            &["deployment", "run", "row", "url", "queued", "--stage", "-s"],
            &["deployment", "note", "row", "--text"],
            &["deployment", "list", "--all"],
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
                if ["--title", "--stage"].contains(&line[place - 1])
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
            (
                &[
                    "done",
                    "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d",
                    "a",
                    "did",
                    "it",
                    "--session=s",
                ],
                "done",
            ),
        ] {
            let message = launcher_error(&line[1..], name);
            assert!(
                message.contains("--session goes before the arguments that are ignored"),
                "{line:?}: {message}"
            );
        }
    }

    #[test]
    fn a_line_with_the_older_id_and_the_option_is_a_usage_error() {
        const SID: &str = "3f1c2a9e-7b4d-4e2a-9c61-5d8f0a1b2c3d";
        for (line, name) in [
            (&["item", SID, "a", "--session", "s"][..], "item"),
            (&["show", SID, "--session", SID], "show"),
            (&["done", SID, "--session=s", "a"], "done"),
            (
                &["initiative", SID, "--session", "s", "/plan"],
                "initiative",
            ),
            (
                &["deployment", "hub", SID, "--session", "s"],
                "deployment hub",
            ),
            (
                &["deployment", "add", SID, "u", "--session", "s"],
                "deployment add",
            ),
            (
                &["deployment", "state", SID, "--session", "s", "r", "queued"],
                "deployment state",
            ),
            (
                &[
                    "deployment",
                    "run",
                    SID,
                    "r",
                    "u",
                    "queued",
                    "--session",
                    "s",
                ],
                "deployment run",
            ),
            (
                &["deployment", "note", SID, "r", "text", "--session", "s"],
                "deployment note",
            ),
            (
                &["deployment", "list", SID, "--session", "s"],
                "deployment list",
            ),
        ] {
            let failure = parse_line(line).expect_err("not a command line");
            let message = failure.message().expect("a message");
            let start =
                format!("{name}: the argument '--session <SID>' cannot be used multiple times\n");
            assert!(message.starts_with(&start), "{line:?}: {message}");
            let end = format!("\nsee 'session-board {name} --help'");
            assert!(message.ends_with(&end), "{line:?}: {message}");
        }
    }

    #[test]
    fn help_is_a_value_to_every_subcommand() {
        for name in [
            "session", "watch", "stats", "start", "stop", "toggle", "relink", "ended", "lifeline",
        ] {
            for flag in ["--help", "-h", "--version", "-V"] {
                assert!(
                    matches!(parse_line(&[name, flag]), Ok(Command::Client(_))),
                    "{name} {flag}"
                );
            }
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
            record: None,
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
                record: Some(PathBuf::from("/tmp/rec")),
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
                record: Some(PathBuf::from("/tmp/rec")),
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
                record: None,
                args: os_strings(&["-c"]),
            }
        );
    }

    #[test]
    fn launch_refuses_the_host_and_the_cage_together() {
        assert_eq!(
            launcher_error(&["--host", "--cage"], "launch"),
            "launch: the argument '--host' cannot be used with '--cage'\n\
             Usage: session-board launch [OPTIONS] [--] [ARGS]...\n\
             see 'session-board launch --help'"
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
                name: "work".to_owned()
            }
        );
        assert_eq!(
            launcher_error(&[], "attach"),
            "attach: the following required arguments were not provided: <NAME>\n\
             Usage: session-board attach <NAME>\n\
             see 'session-board attach --help'"
        );
        assert_eq!(
            launcher_error(&["a", "b"], "attach"),
            "attach: unexpected argument 'b' found\n\
             Usage: session-board attach <NAME>\n\
             see 'session-board attach --help'"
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
             Usage: session-board detach <NAME>\n\
             see 'session-board detach --help'"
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
    fn the_command_that_marks_a_session_host_is_launch() {
        assert!(matches!(
            parse_line(&[host::LAUNCH_COMMAND]).expect("a command"),
            Command::Launch { .. }
        ));
    }

    #[test]
    fn kill_needs_names_or_all_and_not_both() {
        assert_eq!(
            launcher_error(&[], "kill"),
            "kill: the following required arguments were not provided: <NAME>...\n\
             Usage: session-board kill [--force] <NAME>...\n       \
             session-board kill [--force] --all\n\
             see 'session-board kill --help'"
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
             Usage: session-board list\n\
             see 'session-board list --help'"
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
            client(&["session", "--help"]),
            ClientCommand::Session {
                sid: some("--help"),
                json: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["watch", "-h"]),
            ClientCommand::Watch {
                sid: some("-h"),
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
                long.contains(&format!("Usage: session-board {name}")),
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
    fn the_help_of_launch_does_not_show_the_recording() {
        let text = help(&["launch", "--help"]);
        assert!(!text.contains("record"), "{text}");
    }

    #[test]
    fn an_error_belongs_to_the_launcher_command_named_first() {
        let words = |line: &[&str]| -> Vec<OsString> { os_strings(line) };
        for name in COMMANDS_WITH_HELP {
            assert_eq!(
                command_with_help(&words(&["session-board", name])),
                Some(vec![name.to_owned()])
            );
            assert_eq!(
                command_with_help(&words(&["session-board", name, "x", "--bogus"])),
                Some(vec![name.to_owned()])
            );
        }
        assert_eq!(
            command_with_help(&words(&[
                "session-board",
                "deployment",
                "state",
                "row",
                "add"
            ])),
            Some(vec!["deployment".to_owned(), "state".to_owned()])
        );
        for line in [
            &["session-board"][..],
            &["session-board", ""],
            &["session-board", "Launch"],
            &["session-board", "launch2"],
            &["session-board", "--launch"],
            &["session-board", "session", "launch"],
            &["session-board", "-x", "launch"],
            &["session-board", "--", "list"],
            &["session-board", "pty-trampoline", "list"],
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
        for name in ["pty-trampoline", "terminal-guard"] {
            let command = cli.find_subcommand(name).expect("a subcommand");
            assert!(command.is_hide_set(), "{name}");
        }
        let launch = cli.find_subcommand("launch").expect("a subcommand");
        for option in launch.get_arguments() {
            assert_eq!(
                option.is_hide_set(),
                option.get_id() == "record",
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
