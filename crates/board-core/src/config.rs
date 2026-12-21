//! The server configuration, read from `SESSION_BOARD_*` environment variables.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::listen::ListenAddresses;
use crate::local_name::LocalName;

/// The variable that names the state directory.
pub const STATE: &str = "SESSION_BOARD_STATE";
/// The variable that names the server port.
pub const PORT: &str = "SESSION_BOARD_PORT";
/// The variable that overrides `XDG_RUNTIME_DIR` as the directory holding the control-socket
/// directory.
pub const RUNTIME_DIR_VARIABLE: &str = "SESSION_BOARD_RUNTIME_DIR";
pub const XDG_RUNTIME_DIR_VARIABLE: &str = "XDG_RUNTIME_DIR";
/// The name of the control-socket directory inside the runtime directory.
pub const CONTROL_SOCKETS_SUBDIRECTORY: &str = "session-board";
/// Claude Code's projects directory, where the server finds the transcripts it reads titles from.
pub const PROJECTS_DIR: &str = "SESSION_BOARD_PROJECTS_DIR";
/// The variable that holds the directories programs are looked up in.
const SEARCH_PATH: &str = "PATH";
const DEPLOY_OWNERS: &str = "SESSION_BOARD_DEPLOY_OWNERS";
const REDELIVER_AFTER_SECONDS: &str = "SESSION_BOARD_REDELIVER_AFTER_SECONDS";
const UNWATCHED_AFTER_SECONDS: &str = "SESSION_BOARD_UNWATCHED_AFTER_SECONDS";
const REMIND_AFTER_SECONDS: &str = "SESSION_BOARD_REMIND_AFTER_SECONDS";
const LISTEN_ADDRESSES: &str = "SESSION_BOARD_LISTEN_ADDRESSES";
const HOST_NAMES: &str = "SESSION_BOARD_HOST_NAMES";
const ALLOW_PUBLIC_ADDRESSES: &str = "SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES";
const TERMINAL: &str = "SESSION_BOARD_TERMINAL";
const WINDOW_MANAGER: &str = "SESSION_BOARD_WINDOW_MANAGER";
const SESSION_OUTPUT: &str = "SESSION_BOARD_SESSION_OUTPUT";
const CAGE_WORK_ROOTS: &str = "SESSION_BOARD_CAGE_WORK_ROOTS";

const DEFAULT_PORT: u16 = 7433;
const DEFAULT_DEPLOY_OWNERS: &str = "acmegroup";
const DEFAULT_REDELIVER_AFTER: Duration = Duration::from_secs(300);
const DEFAULT_UNWATCHED_AFTER: Duration = Duration::from_secs(60);
const DEFAULT_REMIND_AFTER: Duration = Duration::from_secs(180);
const DEFAULT_TERMINAL: &str = "alacritty -e";
/// The directories under the home directory where a cage runs a session without mounting its
/// directory; the cage's own list.
const DEFAULT_CAGE_WORK_ROOTS: [&str; 4] = ["code", "code-private", "triage-issues", "tmp"];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{variable} must be a port number, got {value:?}")]
    InvalidPort {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must be a non-negative number of seconds, got {value:?}")]
    InvalidSeconds {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must list IP addresses, got {value:?}")]
    InvalidListenAddress {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must list host names, got {value:?}")]
    InvalidHostName {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must be 1, true or yes to switch it on, or 0, false or no, got {value:?}")]
    InvalidSwitch {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must be umbriel or plain, got {value:?}")]
    InvalidWindowManager {
        variable: &'static str,
        value: String,
    },
    #[error("{variable} must list absolute directories, got {value:?}")]
    InvalidWorkRoot {
        variable: &'static str,
        value: String,
    },
    #[error(
        "the home directory is unknown, so the default state or projects directory cannot be placed"
    )]
    UnknownHome,
}

/// Where the board server is and keeps its state: the part of the configuration that the
/// server and the commands talking to it share. An empty variable counts as unset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    /// Directory holding boards, lifelines, the event log and the server lock.
    pub state_dir: PathBuf,
    pub port: u16,
}

impl Endpoint {
    /// Reads the endpoint from the process environment and the user's home directory.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when the port does not parse, or when the state directory is not
    /// set and the home directory is unknown.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(
            |name| std::env::var(name).ok(),
            std::env::home_dir().as_deref(),
        )
    }

    /// Reads the endpoint through `lookup`, which returns the value of a variable if it is set.
    /// `home`, if known, places the default state directory; it is not needed when the state
    /// directory is set.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when the port does not parse, or when the state directory is not
    /// set and `home` is unknown.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let lookup = |name: &str| lookup(name).filter(|value| !value.is_empty());

        let state_dir = match lookup(STATE) {
            Some(state_dir) => PathBuf::from(state_dir),
            None => home
                .ok_or(ConfigError::UnknownHome)?
                .join(".claude")
                .join("session-board"),
        };
        Ok(Self {
            state_dir,
            port: parse_port(lookup(PORT))?,
        })
    }
}

