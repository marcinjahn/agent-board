//! The `agent-board` executable.

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use board_cli::cage;
use board_cli::commands::callers;
use board_cli::commands::cleanup;
use board_cli::commands::current_session::ENVIRONMENT_ID;
use board_cli::commands::devices;
use board_cli::commands::event::Stamp;
use board_cli::commands::noctalia;
use board_cli::commands::pair;
use board_cli::commands::push;
use board_cli::commands::usage;
use board_cli::commands::waiting;
use board_cli::commands::{self, ClientCommand, Command, Failure, Parsed, session_host};
use board_cli::context::Context;
use board_cli::install::{self, InstallContext};
use board_core::config::Endpoint;
use board_session_host::protocol::SessionLocation;
use board_session_host::pty::ProgramPid;
use board_session_host::socket_dir::SocketDirectory;

fn main() -> ExitCode {
    // Before anything else: a session event is stamped with, and timed from, this moment.
    let started = Stamp::now();
    let command = match commands::parse(env::args_os()) {
        Ok(Parsed::Run(command)) => command,
        Ok(Parsed::Help(text)) => return print_help(&text),
        Err(failure) => return report(&failure),
    };
    match command {
        Command::Serve { .. } => match commands::serve::ensure_not_running() {
            Ok(()) => commands::serve::run(),
            Err(failure) => report(&failure),
        },
        Command::Install => run_install(),
        Command::Launch {
            host,
            name,
            cwd,
            no_terminal,
            record,
            resumed_start,
            args,
            ..
        } => {
            let location = if host {
                SessionLocation::Host
            } else {
                SessionLocation::Cage
            };
            finish(session_host::run_launch(
                name.as_deref(),
                session_host::LaunchArguments {
                    cwd,
                    without_terminal: no_terminal,
                    record,
                    resumed_start,
                    location,
                    args,
                },
            ))
        }
        Command::LaunchShell {
            name,
            cwd,
            program_and_args,
        } => finish(session_host::run_launch_shell(
            &name,
            cwd.as_deref(),
            program_and_args,
        )),
        Command::List => finish(session_host::run_list()),
        Command::Attach { opening, name } => {
            finish(session_host::run_attach(&name, opening.as_deref()))
        }
        Command::Detach { name } => finish(session_host::run_detach(&name)),
        Command::Kill { names, all, force } => finish(session_host::run_kill(&names, all, force)),
        Command::Cleanup {
            older_than,
            dry_run,
            yes,
        } => finish(cleanup::run(cleanup::Arguments {
            older_than,
            dry_run,
            yes,
        })),
        Command::Push { verb } => finish(push::run(verb)),
        Command::Pair { name } => finish(pair::run(name.as_deref())),
        Command::Devices { verb } => finish(devices::run(verb)),
        Command::Usage => finish(usage::run()),
        Command::Callers => finish(callers::run()),
        Command::Waiting { json } => finish(waiting::run(json)),
        Command::Noctalia { verb } => finish(noctalia::run(verb)),
        Command::PtyTrampoline {
            without_program_pid,
            slave,
            program_and_args,
        } => {
            let program_pid = if without_program_pid {
                ProgramPid::Withheld
            } else {
                ProgramPid::Given
            };
            finish(session_host::run_pty_trampoline(
                &slave,
                program_and_args,
                program_pid,
            ))
        }
        Command::TerminalGuard => session_host::run_terminal_guard(),
        Command::StartNote { .. } => commands::start_note::run(),
        Command::Event {
            name,
            further_command,
            ..
        } => commands::event::run(name.as_deref(), further_command.as_deref(), started),
        Command::Client(command) => run_client(command),
    }
}

/// Prints help on standard output, which may be a pipe that is closed already: that does not
/// make asking for help fail.
fn print_help(text: &str) -> ExitCode {
    let _ = writeln!(io::stdout(), "{text}");
    ExitCode::SUCCESS
}

fn run_client(command: ClientCommand) -> ExitCode {
    let ctx = match Context::from_env() {
        Ok(ctx) => ctx,
        Err(error) => return report(&Failure::new(error.to_string())),
    };
    let session = env::var(ENVIRONMENT_ID).ok();
    finish(commands::run(&ctx, session.as_deref(), command))
}

/// The exit status of a command that ended with `result`, after reporting its failure.
fn finish(result: Result<ExitCode, Failure>) -> ExitCode {
    result.unwrap_or_else(|failure| report(&failure))
}

/// Prints what `failure` says, if it says anything, and returns its exit status.
///
/// Standard error may be a terminal that hung up, so a write that fails is ignored instead of
/// panicking.
fn report(failure: &Failure) -> ExitCode {
    if let Some(message) = failure.message() {
        let _ = writeln!(io::stderr(), "agent-board: {message}");
    }
    ExitCode::from(failure.code())
}

fn run_install() -> ExitCode {
    match install() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn install() -> anyhow::Result<()> {
    let in_cage = cage::in_this_cage();
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let config_home = env::var_os("XDG_CONFIG_HOME").map(Into::into);
    let endpoint = Endpoint::from_lookup(|name| env::var(name).ok(), home.as_deref())?;
    let socket_dir = SocketDirectory::from_lookup(|name| env::var_os(name), home.as_deref()).ok();
    let ctx = InstallContext::for_binary(
        &env::current_exe()?,
        home,
        endpoint,
        config_home,
        socket_dir,
        in_cage,
    )?;
    install::run_reporting(&ctx, |action| println!("{action}"))?;
    println!("{}", install::GOING_BACK);
    Ok(())
}
