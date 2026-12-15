//! The `session-board` executable.

use std::env;
use std::error::Error;
use std::process::ExitCode;

use board_cli::install::{self, InstallContext};
use board_cli::serve;
use board_core::config::parse_port;
use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(about = "The session board")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the board server in the foreground
    Serve,
    /// Make the home directory use this checkout (run on the host)
    Install,
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Serve => match serve::run() {
            Ok(()) => ExitCode::SUCCESS,
            // The last line the server writes, which `session-board` shows when it did not start.
            Err(error) => {
                eprintln!("board-server: {error}");
                ExitCode::FAILURE
            }
        },
        Command::Install => match run_install() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run_install() -> Result<(), Box<dyn Error>> {
    let in_cage = env::var_os("AGENT_CAGE").is_some_and(|value| !value.is_empty());
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(Into::into);
    let port = parse_port(env::var("SESSION_BOARD_PORT").ok())?;
    let ctx = InstallContext::for_binary(&env::current_exe()?, home, port, in_cage)?;
    install::run_reporting(&ctx, |action| println!("{action}"))?;
    Ok(())
}