/// How the server behaves, as set by the `SESSION_BOARD_*` variables. An empty variable counts as
/// unset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Directory holding boards, lifelines, the event log and the server lock.
    pub state_dir: PathBuf,
    pub port: u16,
    /// Claude Code's projects directory, holding one directory per project with the transcripts
    /// of its sessions.
    pub projects_dir: PathBuf,
    /// GitHub owners whose pull requests a deploy request is accepted for, lowercased.
    pub deploy_owners: BTreeSet<String>,
    /// How long a session has to confirm an input before it is delivered again.
    pub redeliver_after: Duration,
    /// How long a session may be without a watcher before it is shown as not watching.
    pub unwatched_after: Duration,
    /// How long a hand-back may wait for a watcher before it is announced; `None` turns the
    /// announcements off.
    pub remind_after: Option<Duration>,
    /// The addresses to listen on besides loopback, and the host names to answer to.
    pub listen: ListenAddresses,
    /// The control-socket directory, where the board server finds the session hosts; `None` when
    /// there is no runtime directory, and then no session is controllable.
    pub control_sockets: Option<PathBuf>,
    /// The server's own `PATH`, where `podman` is looked up for the forced stage of ending a cage
    /// session; `None` when it is not set.
    pub search_path: Option<OsString>,
    /// How sessions are started from the page.
    pub start: StartSettings,
}

/// How a window manager integration places the window of a session started from the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowManager {
    /// The window opens on a new last workspace, through umbriel.
    Umbriel,
    /// The window opens wherever the desktop puts it.
    Plain,
}

impl WindowManager {
    /// The name the setting and the page use for this integration.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Umbriel => "umbriel",
            Self::Plain => "plain",
        }
    }
}

/// The settings for starting sessions from the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSettings {
    /// The terminal command: a command line to which the launcher's words are appended, each
    /// quoted for the shell.
    pub terminal: String,
    /// The window-manager integration; `None` leaves the choice to the desktop's environment.
    pub window_manager: Option<WindowManager>,
    /// The output the session's window opens on, by its connector name (`DP-3`) or its identity
    /// (umbriel's `config_name`), either without regard to case; `None`, or a name that matches no
    /// connected and enabled output, means the output that has focus.
    pub session_output: Option<String>,
    /// The directories where a cage runs a session without mounting its directory.
    pub cage_work_roots: Vec<PathBuf>,
    /// The home directory, if known.
    pub home: Option<PathBuf>,
}

impl StartSettings {
    /// The settings when nothing is set. `home` places the default work roots.
    #[must_use]
    pub fn defaults(home: Option<&Path>) -> Self {
        Self {
            terminal: DEFAULT_TERMINAL.to_owned(),
            window_manager: None,
            session_output: None,
            cage_work_roots: home.map_or_else(Vec::new, |home| {
                DEFAULT_CAGE_WORK_ROOTS
                    .iter()
                    .map(|root| home.join(root))
                    .collect()
            }),
            home: home.map(Path::to_owned),
        }
    }

    fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let trimmed = |name| {
            lookup(name)
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        };
        let defaults = Self::defaults(home);
        Ok(Self {
            terminal: trimmed(TERMINAL).unwrap_or(defaults.terminal),
            window_manager: lookup(WINDOW_MANAGER)
                .map(parse_window_manager)
                .transpose()?,
            session_output: trimmed(SESSION_OUTPUT),
            cage_work_roots: match trimmed(CAGE_WORK_ROOTS) {
                Some(value) => parse_work_roots(&value, home)?,
                None => defaults.cage_work_roots,
            },
            home: defaults.home,
        })
    }
}

impl Config {
    /// Reads the configuration from the process environment and the user's home directory, and
    /// the local name of this machine from its host name. A machine renamed later is picked up
    /// at the next start.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a variable does not parse, or when the state or projects
    /// directory is not set and the home directory is unknown.
    pub fn from_env() -> Result<Self, ConfigError> {
        let config = Self::from_lookup(
            |name| std::env::var(name).ok(),
            std::env::home_dir().as_deref(),
        )?;
        Ok(Self {
            listen: config.listen.with_local_name(LocalName::of_this_machine()),
            ..config
        })
    }

    /// Reads the configuration through `lookup`, which returns the value of a variable if it is
    /// set. `home`, if known, places the default state and projects directories; it is not
    /// needed when both are set. The machine is not read, so the configuration has no local name.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a variable does not parse, or when the state or projects
    /// directory is not set and `home` is unknown.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let Endpoint { state_dir, port } = Endpoint::from_lookup(&lookup, home)?;
        let lookup = |name: &str| lookup(name).filter(|value| !value.is_empty());

