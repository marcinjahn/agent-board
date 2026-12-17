//! The subcommands of `session-board`.
//!
//! The arguments are read the way the shell launcher read them: every positional is optional and
//! may start with a hyphen, a missing one is the same as an empty one, and what is left over is
//! ignored.

pub mod done;
pub mod ended;
pub mod item;
pub mod lifeline;
pub mod relink;
pub mod serve;
pub mod session;
pub mod session_host;
pub mod show;
pub mod start;
pub mod stats;
pub mod stop;
pub mod toggle;
pub mod watch;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use crate::context::Context;

const USAGE: &str = "usage: session-board session <sid> [json] | item <sid> <id> [json] | show <sid> | done <sid> <id> [note] | watch <sid> | stats [sid] | start | stop | serve | toggle | relink | ended";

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

/// The command line. Help and version flags are not options of the launcher, so they are
/// arguments like any other, and end up as a usage error where they are not a positional.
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
    /// Run a program as a controllable session, and be its session host
    Launch {
        /// Run `claude` on the host
        #[arg(long, conflicts_with = "cage")]
        host: bool,
        /// Run `claude-cage`, which is the default
        #[arg(long)]
        cage: bool,
        /// The session's name
        #[arg(long)]
        name: Option<String>,
        /// The directory to start the program in
        #[arg(long)]
        cwd: Option<PathBuf>,
        #[arg(long, hide = true)]
        record: Option<PathBuf>,
        /// What the program is given verbatim: it starts at the first word that is not an option
        /// of the launcher, and a `--` before it is not part of it
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<OsString>,
    },
    /// List the running controllable sessions
    List,
    /// Join a controllable session as its desktop viewer
    Attach { name: String },
    /// Make a session let go of its desktop viewers
    Detach { name: String },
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
    #[command(flatten)]
    Client(ClientCommand),
}

