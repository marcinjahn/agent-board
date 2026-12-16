//! The `session-board` executable.

use std::env;
use std::process::ExitCode;

use board_cli::commands::{self, ClientCommand, Command, Failure};
use board_cli::context::Context;
use board_cli::install::{self, InstallContext};
use board_core::config::Endpoint;

fn main() -> ExitCode {
    let command = match commands::parse(env::args_os()) {
        Ok(command) => command,
        Err(failure) => return report(&failure),
    };
    match command {
        Command::Serve { .. } => match commands::serve::ensure_not_running() {
            Ok(()) => commands::serve::run(),
            Err(failure) => report(&failure),
        },
        Command::Install => match run_install() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Command::Client(command) => run_client(command),
    }
}

fn run_client(command: ClientCommand) -> ExitCode {
    let ctx = match Context::from_env() {
        Ok(ctx) => ctx,
        Err(error) => return report(&Failure::new(error.to_string())),
    };
    commands::run(&ctx, command).unwrap_or_else(|failure| report(&failure))
}

/// Prints what `failure` says, if it says anything, and returns its exit status.
fn report(failure: &Failure) -> ExitCode {
    if let Some(message) = failure.message() {
        eprintln!("session-board: {message}");
    }
    ExitCode::from(failure.code())
}

fn run_install() -> anyhow::Result<()> {
    let in_cage = env::var_os("AGENT_CAGE").is_some_and(|value| !value.is_empty());
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(Into::into);
    let config_home = env::var_os("XDG_CONFIG_HOME").map(Into::into);
    let endpoint = Endpoint::from_lookup(|name| env::var(name).ok(), home.as_deref())?;
    let ctx =
        InstallContext::for_binary(&env::current_exe()?, home, endpoint, config_home, in_cage)?;
    install::run_reporting(&ctx, |action| println!("{action}"))?;
    Ok(())
}