        let projects_dir = match lookup(PROJECTS_DIR) {
            Some(projects_dir) => PathBuf::from(projects_dir),
            None => home
                .ok_or(ConfigError::UnknownHome)?
                .join(".claude")
                .join("projects"),
        };
        let deploy_owners = lookup(DEPLOY_OWNERS)
            .as_deref()
            .unwrap_or(DEFAULT_DEPLOY_OWNERS)
            .split(',')
            .map(|owner| owner.trim().to_lowercase())
            .filter(|owner| !owner.is_empty())
            .collect();
        let seconds = |variable, default| {
            lookup(variable).map_or(Ok(default), |value| parse_seconds(variable, value))
        };
        let remind_after = seconds(REMIND_AFTER_SECONDS, DEFAULT_REMIND_AFTER)?;
        let allow_public_addresses = lookup(ALLOW_PUBLIC_ADDRESSES).map_or(Ok(false), |value| {
            parse_switch(ALLOW_PUBLIC_ADDRESSES, value)
        })?;

        Ok(Self {
            state_dir,
            port,
            projects_dir,
            deploy_owners,
            redeliver_after: seconds(REDELIVER_AFTER_SECONDS, DEFAULT_REDELIVER_AFTER)?,
            unwatched_after: seconds(UNWATCHED_AFTER_SECONDS, DEFAULT_UNWATCHED_AFTER)?,
            remind_after: Some(remind_after).filter(|after| !after.is_zero()),
            listen: ListenAddresses::new(
                parse_listen_addresses(&lookup(LISTEN_ADDRESSES).unwrap_or_default())?,
                parse_host_names(&lookup(HOST_NAMES).unwrap_or_default())?,
            )
            .allow_public_addresses(allow_public_addresses),
            search_path: lookup(SEARCH_PATH).map(OsString::from),
            control_sockets: control_socket_directory(lookup),
            start: StartSettings::from_lookup(lookup, home)?,
        })
    }
}

/// The directory of the control sockets of the running controllable sessions:
/// `<runtime>/session-board`, where `<runtime>` is `SESSION_BOARD_RUNTIME_DIR` or else
/// `XDG_RUNTIME_DIR`. `lookup` returns the value of a variable if it is set, and an empty value
/// counts as unset. `None` when neither variable is set.
pub fn control_socket_directory<T: Into<OsString>>(
    lookup: impl Fn(&str) -> Option<T>,
) -> Option<PathBuf> {
    let lookup = |name: &str| {
        lookup(name)
            .map(Into::into)
            .filter(|value: &OsString| !value.is_empty())
    };
    let runtime = lookup(RUNTIME_DIR_VARIABLE).or_else(|| lookup(XDG_RUNTIME_DIR_VARIABLE))?;
    Some(PathBuf::from(runtime).join(CONTROL_SOCKETS_SUBDIRECTORY))
}

/// Reads the server port from the value of `SESSION_BOARD_PORT`, which is the default when it is
/// unset or empty.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidPort`] when the value is not a port number.
pub fn parse_port(value: Option<String>) -> Result<u16, ConfigError> {
    value
        .filter(|value| !value.is_empty())
        .map_or(Ok(DEFAULT_PORT), |value| {
            value.trim().parse().map_err(|_| ConfigError::InvalidPort {
                variable: PORT,
                value,
            })
        })
}

fn parse_seconds(variable: &'static str, value: String) -> Result<Duration, ConfigError> {
    value
        .trim()
        .parse()
        .ok()
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .ok_or(ConfigError::InvalidSeconds { variable, value })
}

/// Reads an on/off variable: `1`, `true` and `yes` switch it on, `0`, `false`, `no` and an empty
/// value keep it off, in any case and with surrounding whitespace.
fn parse_switch(variable: &'static str, value: String) -> Result<bool, ConfigError> {
    let word = value.trim();
    if ["1", "true", "yes"]
        .iter()
        .any(|on| word.eq_ignore_ascii_case(on))
    {
        Ok(true)
    } else if word.is_empty()
        || ["0", "false", "no"]
            .iter()
            .any(|off| word.eq_ignore_ascii_case(off))
    {
        Ok(false)
    } else {
        Err(ConfigError::InvalidSwitch { variable, value })
    }
}

/// Splits a list on commas and whitespace, skipping empty entries.
fn entries(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|entry| !entry.is_empty())
}

fn parse_window_manager(value: String) -> Result<WindowManager, ConfigError> {
    match value.as_str() {
        "umbriel" => Ok(WindowManager::Umbriel),
        "plain" => Ok(WindowManager::Plain),
        _ => Err(ConfigError::InvalidWindowManager {
            variable: WINDOW_MANAGER,
            value,
        }),
    }
}

