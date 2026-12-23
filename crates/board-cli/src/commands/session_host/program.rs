//! What `launch` gives the program besides what the user gave it: the hook set and the capability
//! names, and what it tells the session host about them.

use std::env;
use std::ffi::OsString;
use std::fmt::Display;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use board_core::config::{ConfigError, Endpoint};
use board_session_host::host::{PrepareProgram, ProgramSetup};
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::{SessionName, SocketDirectory};

use crate::checkout::Checkout;
use crate::claude_settings::{UnusableSettings, UserArguments};
use crate::env_file;
use crate::hook_set::{self, HookCommand, HookPlace, HookSet, HookSetting, HookSettingError};
use crate::pr_commands::{self, PrCommands};

/// Prepares the program of `location`, given `args` by the user, for a session in `directory` whose
/// control socket is in `sockets`.
///
/// Everything that can go wrong is found here, while standard error is still an ordinary terminal:
/// the program is then given `args` as they are, and a line says why.
pub(super) fn prepare(
    location: SessionLocation,
    args: Vec<OsString>,
    directory: &Path,
    sockets: &SocketDirectory,
) -> PrepareProgram {
    let hooked = Hooked::read(location, &args, directory, sockets).unwrap_or_else(|reason| {
        report_left_out("hook set", &reason);
        None
    });
    Box::new(move |name| {
        hooked
            .and_then(|hooked| hooked.setup(name))
            .unwrap_or(ProgramSetup {
                args,
                capabilities: Vec::new(),
                takes_deliveries: false,
            })
    })
}

/// Says on standard error what the session is not given although the user's settings ask for it.
fn report_left_out(what: &str, reason: &dyn Display) {
    let _ = writeln!(io::stderr(), "launch: no {what} for this session: {reason}");
}

/// Why a session gets no hook set although the setting does not say so.
#[derive(Debug, thiserror::Error)]
enum NoHookSet {
    #[error(transparent)]
    Setting(#[from] HookSettingError),
    #[error(transparent)]
    Settings(#[from] UnusableSettings),
    #[error(transparent)]
    Endpoint(#[from] ConfigError),
    #[error("cannot find the session-board executable: {0}")]
    Executable(io::Error),
}

/// A program that is given a hook set, complete but for the session's name.
struct Hooked {
    setting: HookSetting,
    pr_commands: PrCommands,
    arguments: UserArguments,
    session_board: PathBuf,
    /// Where the hooks of a cage find the board; `None` on the host.
    cage: Option<(Endpoint, SocketDirectory)>,
}

impl Hooked {
    /// `None` when the setting gives no hook set.
    fn read(
        location: SessionLocation,
        args: &[OsString],
        directory: &Path,
        sockets: &SocketDirectory,
    ) -> Result<Option<Self>, NoHookSet> {
        let home = env::var_os("HOME")
            .filter(|home| !home.is_empty())
            .map(PathBuf::from);
        let env_file = env_file_of(home.as_deref());
        let setting = env_file
            .as_deref()
            .map_or(Ok(HookSetting::default()), hook_set::read_setting)?;
        if setting == HookSetting::None {
            return Ok(None);
        }
        let arguments = UserArguments::read(location, args, directory, setting.events())?;
        let cage = match location {
            SessionLocation::Host => None,
            SessionLocation::Cage => {
                let endpoint = Endpoint::from_lookup(|name| env::var(name).ok(), home.as_deref())?;
                Some((endpoint, sockets.clone()))
            }
        };
        let session_board = Checkout::from_current_exe()
            .map_err(NoHookSet::Executable)?
            .session_board();
        // Read last, so that a session without a hook set is told only that.
        let pr_commands = env_file
            .as_deref()
            .map_or(Ok(PrCommands::default()), pr_commands::read_setting)
            .unwrap_or_else(|reason| {
                report_left_out("further pull request commands", &reason);
                PrCommands::default()
            });
        Ok(Some(Self {
            setting,
            pr_commands,
            arguments,
            session_board,
            cage,
        }))
    }

    fn setup(self, name: &SessionName) -> Option<ProgramSetup> {
        let place = match &self.cage {
            None => HookPlace::Host,
            Some((endpoint, sockets)) => HookPlace::Cage { endpoint, sockets },
        };
        let command = HookCommand::new(&self.session_board, name, place);
        let hooks = HookSet::new(self.setting, &command, &self.pr_commands)?;
        Some(ProgramSetup {
            args: self.arguments.with_hook_set(&hooks),
            capabilities: hooks
                .capability_names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            takes_deliveries: hooks.takes_deliveries(),
        })
    }
}

/// The board's environment file. Without a home directory there is no such file, unless
/// `XDG_CONFIG_HOME` places it.
fn env_file_of(home: Option<&Path>) -> Option<PathBuf> {
    let xdg_config_home = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from);
    env_file::config_home(xdg_config_home, home).map(|config_home| env_file::path(&config_home))
}
