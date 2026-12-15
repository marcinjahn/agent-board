//! The `session-board` executable.

use std::process::ExitCode;

use board_cli::serve;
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
    }
}