/// `text` as a path, with a leading `~` or `~/` standing for the home directory. `None` when it
/// names the home directory and that is unknown, or names another user's (`~user`).
#[must_use]
pub fn expand_home(text: &str, home: Option<&Path>) -> Option<PathBuf> {
    match text.strip_prefix('~') {
        Some("") => home.map(Path::to_owned),
        Some(rest) => rest
            .strip_prefix('/')
            .and_then(|rest| home.map(|home| home.join(rest))),
        None => Some(PathBuf::from(text)),
    }
}

/// Reads the cage's work roots, expanding `~` and `~/...` with the home directory. Every root
/// must come out absolute.
fn parse_work_roots(value: &str, home: Option<&Path>) -> Result<Vec<PathBuf>, ConfigError> {
    entries(value)
        .map(|entry| {
            expand_home(entry, home)
                .filter(|root| root.is_absolute())
                .ok_or_else(|| ConfigError::InvalidWorkRoot {
                    variable: CAGE_WORK_ROOTS,
                    value: entry.to_owned(),
                })
        })
        .collect()
}

/// Reads the listen addresses, without duplicates and without `127.0.0.1`, which is always bound.
fn parse_listen_addresses(value: &str) -> Result<Vec<IpAddr>, ConfigError> {
    let mut addresses = Vec::new();
    for entry in entries(value) {
        let address: IpAddr = entry
            .parse()
            .map_err(|_| ConfigError::InvalidListenAddress {
                variable: LISTEN_ADDRESSES,
                value: entry.to_owned(),
            })?;
        if address != IpAddr::V4(Ipv4Addr::LOCALHOST) && !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

/// Reads the host names, lowercased and without duplicates.
fn parse_host_names(value: &str) -> Result<Vec<String>, ConfigError> {
    let mut names = Vec::new();
    for entry in entries(value) {
        let name = entry.to_lowercase();
        if !name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '.'))
        {
            return Err(ConfigError::InvalidHostName {
                variable: HOST_NAMES,
                value: entry.to_owned(),
            });
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn load(variables: &[(&str, &str)]) -> Result<Config, ConfigError> {
        let variables: HashMap<String, String> = variables
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        Config::from_lookup(
            |name| variables.get(name).cloned(),
            Some(Path::new("/home/tester")),
        )
    }

    fn owners(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn defaults_apply_when_nothing_is_set() {
        let config = load(&[]).expect("defaults are valid");
        assert_eq!(
            config,
            Config {
                state_dir: PathBuf::from("/home/tester/.claude/session-board"),
                port: 7433,
                projects_dir: PathBuf::from("/home/tester/.claude/projects"),
                deploy_owners: owners(&["acmegroup"]),
                redeliver_after: Duration::from_secs(300),
                unwatched_after: Duration::from_secs(60),
                remind_after: Some(Duration::from_secs(180)),
                listen: ListenAddresses::default(),
                control_sockets: None,
                search_path: None,
                start: StartSettings::defaults(Some(Path::new("/home/tester"))),
            }
        );
    }

    #[test]
    fn the_search_path_is_the_servers_own_path() {
        let config = load(&[("PATH", "/usr/bin:/bin")]).expect("valid");
        assert_eq!(config.search_path, Some(OsString::from("/usr/bin:/bin")));
    }

    #[test]
    fn an_empty_path_counts_as_unset() {
        let config = load(&[("PATH", "")]).expect("valid");
        assert_eq!(config.search_path, None);
    }

    #[test]
    fn the_board_runtime_variable_wins_over_the_xdg_runtime_directory() {
        let directory = control_socket_directory(|name| match name {
            RUNTIME_DIR_VARIABLE => Some("/tmp/board"),
            XDG_RUNTIME_DIR_VARIABLE => Some("/run/user/1000"),
            _ => None,
        });

        assert_eq!(directory, Some(PathBuf::from("/tmp/board/session-board")));
    }

    #[test]
    fn the_xdg_runtime_directory_alone_places_the_control_sockets() {
        let directory = control_socket_directory(|name| {
            (name == XDG_RUNTIME_DIR_VARIABLE).then_some("/run/user/1000")
        });

        assert_eq!(
            directory,
            Some(PathBuf::from("/run/user/1000/session-board"))
        );
    }

    #[test]
    fn an_empty_runtime_variable_counts_as_unset_for_the_control_sockets() {
        let falls_back = control_socket_directory(|name| match name {
            RUNTIME_DIR_VARIABLE => Some(""),
            XDG_RUNTIME_DIR_VARIABLE => Some("/run/user/1000"),
            _ => None,
        });
        let both_empty = control_socket_directory(|_| Some(""));

        assert_eq!(
            falls_back,
            Some(PathBuf::from("/run/user/1000/session-board"))
        );
        assert_eq!(both_empty, None);
    }

    #[test]
    fn no_runtime_directory_means_no_control_sockets() {
        assert_eq!(control_socket_directory(|_| None::<OsString>), None);
    }

    #[test]
    fn the_configuration_places_the_control_sockets() {
        let config = load(&[(RUNTIME_DIR_VARIABLE, "/tmp/board")]).expect("valid");
        assert_eq!(
            config.control_sockets,
            Some(PathBuf::from("/tmp/board/session-board"))
        );

        let config = load(&[(XDG_RUNTIME_DIR_VARIABLE, "/run/user/1000")]).expect("valid");
        assert_eq!(
            config.control_sockets,
            Some(PathBuf::from("/run/user/1000/session-board"))
        );
    }

    #[test]
    fn empty_variables_count_as_unset() {
        let config = load(&[
            (STATE, ""),
            (PORT, ""),
            (PROJECTS_DIR, ""),
            (DEPLOY_OWNERS, ""),
            (REDELIVER_AFTER_SECONDS, ""),
            (UNWATCHED_AFTER_SECONDS, ""),
            (REMIND_AFTER_SECONDS, ""),
            (LISTEN_ADDRESSES, ""),
            (HOST_NAMES, ""),
            (ALLOW_PUBLIC_ADDRESSES, ""),
            (TERMINAL, ""),
            (WINDOW_MANAGER, ""),
            (SESSION_OUTPUT, ""),
            (CAGE_WORK_ROOTS, ""),
        ])
        .expect("empty values fall back to the defaults");
        assert_eq!(config, load(&[]).expect("defaults are valid"));
    }

    #[test]
    fn the_home_directory_is_needed_only_for_the_default_directories() {
        let config = Config::from_lookup(
            |name| match name {
                STATE => Some("/srv/board".to_owned()),
                PROJECTS_DIR => Some("/srv/projects".to_owned()),
                _ => None,
            },
            None,
        )
        .expect("set directories need no home");
        assert_eq!(config.state_dir, PathBuf::from("/srv/board"));
        assert_eq!(config.projects_dir, PathBuf::from("/srv/projects"));

        for state in [None, Some("")] {
            let error = Config::from_lookup(
                |name| match name {
                    STATE => state.map(str::to_owned),
                    PROJECTS_DIR => Some("/srv/projects".to_owned()),
                    _ => None,
                },
                None,
            )
            .expect_err("the default state directory needs a home");
            assert!(matches!(error, ConfigError::UnknownHome), "{error}");
        }
        for projects in [None, Some("")] {
            let error = Config::from_lookup(
                |name| match name {
                    STATE => Some("/srv/board".to_owned()),
                    PROJECTS_DIR => projects.map(str::to_owned),
                    _ => None,
                },
                None,
            )
            .expect_err("the default projects directory needs a home");
            assert!(matches!(error, ConfigError::UnknownHome), "{error}");
        }
    }

    #[test]
    fn the_projects_directory_defaults_under_the_home_directory() {
        let config = load(&[]).expect("defaults are valid");
        assert_eq!(
            config.projects_dir,
            PathBuf::from("/home/tester/.claude/projects")
        );
    }

    #[test]
    fn a_set_projects_directory_wins_over_the_default() {
        let config = load(&[(PROJECTS_DIR, "/srv/projects")]).expect("valid");
        assert_eq!(config.projects_dir, PathBuf::from("/srv/projects"));
    }

    #[test]
    fn set_variables_override_the_defaults() {
        let config = load(&[
            (STATE, "/srv/board"),
            (PORT, "8080"),
            (DEPLOY_OWNERS, "acme"),
            (REDELIVER_AFTER_SECONDS, "12.5"),
            (UNWATCHED_AFTER_SECONDS, "0"),
            (REMIND_AFTER_SECONDS, "30"),
        ])
        .expect("valid values");
        assert_eq!(config.state_dir, PathBuf::from("/srv/board"));
        assert_eq!(config.port, 8080);
        assert_eq!(config.deploy_owners, owners(&["acme"]));
        assert_eq!(config.redeliver_after, Duration::from_millis(12_500));
        assert_eq!(config.unwatched_after, Duration::ZERO);
        assert_eq!(config.remind_after, Some(Duration::from_secs(30)));
    }

    #[test]
    fn deploy_owners_are_trimmed_lowercased_and_stripped_of_empty_entries() {
        let config = load(&[(DEPLOY_OWNERS, " AcmeGroup, ,Acme ,,")]).expect("valid");
        assert_eq!(config.deploy_owners, owners(&["acme", "acmegroup"]));
    }

    #[test]
    fn zero_disables_reminders() {
        for zero in ["0", "0.0"] {
            let config = load(&[(REMIND_AFTER_SECONDS, zero)]).expect("valid");
            assert_eq!(config.remind_after, None);
        }
    }

    fn endpoint(variables: &[(&str, &str)]) -> Result<Endpoint, ConfigError> {
        let variables: HashMap<String, String> = variables
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        Endpoint::from_lookup(
            |name| variables.get(name).cloned(),
            Some(Path::new("/home/tester")),
        )
    }

    #[test]
    fn the_endpoint_defaults_to_the_home_directory_and_port_7433() {
        assert_eq!(
            endpoint(&[]).expect("defaults are valid"),
            Endpoint {
                state_dir: PathBuf::from("/home/tester/.claude/session-board"),
                port: 7433,
            }
        );
    }

    #[test]
    fn the_endpoint_reads_the_state_directory_and_the_port() {
        assert_eq!(
            endpoint(&[(STATE, "/srv/board"), (PORT, " 8080 ")]).expect("valid values"),
            Endpoint {
                state_dir: PathBuf::from("/srv/board"),
                port: 8080,
            }
        );
    }

    #[test]
    fn an_empty_endpoint_variable_counts_as_unset() {
        assert_eq!(
            endpoint(&[(STATE, ""), (PORT, "")]).expect("empty values fall back"),
            endpoint(&[]).expect("defaults are valid")
        );
    }

    #[test]
    fn the_endpoint_ignores_the_server_only_variables() {
        let endpoint = endpoint(&[
            (DEPLOY_OWNERS, ","),
            (REDELIVER_AFTER_SECONDS, "soon"),
            (UNWATCHED_AFTER_SECONDS, "-1"),
            (REMIND_AFTER_SECONDS, "nan"),
            (LISTEN_ADDRESSES, "board.lan"),
            (HOST_NAMES, "not a host name!"),
            (ALLOW_PUBLIC_ADDRESSES, "maybe"),
        ]);
        assert_eq!(
            endpoint.expect("valid"),
            self::endpoint(&[]).expect("valid")
        );
    }

    #[test]
    fn the_endpoint_needs_the_home_directory_only_for_the_default_state_directory() {
        let set = Endpoint::from_lookup(
            |name| (name == STATE).then(|| "/srv/board".to_owned()),
            None,
        )
        .expect("a set state directory needs no home");
        assert_eq!(set.state_dir, PathBuf::from("/srv/board"));

        let error = Endpoint::from_lookup(|_| None, None).expect_err("a home is needed");
        assert!(matches!(error, ConfigError::UnknownHome), "{error}");
    }

    #[test]
    fn a_bad_endpoint_port_is_a_configuration_error() {
        let error = endpoint(&[(PORT, "http")]).expect_err("not a port");
        assert_eq!(
            error.to_string(),
            "SESSION_BOARD_PORT must be a port number, got \"http\""
        );
    }

    #[test]
    fn a_bad_port_is_a_configuration_error() {
        for bad in ["http", "-1", "70000", "74.33"] {
            let error = load(&[(PORT, bad)]).expect_err("not a port");
            assert!(
                matches!(error, ConfigError::InvalidPort { variable: PORT, .. }),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(PORT, "x")]).expect_err("not a port").to_string(),
            "SESSION_BOARD_PORT must be a port number, got \"x\""
        );
    }

    #[test]
    fn bad_seconds_are_a_configuration_error() {
        for variable in [
            REDELIVER_AFTER_SECONDS,
            UNWATCHED_AFTER_SECONDS,
            REMIND_AFTER_SECONDS,
        ] {
            for bad in ["soon", "-1", "nan", "inf", "1e400"] {
                let error = load(&[(variable, bad)]).expect_err("not a duration");
                assert!(
                    matches!(&error, ConfigError::InvalidSeconds { variable: reported, .. } if *reported == variable),
                    "{variable}={bad}: {error}"
                );
            }
        }
    }

    #[test]
    fn surrounding_whitespace_is_accepted_like_python_numbers() {
        let config = load(&[(PORT, " 8080 "), (REMIND_AFTER_SECONDS, " 7 ")]).expect("valid");
        assert_eq!(config.port, 8080);
        assert_eq!(config.remind_after, Some(Duration::from_secs(7)));
    }

    fn ip(text: &str) -> IpAddr {
        text.parse().expect("an IP address literal")
    }

    #[test]
    fn listening_defaults_to_nothing() {
        let config = load(&[]).expect("defaults are valid");
        assert_eq!(config.listen, ListenAddresses::default());
    }

    #[test]
    fn listen_addresses_and_host_names_are_split_on_commas_and_whitespace() {
        let config = load(&[
            (LISTEN_ADDRESSES, " 192.168.1.5,fd00::5 ,, 10.0.0.2\t::\n,"),
            (HOST_NAMES, "board.lan,laptop  phone-1.local ,"),
        ])
        .expect("valid values");
        assert_eq!(
            config.listen.addresses(),
            [ip("192.168.1.5"), ip("fd00::5"), ip("10.0.0.2"), ip("::")]
        );
        assert_eq!(
            config.listen.host_names(),
            ["board.lan", "laptop", "phone-1.local"]
        );
    }

    #[test]
    fn listen_addresses_drop_duplicates_and_the_always_bound_loopback() {
        let config = load(&[(
            LISTEN_ADDRESSES,
            "10.0.0.2 127.0.0.1 127.0.0.2 10.0.0.2 ::1 fd00::5 fd00:0::5 ::1 0.0.0.0 0.0.0.0",
        )])
        .expect("valid values");
        assert_eq!(
            config.listen.addresses(),
            [
                ip("10.0.0.2"),
                ip("127.0.0.2"),
                ip("::1"),
                ip("fd00::5"),
                ip("0.0.0.0")
            ]
        );
    }

    #[test]
    fn a_lone_loopback_address_leaves_nothing_to_listen_on() {
        let config = load(&[(LISTEN_ADDRESSES, "127.0.0.1")]).expect("valid");
        assert_eq!(config.listen, ListenAddresses::default());
    }

    #[test]
    fn host_names_are_lowercased_and_deduplicated() {
        let config = load(&[(
            HOST_NAMES,
            "Board.LAN laptop BOARD.lan 192.168.1.5 192.168.1.5",
        )])
        .expect("valid values");
        assert_eq!(
            config.listen.host_names(),
            ["board.lan", "laptop", "192.168.1.5"]
        );
    }

    #[test]
    fn a_bad_listen_address_is_a_configuration_error() {
        for bad in [
            "board.lan",
            "192.168.1.5:7433",
            "[fd00::5]",
            "fd00::5%eth0",
            "192.168.1",
            "256.0.0.1",
            "localhost",
        ] {
            let error = load(&[(LISTEN_ADDRESSES, &format!("10.0.0.2 {bad}"))])
                .expect_err("not an IP address");
            assert!(
                matches!(&error, ConfigError::InvalidListenAddress { variable: LISTEN_ADDRESSES, value } if value == bad),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(LISTEN_ADDRESSES, "10.0.0.2,lan")])
                .expect_err("not an IP address")
                .to_string(),
            "SESSION_BOARD_LISTEN_ADDRESSES must list IP addresses, got \"lan\""
        );
    }

    #[test]
    fn a_bad_host_name_is_a_configuration_error() {
        for bad in [
            "board_lan",
            "board.lan:7433",
            "http://board.lan",
            "[fd00::5]",
            "fd00::5",
            "board/lan",
            "bärd.lan",
            "*.lan",
        ] {
            let error =
                load(&[(HOST_NAMES, &format!("board.lan {bad}"))]).expect_err("not a host name");
            assert!(
                matches!(&error, ConfigError::InvalidHostName { variable: HOST_NAMES, value } if value == bad),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(HOST_NAMES, "board.lan, Bad_Name")])
                .expect_err("not a host name")
                .to_string(),
            "SESSION_BOARD_HOST_NAMES must list host names, got \"Bad_Name\""
        );
    }

    #[test]
    fn the_public_address_refusal_holds_unless_lifted() {
        for unset in [
            &[][..],
            &[(ALLOW_PUBLIC_ADDRESSES, "")],
            &[(ALLOW_PUBLIC_ADDRESSES, "  ")],
        ] {
            let config = load(unset).expect("valid");
            assert!(!config.listen.refusal().is_lifted(), "{unset:?}");
        }
    }

    #[test]
    fn affirmative_spellings_lift_the_public_address_refusal() {
        for on in ["1", "true", "yes", " yes ", "TRUE", "Yes", "\t1\n"] {
            let config = load(&[(ALLOW_PUBLIC_ADDRESSES, on)]).expect("valid");
            assert!(config.listen.refusal().is_lifted(), "{on:?}");
        }
    }

    #[test]
    fn negative_spellings_keep_the_public_address_refusal() {
        for off in ["0", "false", "no", " no ", "FALSE", "No"] {
            let config = load(&[(ALLOW_PUBLIC_ADDRESSES, off)]).expect("valid");
            assert!(!config.listen.refusal().is_lifted(), "{off:?}");
        }
    }

    #[test]
    fn a_bad_switch_is_a_configuration_error() {
        for bad in ["maybe", "2", "on", "y", "truee"] {
            let error = load(&[(ALLOW_PUBLIC_ADDRESSES, bad)]).expect_err("not a switch");
            assert!(
                matches!(&error, ConfigError::InvalidSwitch { variable: ALLOW_PUBLIC_ADDRESSES, value } if value == bad),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(ALLOW_PUBLIC_ADDRESSES, "maybe")])
                .expect_err("not a switch")
                .to_string(),
            "SESSION_BOARD_ALLOW_PUBLIC_ADDRESSES must be 1, true or yes to switch it on, or 0, false or no, got \"maybe\""
        );
    }

    fn roots(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn the_start_settings_default_to_alacritty_and_the_cages_work_roots() {
        let start = load(&[]).expect("defaults are valid").start;

        assert_eq!(start.terminal, "alacritty -e");
        assert_eq!(start.window_manager, None);
        assert_eq!(start.session_output, None);
        assert_eq!(
            start.cage_work_roots,
            roots(&[
                "/home/tester/code",
                "/home/tester/code-private",
                "/home/tester/triage-issues",
                "/home/tester/tmp",
            ])
        );
        assert_eq!(start.home, Some(PathBuf::from("/home/tester")));
    }

    #[test]
    fn without_a_home_directory_there_are_no_default_work_roots() {
        let config = Config::from_lookup(
            |name| match name {
                STATE => Some("/srv/board".to_owned()),
                PROJECTS_DIR => Some("/srv/projects".to_owned()),
                _ => None,
            },
            None,
        )
        .expect("set state and projects directories need no home");

        assert_eq!(config.start, StartSettings::defaults(None));
        assert_eq!(config.start.cage_work_roots, Vec::<PathBuf>::new());
        assert_eq!(config.start.home, None);
    }

    #[test]
    fn set_start_variables_override_the_defaults() {
        let start = load(&[
            (TERMINAL, "  foot --app-id board  "),
            (WINDOW_MANAGER, "plain"),
            (SESSION_OUTPUT, " DP-3 "),
            (CAGE_WORK_ROOTS, "/work,/srv/projects"),
        ])
        .expect("valid values")
        .start;

        assert_eq!(start.terminal, "foot --app-id board");
        assert_eq!(start.window_manager, Some(WindowManager::Plain));
        assert_eq!(start.session_output.as_deref(), Some("DP-3"));
        assert_eq!(start.cage_work_roots, roots(&["/work", "/srv/projects"]));
    }

    #[test]
    fn the_window_manager_is_umbriel_or_plain() {
        let umbriel = load(&[(WINDOW_MANAGER, "umbriel")]).expect("valid");
        assert_eq!(umbriel.start.window_manager, Some(WindowManager::Umbriel));
        assert_eq!(WindowManager::Umbriel.as_str(), "umbriel");
        assert_eq!(WindowManager::Plain.as_str(), "plain");

        for bad in ["Umbriel", "PLAIN", "sway", " plain", "umbriel plain"] {
            let error = load(&[(WINDOW_MANAGER, bad)]).expect_err("not an integration");
            assert!(
                matches!(&error, ConfigError::InvalidWindowManager { variable: WINDOW_MANAGER, value } if value == bad),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(WINDOW_MANAGER, "sway")])
                .expect_err("not an integration")
                .to_string(),
            "SESSION_BOARD_WINDOW_MANAGER must be umbriel or plain, got \"sway\""
        );
    }

    #[test]
    fn whitespace_only_terminal_and_output_count_as_unset() {
        let start = load(&[
            (TERMINAL, "  "),
            (SESSION_OUTPUT, "\t"),
            (CAGE_WORK_ROOTS, " "),
        ])
        .expect("valid")
        .start;

        assert_eq!(start, load(&[]).expect("defaults are valid").start);
    }

    #[test]
    fn work_roots_expand_the_home_directory_and_are_split_on_commas_and_whitespace() {
        let start = load(&[(CAGE_WORK_ROOTS, "~ ,~/code\t/opt/x\n~/a/b,, ~/code")])
            .expect("valid values")
            .start;

        assert_eq!(
            start.cage_work_roots,
            roots(&[
                "/home/tester",
                "/home/tester/code",
                "/opt/x",
                "/home/tester/a/b",
                "/home/tester/code",
            ])
        );
    }

    #[test]
    fn a_work_root_that_is_not_absolute_is_a_configuration_error() {
        for bad in ["code", "./code", "~user/code", "~code", "../x"] {
            let error = load(&[(CAGE_WORK_ROOTS, &format!("/work {bad}"))])
                .expect_err("not an absolute directory");
            assert!(
                matches!(&error, ConfigError::InvalidWorkRoot { variable: CAGE_WORK_ROOTS, value } if value == bad),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(CAGE_WORK_ROOTS, "/work, code")])
                .expect_err("not an absolute directory")
                .to_string(),
            "SESSION_BOARD_CAGE_WORK_ROOTS must list absolute directories, got \"code\""
        );
    }

    #[test]
    fn a_home_relative_work_root_needs_the_home_directory() {
        for root in ["~", "~/code"] {
            let error = Config::from_lookup(
                |name| match name {
                    STATE => Some("/srv/board".to_owned()),
                    PROJECTS_DIR => Some("/srv/projects".to_owned()),
                    CAGE_WORK_ROOTS => Some(root.to_owned()),
                    _ => None,
                },
                None,
            )
            .expect_err("no home directory to expand with");
            assert!(
                matches!(&error, ConfigError::InvalidWorkRoot { value, .. } if value == root),
                "{root}: {error}"
            );
        }
    }
}
