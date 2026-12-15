//! The `session-board` executable.

use clap::Parser;

#[derive(Debug, Parser)]
#[command(about = "The session board")]
struct Cli {}

#[expect(
    clippy::unnecessary_wraps,
    reason = "the binary edge reports errors through anyhow; subcommands will make this fallible"
)]
fn main() -> anyhow::Result<()> {
    Cli::parse();
    Ok(())
}
