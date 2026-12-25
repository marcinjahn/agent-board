//! What `launch` gives the program besides what the user gave it: the hook set, and what it tells
//! the session host about it.

use std::env;
use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use board_core::config::{ConfigError, Endpoint, PORT, STATE};
use board_session_host::host::{PrepareProgram, ProgramSetup};
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::{SessionName, SocketDirectory};

use crate::claude_settings::{UnusableSettings, UserArguments};
use crate::env_file;
use crate::hook_set::{self, HookCommand, HookPlace, HookSet};
use crate::pr_commands::{self, PrCommands};

/// Why a session cannot be given the hook set, and what to change.
#[derive(Debug, thiserror::Error)]
pub(super) enum NoHookSet {
    #[error("{0}; correct what --settings is given, or leave it out")]
    Settings(#[from] UnusableSettings),
    #[error(
        "a cage's hooks cannot be told where the board is: {0}; correct {PORT}, {STATE} or HOME"
    )]
    Endpoint(#[from] ConfigError),
}

/// Prepares the program of `location`, given `args` by the user, for a session in `directory` whose
/// control socket is in `sockets` and whose hooks call the launcher `session_board`.
///
/// # Errors
///
/// Fails when the program cannot be given the hook set. Everything that can go wrong is found
/// here, while standard error is still an ordinary terminal and nothing is started.
pub(super) fn prepare(
    location: SessionLocation,
    args: &[OsString],
    directory: &Path,
    sockets: &SocketDirectory,
    session_board: PathBuf,
) -> Result<PrepareProgram, NoHookSet> {
    let home = env::var_os("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let arguments = UserArguments::read(location, args, directory, hook_set::hooked_events())?;
    let cage = match location {
        SessionLocation::Host => None,
        SessionLocation::Cage => {
            let endpoint = Endpoint::from_lookup(|name| env::var(name).ok(), home.as_deref())?;
            Some((endpoint, sockets.clone()))
        }
    };
    let hooked = Hooked {
        // Read last, so that a launch that fails says only why.
        pr_commands: further_pr_commands(home.as_deref()),
        arguments,
        session_board,
        cage,
    };
    Ok(Box::new(move |name| hooked.setup(name)))
}

/// The further pull request commands of the board's environment file. Without them the session
/// lacks only their reports, so a setting that cannot be used is left out, and a line says why.
fn further_pr_commands(home: Option<&Path>) -> PrCommands {
    env_file_of(home)
        .as_deref()
        .map_or(Ok(PrCommands::default()), pr_commands::read_setting)
        .unwrap_or_else(|reason| {
            let _ = writeln!(
                io::stderr(),
                "launch: no further pull request commands for this session: {reason}"
            );
            PrCommands::default()
        })
}

/// A program with its hook set, complete but for the session's name.
struct Hooked {
    pr_commands: PrCommands,
    arguments: UserArguments,
    session_board: PathBuf,
    /// Where the hooks of a cage find the board; `None` on the host.
    cage: Option<(Endpoint, SocketDirectory)>,
}

impl Hooked {
    fn setup(self, name: &SessionName) -> ProgramSetup {
        let place = match &self.cage {
            None => HookPlace::Host,
            Some((endpoint, sockets)) => HookPlace::Cage { endpoint, sockets },
        };
        let command = HookCommand::new(&self.session_board, name, place);
        let hooks = HookSet::new(&command, &self.pr_commands);
        ProgramSetup {
            takes_deliveries: hooks.takes_deliveries(),
            args: self.arguments.with_hook_set(&hooks),
        }
    }
}

/// The board's environment file. Without a home directory there is no such file, unless
/// `XDG_CONFIG_HOME` places it.
fn env_file_of(home: Option<&Path>) -> Option<PathBuf> {
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    env_file::config_home(xdg_config_home, home)
        .map(|config_home| env_file::path(&config_home, home))
}