/// The commands that work on a board server through its endpoint, given by a [`Context`].
///
/// Every positional is optional and takes hyphen values, and each variant ends in a hidden
/// catch-all that takes the arguments the command does not use.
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
    /// Add an item to a session's board, or change fields of the item
    Item {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
        #[arg(allow_hyphen_values = true)]
        json: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Print a session's board
    Show {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
    },
    /// Mark an action on a session's board as done
    Done {
        #[arg(allow_hyphen_values = true)]
        sid: Option<String>,
        #[arg(allow_hyphen_values = true)]
        id: Option<String>,
        #[arg(allow_hyphen_values = true)]
        note: Option<String>,
        #[arg(hide = true, allow_hyphen_values = true)]
        _extra: Vec<String>,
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

/// Reads the command line, whose first element is the program's name.
///
/// # Errors
///
/// Any line that is not a known subcommand with its arguments fails with the usage message.
pub fn parse<I, T>(args: I) -> Result<Command, Failure>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    Cli::try_parse_from(args)
        .map(|cli| cli.command)
        .map_err(|_| Failure::new(USAGE))
}

/// Runs `command`, which returns the exit status of the process when it did not fail.
///
/// # Errors
///
/// Returns the [`Failure`] of the command.
pub fn run(ctx: &Context, command: ClientCommand) -> Result<ExitCode, Failure> {
    match command {
        ClientCommand::Session { sid, json, .. } => {
            session::run(ctx, non_empty(sid), non_empty(json))
        }
        ClientCommand::Item { sid, id, json, .. } => {
            item::run(ctx, non_empty(sid), non_empty(id), non_empty(json))
        }
        ClientCommand::Show { sid, .. } => show::run(ctx, non_empty(sid)),
        ClientCommand::Done { sid, id, note, .. } => {
            done::run(ctx, non_empty(sid), non_empty(id), non_empty(note))
        }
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
    use super::*;

    fn parse_line(words: &[&str]) -> Result<Command, Failure> {
        parse(std::iter::once("session-board").chain(words.iter().copied()))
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

    #[test]
    fn the_usage_line_is_the_one_of_the_shell_launcher() {
        assert_eq!(
            USAGE,
            "usage: session-board session <sid> [json] | item <sid> <id> [json] | show <sid> | done <sid> <id> [note] | watch <sid> | stats [sid] | start | stop | serve | toggle | relink | ended"
        );
    }

    #[test]
    fn a_missing_unknown_or_help_subcommand_is_a_usage_error() {
        for words in [
            &[][..],
            &["nope"],
            &[""],
            &["--help"],
            &["-h"],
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
            client(&["item", "s"]),
            ClientCommand::Item {
                sid: some("s"),
                id: None,
                json: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["show"]),
            ClientCommand::Show {
                sid: None,
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["done", "s", "i"]),
            ClientCommand::Done {
                sid: some("s"),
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
    fn an_empty_positional_is_kept_where_it_is_given() {
        assert_eq!(
            client(&["item", "", "", "{}"]),
            ClientCommand::Item {
                sid: some(""),
                id: some(""),
                json: some("{}"),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["done", "s", "i", ""]),
            ClientCommand::Done {
                sid: some("s"),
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
        assert_eq!(
            client(&["show", "s", "t"]),
            ClientCommand::Show {
                sid: some("s"),
                _extra: extra(&["t"])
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
    fn a_positional_may_start_with_a_hyphen() {
        for value in ["-x", "--x", "-", "--help", "-h", "--version", "-1"] {
            assert_eq!(
                client(&["show", value]),
                ClientCommand::Show {
                    sid: some(value),
                    _extra: vec![]
                },
                "{value}"
            );
        }
        assert_eq!(
            client(&["item", "-s", "--id", "-j"]),
            ClientCommand::Item {
                sid: some("-s"),
                id: some("--id"),
                json: some("-j"),
                _extra: vec![]
            }
        );
        assert_eq!(
            client(&["done", "-s", "-i", "--note"]),
            ClientCommand::Done {
                sid: some("-s"),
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
    fn help_is_a_value_to_every_subcommand() {
        for name in [
            "session", "item", "show", "done", "watch", "stats", "start", "stop", "toggle",
            "relink", "ended", "lifeline",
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
        assert_usage_error(&["launch", "--host", "--cage"]);
        assert_usage_error(&["launch", "--cage", "--name", "x", "--host"]);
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
        for word in ["-c", "-cx", "-xc", "-hx", "-ch", "-hh", "-x=y"] {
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
    fn a_launch_option_that_is_misused_is_a_usage_error() {
        assert_usage_error(&["launch", "--host=x"]);
        assert_usage_error(&["launch", "--host", "--host"]);
        assert_usage_error(&["launch", "--name"]);
        assert_usage_error(&["launch", "--name", "a", "--name", "b"]);
        assert_usage_error(&["launch", "--record"]);
        assert_usage_error(&["launch", "--cwd"]);
        assert_usage_error(&["launch", "--cwd", "a", "--cwd", "b"]);
        assert_usage_error(&["launch", "--cwd=a", "--cwd=b"]);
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
        assert_usage_error(&["attach"]);
        assert_usage_error(&["attach", "a", "b"]);
    }

    #[test]
    fn detach_takes_a_session_name() {
        assert_eq!(
            parse_line(&["detach", "work"]).expect("a command"),
            Command::Detach {
                name: "work".to_owned()
            }
        );
        assert_usage_error(&["detach"]);
        assert_usage_error(&["detach", "a", "b"]);
    }

    #[test]
    fn list_takes_no_arguments() {
        assert_eq!(parse_line(&["list"]).expect("a command"), Command::List);
        assert_usage_error(&["list", "work"]);
    }

    #[test]
    fn only_the_internal_commands_and_options_are_hidden() {
        use clap::CommandFactory;

        let cli = Cli::command();
        for name in ["launch", "list", "attach", "detach"] {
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
