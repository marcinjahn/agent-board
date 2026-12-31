//! The server configuration, read from `AGENT_BOARD_*` environment variables.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::listen::{HttpsAddress, ListenAddresses};
use crate::local_name::LocalName;
use crate::settings::{Setting, Settings};
use crate::start_location::{CageMode, StartLocation, UnknownCageMode};
use crate::task_changes::{DenyList, PatternError};

/// The name that the directories, files and unit of an install are named after.
pub const BOARD_NAME: &str = "agent-board";

/// The variable that names the state directory.
pub const STATE: &str = "AGENT_BOARD_STATE";
/// The variable that names the server port.
pub const PORT: &str = "AGENT_BOARD_PORT";
/// The variable that overrides `XDG_RUNTIME_DIR` as the directory holding the control-socket
/// directory.
pub const RUNTIME_DIR_VARIABLE: &str = "AGENT_BOARD_RUNTIME_DIR";
pub const XDG_RUNTIME_DIR_VARIABLE: &str = "XDG_RUNTIME_DIR";
/// Claude Code's projects directory, where the server finds the transcripts it reads titles from.
pub const PROJECTS_DIR: &str = "AGENT_BOARD_PROJECTS_DIR";
/// The variable that names the private directory.
pub const PRIVATE_DIR: &str = "AGENT_BOARD_PRIVATE_DIR";
/// The variable that gives the program of a session host, and everything it runs, its session key.
///
/// Its name starts with `CLAUDE_` because agent-cage passes every such variable into the cage.
pub const SESSION_KEY_VARIABLE: &str = "CLAUDE_AGENT_BOARD_SESSION_KEY";
const PUSH_NOTIFICATIONS: &str = "AGENT_BOARD_PUSH_NOTIFICATIONS";
const AWAY_AFTER_SECONDS: &str = "AGENT_BOARD_AWAY_AFTER_SECONDS";
const USAGE: &str = "AGENT_BOARD_USAGE";
const USAGE_COMMAND: &str = "AGENT_BOARD_USAGE_COMMAND";
const USAGE_REFRESH_MINUTES: &str = "AGENT_BOARD_USAGE_REFRESH_MINUTES";
const USAGE_WARN_PERCENT: &str = "AGENT_BOARD_USAGE_WARN_PERCENT";
/// The variable that holds the directories programs are looked up in.
const SEARCH_PATH: &str = "PATH";
pub(crate) const DEPLOY_OWNERS: &str = "AGENT_BOARD_DEPLOY_OWNERS";
const LISTEN_ADDRESSES: &str = "AGENT_BOARD_LISTEN_ADDRESSES";
/// The variable that lists the host names the board is served under.
pub const HOST_NAMES_VARIABLE: &str = "AGENT_BOARD_HOST_NAMES";
/// The setting of the https address phones open the board at, `https://<host>[:port]/`.
pub const HTTPS_ADDRESS_VARIABLE: &str = "AGENT_BOARD_HTTPS_ADDRESS";
const ALLOW_PUBLIC_ADDRESSES: &str = "AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES";
const START_WINDOW: &str = "AGENT_BOARD_START_WINDOW";
const TERMINAL: &str = "AGENT_BOARD_TERMINAL";
const WINDOW_MANAGER: &str = "AGENT_BOARD_WINDOW_MANAGER";
const SESSION_OUTPUT: &str = "AGENT_BOARD_SESSION_OUTPUT";
const CAGE_WORK_ROOTS: &str = "AGENT_BOARD_CAGE_WORK_ROOTS";
const TASK_ACTIVITY: &str = "AGENT_BOARD_TASK_ACTIVITY";
const CHANGES_DENY: &str = "AGENT_BOARD_CHANGES_DENY";
const TAG_EDGE: &str = "AGENT_BOARD_TAG_EDGE";
/// The variable that names the directory the board starts its deploy hub in.
pub const DEPLOY_HUB_DIRECTORY: &str = "AGENT_BOARD_DEPLOY_HUB_DIRECTORY";
const DEPLOY_HUB_LOCATION: &str = "AGENT_BOARD_DEPLOY_HUB_LOCATION";
const DEPLOY_HUB_MODE: &str = "AGENT_BOARD_DEPLOY_HUB_MODE";
const DEPLOY_HUB_MODEL: &str = "AGENT_BOARD_DEPLOY_HUB_MODEL";
const DEPLOY_HUB_PROMPT: &str = "AGENT_BOARD_DEPLOY_HUB_PROMPT";
const DEPLOY_HUB_WINDOW: &str = "AGENT_BOARD_DEPLOY_HUB_WINDOW";
const DEPLOY_FOLLOW: &str = "AGENT_BOARD_DEPLOY_FOLLOW";

const DEFAULT_PORT: u16 = 7433;
const DEFAULT_TERMINAL: &str = "alacritty -e";
const DEFAULT_AWAY_AFTER: Duration = Duration::from_mins(2);
const LONGEST_AWAY_AFTER: Duration = Duration::from_hours(24);
const DEFAULT_DEPLOY_HUB_PROMPT: &str = "/deploy-hub";
const LONGEST_MODEL_NAME: usize = 256;
/// What a model's name may hold besides ASCII letters and digits.
const MODEL_NAME_PUNCTUATION: &str = "-_.:/@[]";
const DEFAULT_USAGE_COMMAND: &str = "cswap";
const DEFAULT_USAGE_REFRESH_MINUTES: u32 = 5;
/// `cswap` answers from its own cache for 3 minutes, so reading more often brings nothing new.
const LEAST_USAGE_REFRESH_MINUTES: u32 = 4;
const DEFAULT_USAGE_WARN_PERCENT: u8 = 80;
/// The directory under the home directory where a cage is taken to run a session without mounting
/// its directory.
const DEFAULT_CAGE_WORK_ROOT: &str = "code";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{variable} must be a port number, got {value:?}")]
    InvalidPort { variable: String, value: String },
    #[error("{variable} must list IP addresses, got {value:?}")]
    InvalidListenAddress { variable: String, value: String },
    #[error("{variable} must list host names, got {value:?}")]
    InvalidHostName { variable: String, value: String },
    #[error("{variable} must be https://<host>[:port]/, got {value:?}")]
    InvalidHttpsAddress { variable: String, value: String },
    #[error("{variable} must be 1, true or yes to switch it on, or 0, false or no, got {value:?}")]
    InvalidSwitch { variable: String, value: String },
    #[error("{variable} must be umbriel or plain, got {value:?}")]
    InvalidWindowManager { variable: String, value: String },
    #[error("{variable} must be full or off, got {value:?}")]
    InvalidTaskActivity { variable: String, value: String },
    #[error("{variable}: {source}")]
    InvalidChangesDeny {
        variable: String,
        source: PatternError,
    },
    #[error("{variable} must list absolute directories, got {value:?}")]
    InvalidWorkRoot { variable: String, value: String },
    #[error(
        "{variable} must be a whole number of seconds from 1 to {max}, got {value:?}",
        max = LONGEST_AWAY_AFTER.as_secs()
    )]
    InvalidAwayAfter { variable: String, value: String },
    #[error("{variable} must be a whole number of percent from 1 to 100, got {value:?}")]
    InvalidUsageWarnPercent { variable: String, value: String },
    #[error("{variable} must be an absolute directory, got {value:?}")]
    InvalidPrivateDirectory { variable: String, value: String },
    #[error("{variable} must be an absolute directory, got {value:?}")]
    InvalidDeployHubDirectory { variable: String, value: String },
    #[error("{variable} must be cage or host, got {value:?}")]
    InvalidDeployHubLocation { variable: String, value: String },
    #[error(
        "{variable} must be one of {modes}, got {value:?}",
        modes = CageMode::ALL.map(CageMode::as_str).join(", ")
    )]
    InvalidDeployHubMode { variable: String, value: String },
    #[error("{variable} must be on or off, got {value:?}")]
    InvalidDeployHubWindow { variable: String, value: String },
    #[error(
        "{variable} must be a model name or alias of at most {max} ASCII letters, digits and \
         {marks}, starting with a letter or digit, got {value:?}",
        max = LONGEST_MODEL_NAME,
        marks = MODEL_NAME_PUNCTUATION
    )]
    InvalidDeployHubModel { variable: String, value: String },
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
        Self::read(&Settings::new(lookup), home)
    }

    fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let state_dir = match settings.value(STATE) {
            Some(state_dir) => PathBuf::from(state_dir),
            None => home
                .ok_or(ConfigError::UnknownHome)?
                .join(".claude")
                .join(BOARD_NAME),
        };
        Ok(Self {
            state_dir,
            port: read_port(settings)?,
        })
    }
}

/// How the server behaves, as set by the `AGENT_BOARD_*` variables. An empty variable counts as
/// unset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Directory holding boards, lifelines, the event log and the server lock.
    pub state_dir: PathBuf,
    pub port: u16,
    /// Claude Code's projects directory, holding one directory per project with the transcripts
    /// of its sessions.
    pub projects_dir: PathBuf,
    /// GitHub owners whose pull requests a deploy request is accepted for, lowercased. None
    /// until they are set.
    pub deploy_owners: BTreeSet<String>,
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
    /// Push notifications and the private directory.
    pub push: PushSettings,
    /// Reading the usage of the Claude subscriptions.
    pub usage: UsageSettings,
    /// What is kept of the work on the tasks of an initiative.
    pub task_activity: TaskActivitySetting,
    /// The files whose content is never shown among the changes of a task.
    pub changes_deny: DenyList,
    /// Whether the session hosts are told the session tags, which they draw as the tag edge. When
    /// it is off, each is told that its session has none.
    pub tag_edge: bool,
    /// Whether the entries of the deploy queue are followed on GitHub.
    pub deploy_follow: bool,
}

/// Why push notifications are off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOff {
    NotOn,
    /// A board with a state directory of its own must not use the keys of the user's board.
    OwnStateWithoutPrivateDirectory,
}

impl PushOff {
    /// The reason as it is shown.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::NotOn => "the setting is not on",
            Self::OwnStateWithoutPrivateDirectory => {
                "AGENT_BOARD_STATE is set without AGENT_BOARD_PRIVATE_DIR"
            }
        }
    }
}

/// Whether push notifications are on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PushNotifications {
    /// On, with their keys and subscriptions in `private_directory`.
    On {
        private_directory: PathBuf,
    },
    Off(PushOff),
}

/// The settings for push notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushSettings {
    pub notifications: PushNotifications,
    /// How long the user is without input before counting as away.
    pub away_after: Duration,
    /// The directory of what no page, session or cage may read. When it is not set, a board with
    /// a state directory of its own has none, as the default one belongs to the user's board; nor
    /// is there one without a home directory. Reading the settings does not make it.
    pub private_directory: Option<PathBuf>,
}

impl PushSettings {
    /// The settings when nothing is set, with the private directory at `private_directory`.
    #[must_use]
    pub fn defaults(private_directory: Option<PathBuf>) -> Self {
        Self {
            notifications: PushNotifications::Off(PushOff::NotOn),
            away_after: DEFAULT_AWAY_AFTER,
            private_directory,
        }
    }

    fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let switched_on = settings
            .get(PUSH_NOTIFICATIONS)
            .map_or(Ok(false), parse_switch)?;
        let away_after = settings
            .get(AWAY_AFTER_SECONDS)
            .map_or(Ok(DEFAULT_AWAY_AFTER), parse_away_after)?;
        let named = settings
            .get(PRIVATE_DIR)
            .map(parse_private_directory)
            .transpose()?;
        let private_directory = named.or_else(|| {
            home.filter(|_| settings.value(STATE).is_none())
                .map(|home| home.join(".local").join("state").join(BOARD_NAME))
        });
        let notifications = if switched_on {
            // There is no directory only without a home, where the state directory is set.
            private_directory.clone().map_or(
                PushNotifications::Off(PushOff::OwnStateWithoutPrivateDirectory),
                |private_directory| PushNotifications::On { private_directory },
            )
        } else {
            PushNotifications::Off(PushOff::NotOn)
        };
        Ok(Self {
            notifications,
            away_after,
            private_directory,
        })
    }
}

/// Why the usage is not read as often as the setting says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefreshAdjustment {
    RaisedToLeast,
    NotWholeMinutes,
}

impl RefreshAdjustment {
    /// The reason as it is shown.
    #[must_use]
    pub const fn reason(self) -> &'static str {
        match self {
            Self::RaisedToLeast => "4 minutes is the least",
            Self::NotWholeMinutes => "the setting is not a whole number of minutes",
        }
    }
}

/// The settings for reading the usage of the Claude subscriptions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageSettings {
    pub enabled: bool,
    /// The program that reports the usage: a name to look up on the server's `PATH`, or an
    /// absolute path. It may not exist.
    pub command: String,
    /// The time from one reading to the next.
    pub refresh: Duration,
    /// Why `refresh` differs from what was set, if it does.
    pub adjustment: Option<RefreshAdjustment>,
    /// From how many percent of a window a subscription counts as nearly used up.
    pub warn_at_percent: u8,
}

impl UsageSettings {
    /// The settings when nothing is set.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            enabled: false,
            command: DEFAULT_USAGE_COMMAND.to_owned(),
            refresh: minutes(DEFAULT_USAGE_REFRESH_MINUTES),
            adjustment: None,
            warn_at_percent: DEFAULT_USAGE_WARN_PERCENT,
        }
    }

    fn read(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Self, ConfigError> {
        let defaults = Self::defaults();
        let (refresh, adjustment) = read_trimmed(settings, USAGE_REFRESH_MINUTES)
            .map_or((defaults.refresh, None), |value| {
                parse_usage_refresh(&value)
            });
        Ok(Self {
            enabled: settings.get(USAGE).map_or(Ok(false), parse_switch)?,
            command: read_trimmed(settings, USAGE_COMMAND).unwrap_or(defaults.command),
            refresh,
            adjustment,
            warn_at_percent: settings
                .get(USAGE_WARN_PERCENT)
                .filter(|setting| !setting.value.trim().is_empty())
                .map_or(Ok(defaults.warn_at_percent), parse_usage_warn_percent)?,
        })
    }
}

/// How much is kept of what the agents of a session do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskActivitySetting {
    /// Everything the events tell, with the paths and the command text, also in the private
    /// directory.
    #[default]
    Full,
    /// No path, no command text and no file.
    Off,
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

/// The settings of the deploy hub that the board starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployHubSettings {
    /// The directory it runs in; `None` when the board starts no hub.
    pub directory: Option<PathBuf>,
    pub location: StartLocation,
    /// Its first prompt.
    pub prompt: String,
    /// The model it runs on, a name or alias; `None` to leave that to the program.
    pub model: Option<String>,
    /// Whether it opens in a terminal window, whatever the other sessions do.
    pub open_window: bool,
}

impl DeployHubSettings {
    /// The settings when nothing is set.
    #[must_use]
    pub fn defaults() -> Self {
        Self {
            directory: None,
            location: StartLocation::Cage(CageMode::default()),
            prompt: DEFAULT_DEPLOY_HUB_PROMPT.to_owned(),
            model: None,
            open_window: false,
        }
    }

    fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let defaults = Self::defaults();
        let mode = settings
            .get(DEPLOY_HUB_MODE)
            .map_or(Ok(CageMode::default()), parse_deploy_hub_mode)?;
        Ok(Self {
            directory: settings
                .get(DEPLOY_HUB_DIRECTORY)
                .map(|directory| parse_deploy_hub_directory(directory, home))
                .transpose()?,
            location: settings
                .get(DEPLOY_HUB_LOCATION)
                .map_or(Ok(StartLocation::Cage(mode)), |location| {
                    parse_deploy_hub_location(location, mode)
                })?,
            prompt: read_trimmed(settings, DEPLOY_HUB_PROMPT).unwrap_or(defaults.prompt),
            model: settings
                .get(DEPLOY_HUB_MODEL)
                .filter(|model| !model.value.trim().is_empty())
                .map(parse_deploy_hub_model)
                .transpose()?,
            open_window: settings
                .get(DEPLOY_HUB_WINDOW)
                .map_or(Ok(defaults.open_window), parse_deploy_hub_window)?,
        })
    }
}

/// The settings for the sessions that the board starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSettings {
    /// Whether a session opens in a terminal window when the request to start it does not say.
    pub open_window: bool,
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
    pub deploy_hub: DeployHubSettings,
}

impl StartSettings {
    /// The settings when nothing is set. `home` places the default work roots.
    #[must_use]
    pub fn defaults(home: Option<&Path>) -> Self {
        Self {
            open_window: true,
            terminal: DEFAULT_TERMINAL.to_owned(),
            window_manager: None,
            session_output: None,
            cage_work_roots: home
                .map(|home| home.join(DEFAULT_CAGE_WORK_ROOT))
                .into_iter()
                .collect(),
            home: home.map(Path::to_owned),
            deploy_hub: DeployHubSettings::defaults(),
        }
    }

    fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let defaults = Self::defaults(home);
        Ok(Self {
            open_window: settings
                .get(START_WINDOW)
                .filter(|switch| !switch.value.trim().is_empty())
                .map_or(Ok(defaults.open_window), parse_switch)?,
            terminal: read_trimmed(settings, TERMINAL).unwrap_or(defaults.terminal),
            window_manager: settings
                .get(WINDOW_MANAGER)
                .map(parse_window_manager)
                .transpose()?,
            session_output: read_trimmed(settings, SESSION_OUTPUT),
            cage_work_roots: settings
                .get(CAGE_WORK_ROOTS)
                .filter(|roots| !roots.value.trim().is_empty())
                .map_or(Ok(defaults.cage_work_roots), |roots| {
                    parse_work_roots(&roots, home)
                })?,
            home: defaults.home,
            deploy_hub: DeployHubSettings::read(settings, home)?,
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
        let settings = Settings::new(|name: &str| std::env::var(name).ok());
        let config = Self::read(&settings, std::env::home_dir().as_deref())?;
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
        Self::read(&Settings::new(lookup), home)
    }

    fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let Endpoint { state_dir, port } = Endpoint::read(settings, home)?;

        let projects_dir = match settings.value(PROJECTS_DIR) {
            Some(projects_dir) => PathBuf::from(projects_dir),
            None => home
                .ok_or(ConfigError::UnknownHome)?
                .join(".claude")
                .join("projects"),
        };
        let deploy_owners = settings
            .value(DEPLOY_OWNERS)
            .unwrap_or_default()
            .split(',')
            .map(|owner| owner.trim().to_lowercase())
            .filter(|owner| !owner.is_empty())
            .collect();
        let allow_public_addresses = settings
            .get(ALLOW_PUBLIC_ADDRESSES)
            .map_or(Ok(false), parse_switch)?;

        Ok(Self {
            state_dir,
            port,
            projects_dir,
            deploy_owners,
            listen: ListenAddresses::new(
                settings
                    .get(LISTEN_ADDRESSES)
                    .map_or_else(|| Ok(Vec::new()), |list| parse_listen_addresses(&list))?,
                settings
                    .get(HOST_NAMES_VARIABLE)
                    .map_or_else(|| Ok(Vec::new()), |list| parse_host_names(&list))?,
            )
            .allow_public_addresses(allow_public_addresses)
            .with_https_address(
                settings
                    .get(HTTPS_ADDRESS_VARIABLE)
                    .map(|address| parse_https_address(&address))
                    .transpose()?,
            ),
            search_path: settings.value(SEARCH_PATH).map(OsString::from),
            control_sockets: read_control_socket_directory(settings),
            start: StartSettings::read(settings, home)?,
            push: PushSettings::read(settings, home)?,
            usage: UsageSettings::read(settings)?,
            task_activity: settings
                .get(TASK_ACTIVITY)
                .map_or(Ok(TaskActivitySetting::default()), parse_task_activity)?,
            changes_deny: settings
                .get(CHANGES_DENY)
                .map_or_else(|| Ok(DenyList::default()), parse_changes_deny)?,
            tag_edge: settings.get(TAG_EDGE).map_or(Ok(true), parse_switch)?,
            deploy_follow: settings.get(DEPLOY_FOLLOW).map_or(Ok(true), parse_switch)?,
        })
    }
}

/// The directory of the control sockets of the running controllable sessions:
/// `<runtime>/agent-board`, where `<runtime>` is `AGENT_BOARD_RUNTIME_DIR` or else
/// `XDG_RUNTIME_DIR`. `lookup` returns the value of a variable if it is set, and an empty value
/// counts as unset. `None` when neither variable is set.
pub fn control_socket_directory<T: AsRef<OsStr>>(
    lookup: impl Fn(&str) -> Option<T>,
) -> Option<PathBuf> {
    read_control_socket_directory(&Settings::new(lookup))
}

fn read_control_socket_directory<T: AsRef<OsStr>>(
    settings: &Settings<impl Fn(&str) -> Option<T>>,
) -> Option<PathBuf> {
    let runtime = settings
        .value(RUNTIME_DIR_VARIABLE)
        .or_else(|| settings.value(XDG_RUNTIME_DIR_VARIABLE))?;
    Some(Path::new(&runtime).join(BOARD_NAME))
}

/// Reads the server port through `lookup`, which returns the value of a variable if it is set. It
/// is the default port when the variable is unset or empty.
///
/// # Errors
///
/// Returns [`ConfigError::InvalidPort`] when the value is not a port number.
pub fn port_from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<u16, ConfigError> {
    read_port(&Settings::new(lookup))
}

fn read_port(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<u16, ConfigError> {
    settings
        .get(PORT)
        .map_or(Ok(DEFAULT_PORT), |Setting { variable, value }| {
            value
                .trim()
                .parse()
                .map_err(|_| ConfigError::InvalidPort { variable, value })
        })
}

/// The value of the setting `variable` without surrounding whitespace; `None` when nothing is
/// left of it.
fn read_trimmed(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    variable: &'static str,
) -> Option<String> {
    settings
        .value(variable)
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

/// Reads an on/off variable: `1`, `true` and `yes` switch it on, `0`, `false`, `no` and an empty
/// value keep it off, in any case and with surrounding whitespace.
fn parse_switch(Setting { variable, value }: Setting<String>) -> Result<bool, ConfigError> {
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

fn parse_away_after(Setting { variable, value }: Setting<String>) -> Result<Duration, ConfigError> {
    value
        .trim()
        .parse()
        .ok()
        .map(Duration::from_secs)
        .filter(|away| !away.is_zero() && *away <= LONGEST_AWAY_AFTER)
        .ok_or(ConfigError::InvalidAwayAfter { variable, value })
}

fn parse_usage_warn_percent(
    Setting { variable, value }: Setting<String>,
) -> Result<u8, ConfigError> {
    value
        .trim()
        .parse()
        .ok()
        .filter(|percent| (1..=100).contains(percent))
        .ok_or(ConfigError::InvalidUsageWarnPercent { variable, value })
}

fn minutes(count: u32) -> Duration {
    Duration::from_mins(u64::from(count))
}

/// The interval that a set number of minutes stands for. A value that cannot be used does not
/// stop the board: it is replaced, and the adjustment says so.
fn parse_usage_refresh(value: &str) -> (Duration, Option<RefreshAdjustment>) {
    match value.parse::<u32>() {
        Ok(count) if count < LEAST_USAGE_REFRESH_MINUTES => (
            minutes(LEAST_USAGE_REFRESH_MINUTES),
            Some(RefreshAdjustment::RaisedToLeast),
        ),
        Ok(count) => (minutes(count), None),
        Err(_) => (
            minutes(DEFAULT_USAGE_REFRESH_MINUTES),
            Some(RefreshAdjustment::NotWholeMinutes),
        ),
    }
}

fn parse_private_directory(
    Setting { variable, value }: Setting<String>,
) -> Result<PathBuf, ConfigError> {
    if Path::new(&value).is_absolute() {
        Ok(PathBuf::from(value))
    } else {
        Err(ConfigError::InvalidPrivateDirectory { variable, value })
    }
}

/// Splits a list on commas and whitespace, skipping empty entries.
fn entries(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|character: char| character == ',' || character.is_whitespace())
        .filter(|entry| !entry.is_empty())
}

fn parse_window_manager(
    Setting { variable, value }: Setting<String>,
) -> Result<WindowManager, ConfigError> {
    match value.as_str() {
        "umbriel" => Ok(WindowManager::Umbriel),
        "plain" => Ok(WindowManager::Plain),
        _ => Err(ConfigError::InvalidWindowManager { variable, value }),
    }
}

fn parse_task_activity(
    Setting { variable, value }: Setting<String>,
) -> Result<TaskActivitySetting, ConfigError> {
    match value.as_str() {
        "full" => Ok(TaskActivitySetting::Full),
        "off" => Ok(TaskActivitySetting::Off),
        _ => Err(ConfigError::InvalidTaskActivity { variable, value }),
    }
}

fn parse_deploy_hub_directory(
    Setting { variable, value }: Setting<String>,
    home: Option<&Path>,
) -> Result<PathBuf, ConfigError> {
    expand_home(&value, home)
        .filter(|directory| directory.is_absolute())
        .ok_or(ConfigError::InvalidDeployHubDirectory { variable, value })
}

fn parse_deploy_hub_location(
    Setting { variable, value }: Setting<String>,
    mode: CageMode,
) -> Result<StartLocation, ConfigError> {
    match value.as_str() {
        "cage" => Ok(StartLocation::Cage(mode)),
        "host" => Ok(StartLocation::Host),
        _ => Err(ConfigError::InvalidDeployHubLocation { variable, value }),
    }
}

fn parse_deploy_hub_mode(
    Setting { variable, value }: Setting<String>,
) -> Result<CageMode, ConfigError> {
    value
        .parse()
        .map_err(|UnknownCageMode| ConfigError::InvalidDeployHubMode { variable, value })
}

fn parse_deploy_hub_window(
    Setting { variable, value }: Setting<String>,
) -> Result<bool, ConfigError> {
    match value.as_str() {
        "on" => Ok(true),
        "off" => Ok(false),
        _ => Err(ConfigError::InvalidDeployHubWindow { variable, value }),
    }
}

/// The shape alone is checked, not a list of models. It starts with a letter or digit, so that the
/// program never reads it as an option.
fn parse_deploy_hub_model(
    Setting { variable, value }: Setting<String>,
) -> Result<String, ConfigError> {
    let model = value.trim();
    let is_model_name = model.len() <= LONGEST_MODEL_NAME
        && model.starts_with(|first: char| first.is_ascii_alphanumeric())
        && model.chars().all(|character| {
            character.is_ascii_alphanumeric() || MODEL_NAME_PUNCTUATION.contains(character)
        });
    if is_model_name {
        Ok(model.to_owned())
    } else {
        Err(ConfigError::InvalidDeployHubModel { variable, value })
    }
}

/// Splits at commas only, as a file's name may hold a space.
fn parse_changes_deny(
    Setting { variable, value }: Setting<String>,
) -> Result<DenyList, ConfigError> {
    let added = value
        .split(',')
        .map(str::trim)
        .filter(|pattern| !pattern.is_empty());
    DenyList::with_added(added)
        .map_err(|source| ConfigError::InvalidChangesDeny { variable, source })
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
fn parse_work_roots(
    roots: &Setting<String>,
    home: Option<&Path>,
) -> Result<Vec<PathBuf>, ConfigError> {
    entries(&roots.value)
        .map(|entry| {
            expand_home(entry, home)
                .filter(|root| root.is_absolute())
                .ok_or_else(|| ConfigError::InvalidWorkRoot {
                    variable: roots.variable.clone(),
                    value: entry.to_owned(),
                })
        })
        .collect()
}

/// Reads the listen addresses, without duplicates and without `127.0.0.1`, which is always bound.
fn parse_listen_addresses(list: &Setting<String>) -> Result<Vec<IpAddr>, ConfigError> {
    let mut addresses = Vec::new();
    for entry in entries(&list.value) {
        let address: IpAddr = entry
            .parse()
            .map_err(|_| ConfigError::InvalidListenAddress {
                variable: list.variable.clone(),
                value: entry.to_owned(),
            })?;
        if address != IpAddr::V4(Ipv4Addr::LOCALHOST) && !addresses.contains(&address) {
            addresses.push(address);
        }
    }
    Ok(addresses)
}

/// Whether `name` is written only with the characters of a host name: ASCII letters, digits, `-`
/// and `.`.
#[must_use]
pub fn is_host_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '.'))
}

/// Reads the host names, lowercased and without duplicates.
fn parse_host_names(list: &Setting<String>) -> Result<Vec<String>, ConfigError> {
    let mut names = Vec::new();
    for entry in entries(&list.value) {
        let name = entry.to_lowercase();
        if !is_host_name(&name) {
            return Err(ConfigError::InvalidHostName {
                variable: list.variable.clone(),
                value: entry.to_owned(),
            });
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// Reads `https://<host>[:port]/`, the host being a name, an IPv4 address or an IPv6 address in
/// brackets.
fn parse_https_address(address: &Setting<String>) -> Result<HttpsAddress, ConfigError> {
    https_address_in(&address.value).ok_or_else(|| ConfigError::InvalidHttpsAddress {
        variable: address.variable.clone(),
        value: address.value.clone(),
    })
}

fn https_address_in(value: &str) -> Option<HttpsAddress> {
    let authority = value.strip_prefix("https://")?.strip_suffix('/')?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.ends_with(']') => (host, Some(port_in(port)?)),
        _ => (authority, None),
    };
    let host = match host.strip_prefix('[') {
        Some(bracketed) => {
            let address: Ipv6Addr = bracketed.strip_suffix(']')?.parse().ok()?;
            format!("[{address}]")
        }
        None => Some(host.to_ascii_lowercase()).filter(|host| is_host_name(host))?,
    };
    Some(HttpsAddress::new(host, port))
}

/// A port written in digits alone, as a browser writes it in a `Host` header.
fn port_in(text: &str) -> Option<u16> {
    text.parse()
        .ok()
        .filter(|&port: &u16| port != 0 && port.to_string() == text)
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
                state_dir: PathBuf::from("/home/tester/.claude/agent-board"),
                port: 7433,
                projects_dir: PathBuf::from("/home/tester/.claude/projects"),
                deploy_owners: BTreeSet::new(),
                listen: ListenAddresses::default(),
                control_sockets: None,
                search_path: None,
                start: StartSettings::defaults(Some(Path::new("/home/tester"))),
                push: PushSettings::defaults(Some(PathBuf::from(
                    "/home/tester/.local/state/agent-board"
                ))),
                usage: UsageSettings::defaults(),
                task_activity: TaskActivitySetting::Full,
                changes_deny: DenyList::default(),
                tag_edge: true,
                deploy_follow: true,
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

        assert_eq!(directory, Some(PathBuf::from("/tmp/board/agent-board")));
    }

    #[test]
    fn the_xdg_runtime_directory_alone_places_the_control_sockets() {
        let directory = control_socket_directory(|name| {
            (name == XDG_RUNTIME_DIR_VARIABLE).then_some("/run/user/1000")
        });

        assert_eq!(directory, Some(PathBuf::from("/run/user/1000/agent-board")));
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
            Some(PathBuf::from("/run/user/1000/agent-board"))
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
            Some(PathBuf::from("/tmp/board/agent-board"))
        );

        let config = load(&[(XDG_RUNTIME_DIR_VARIABLE, "/run/user/1000")]).expect("valid");
        assert_eq!(
            config.control_sockets,
            Some(PathBuf::from("/run/user/1000/agent-board"))
        );
    }

    #[test]
    fn the_https_address_is_read_as_its_host_and_port() {
        for (value, url) in [
            (
                "https://desk.example-tailnet.ts.net/",
                "https://desk.example-tailnet.ts.net/",
            ),
            ("https://Desk.Example/", "https://desk.example/"),
            ("https://desk.example:8443/", "https://desk.example:8443/"),
            ("https://desk.example:443/", "https://desk.example/"),
            ("https://192.0.2.7/", "https://192.0.2.7/"),
            ("https://[2001:DB8::7]:8443/", "https://[2001:db8::7]:8443/"),
            ("https://[2001:db8::7]/", "https://[2001:db8::7]/"),
        ] {
            let config = load(&[(HTTPS_ADDRESS_VARIABLE, value)]).expect(value);
            let address = config.listen.https_address().expect(value);
            assert_eq!(address.url(), url, "{value}");
        }
        let unset = load(&[]).expect("defaults are valid");
        assert_eq!(unset.listen.https_address(), None);
    }

    #[test]
    fn anything_but_a_bare_https_address_is_refused() {
        for value in [
            "desk.example",
            "http://desk.example/",
            "https://desk.example",
            "https:///",
            "https://desk.example/board/",
            "https://desk.example//",
            "https://desk.example/?a=1",
            "https://desk.example/#pair",
            "https://user@desk.example/",
            "https://desk.example:/",
            "https://desk.example:0/",
            "https://desk.example:65536/",
            "https://desk.example:+443/",
            "https://desk_example/",
            "https://2001:db8::7/",
            "https://[desk.example]/",
            "https://[2001:db8::7/",
        ] {
            let error = load(&[(HTTPS_ADDRESS_VARIABLE, value)]).expect_err(value);
            assert!(
                matches!(
                    &error,
                    ConfigError::InvalidHttpsAddress { variable, value: told }
                        if variable == HTTPS_ADDRESS_VARIABLE && told == value
                ),
                "{value}: {error}"
            );
        }
    }

    #[test]
    fn empty_variables_count_as_unset() {
        let config = load(&[
            (STATE, ""),
            (PORT, ""),
            (PROJECTS_DIR, ""),
            (DEPLOY_OWNERS, ""),
            (LISTEN_ADDRESSES, ""),
            (HOST_NAMES_VARIABLE, ""),
            (HTTPS_ADDRESS_VARIABLE, ""),
            (ALLOW_PUBLIC_ADDRESSES, ""),
            (TERMINAL, ""),
            (WINDOW_MANAGER, ""),
            (SESSION_OUTPUT, ""),
            (CAGE_WORK_ROOTS, ""),
            (PUSH_NOTIFICATIONS, ""),
            (AWAY_AFTER_SECONDS, ""),
            (PRIVATE_DIR, ""),
            (USAGE, ""),
            (USAGE_COMMAND, ""),
            (USAGE_REFRESH_MINUTES, ""),
            (USAGE_WARN_PERCENT, ""),
            (TASK_ACTIVITY, ""),
            (CHANGES_DENY, ""),
            (TAG_EDGE, ""),
            (DEPLOY_FOLLOW, ""),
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
            assert!(matches!(&error, ConfigError::UnknownHome), "{error}");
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
            assert!(matches!(&error, ConfigError::UnknownHome), "{error}");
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
        ])
        .expect("valid values");
        assert_eq!(config.state_dir, PathBuf::from("/srv/board"));
        assert_eq!(config.port, 8080);
        assert_eq!(config.deploy_owners, owners(&["acme"]));
    }

    #[test]
    fn deploy_owners_are_trimmed_lowercased_and_stripped_of_empty_entries() {
        let config = load(&[(DEPLOY_OWNERS, " AcmeGroup, ,Acme ,,")]).expect("valid");
        assert_eq!(config.deploy_owners, owners(&["acme", "acmegroup"]));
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
                state_dir: PathBuf::from("/home/tester/.claude/agent-board"),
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
            (LISTEN_ADDRESSES, "board.lan"),
            (HOST_NAMES_VARIABLE, "not a host name!"),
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
        assert!(matches!(&error, ConfigError::UnknownHome), "{error}");
    }

    #[test]
    fn a_bad_endpoint_port_is_a_configuration_error() {
        let error = endpoint(&[(PORT, "http")]).expect_err("not a port");
        assert_eq!(
            error.to_string(),
            "AGENT_BOARD_PORT must be a port number, got \"http\""
        );
    }

    #[test]
    fn a_bad_port_is_a_configuration_error() {
        for bad in ["http", "-1", "70000", "74.33"] {
            let error = load(&[(PORT, bad)]).expect_err("not a port");
            assert!(
                matches!(&error, ConfigError::InvalidPort { variable, .. } if variable == PORT),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(PORT, "x")]).expect_err("not a port").to_string(),
            "AGENT_BOARD_PORT must be a port number, got \"x\""
        );
    }

    #[test]
    fn whitespace_around_the_port_is_ignored() {
        let config = load(&[(PORT, " 8080 ")]).expect("valid");
        assert_eq!(config.port, 8080);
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
            (HOST_NAMES_VARIABLE, "board.lan,laptop  phone-1.local ,"),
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
            HOST_NAMES_VARIABLE,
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
                matches!(
                    &error,
                    ConfigError::InvalidListenAddress { variable, value }
                        if variable == LISTEN_ADDRESSES && value == bad
                ),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(LISTEN_ADDRESSES, "10.0.0.2,lan")])
                .expect_err("not an IP address")
                .to_string(),
            "AGENT_BOARD_LISTEN_ADDRESSES must list IP addresses, got \"lan\""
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
            let error = load(&[(HOST_NAMES_VARIABLE, &format!("board.lan {bad}"))])
                .expect_err("not a host name");
            assert!(
                matches!(
                    &error,
                    ConfigError::InvalidHostName { variable, value }
                        if variable == HOST_NAMES_VARIABLE && value == bad
                ),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(HOST_NAMES_VARIABLE, "board.lan, Bad_Name")])
                .expect_err("not a host name")
                .to_string(),
            "AGENT_BOARD_HOST_NAMES must list host names, got \"Bad_Name\""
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
                matches!(
                    &error,
                    ConfigError::InvalidSwitch { variable, value }
                        if variable == ALLOW_PUBLIC_ADDRESSES && value == bad
                ),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(ALLOW_PUBLIC_ADDRESSES, "maybe")])
                .expect_err("not a switch")
                .to_string(),
            "AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES must be 1, true or yes to switch it on, or 0, false or no, got \"maybe\""
        );
    }

    fn roots(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn the_start_settings_default_to_alacritty_and_the_cages_work_roots() {
        let start = load(&[]).expect("defaults are valid").start;

        assert!(start.open_window);
        assert_eq!(start.terminal, "alacritty -e");
        assert_eq!(start.window_manager, None);
        assert_eq!(start.session_output, None);
        assert_eq!(start.cage_work_roots, roots(&["/home/tester/code"]));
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
    fn a_started_session_opens_a_window_unless_that_is_switched_off() {
        for (value, open_window) in [
            ("1", true),
            ("true", true),
            ("yes", true),
            ("", true),
            (" \t", true),
            ("0", false),
            ("false", false),
            ("no", false),
        ] {
            let start = load(&[(START_WINDOW, value)]).expect("a switch").start;
            assert_eq!(start.open_window, open_window, "{value:?}");
        }
        assert_eq!(
            load(&[(START_WINDOW, "maybe")])
                .expect_err("not a switch")
                .to_string(),
            "AGENT_BOARD_START_WINDOW must be 1, true or yes to switch it on, or 0, false or no, got \"maybe\""
        );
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
                matches!(
                    &error,
                    ConfigError::InvalidWindowManager { variable, value }
                        if variable == WINDOW_MANAGER && value == bad
                ),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(WINDOW_MANAGER, "sway")])
                .expect_err("not an integration")
                .to_string(),
            "AGENT_BOARD_WINDOW_MANAGER must be umbriel or plain, got \"sway\""
        );
    }

    fn deploy_hub(variables: &[(&str, &str)]) -> DeployHubSettings {
        load(variables).expect("valid values").start.deploy_hub
    }

    #[test]
    fn without_a_directory_the_board_starts_no_deploy_hub() {
        for unset in [
            deploy_hub(&[]),
            deploy_hub(&[
                (DEPLOY_HUB_DIRECTORY, ""),
                (DEPLOY_HUB_LOCATION, ""),
                (DEPLOY_HUB_MODE, ""),
                (DEPLOY_HUB_MODEL, " "),
                (DEPLOY_HUB_PROMPT, " "),
                (DEPLOY_HUB_WINDOW, ""),
            ]),
        ] {
            assert_eq!(
                unset,
                DeployHubSettings {
                    directory: None,
                    location: StartLocation::Cage(CageMode::Auto),
                    prompt: "/deploy-hub".to_owned(),
                    model: None,
                    open_window: false,
                }
            );
        }
    }

    #[test]
    fn a_deploy_hub_runs_as_its_settings_say() {
        assert_eq!(
            deploy_hub(&[
                (DEPLOY_HUB_DIRECTORY, "~/code/hub"),
                (DEPLOY_HUB_MODE, "plan"),
                (DEPLOY_HUB_PROMPT, " deploy what waits "),
                (DEPLOY_HUB_WINDOW, "on"),
            ]),
            DeployHubSettings {
                directory: Some(PathBuf::from("/home/tester/code/hub")),
                location: StartLocation::Cage(CageMode::Plan),
                prompt: "deploy what waits".to_owned(),
                model: None,
                open_window: true,
            }
        );
        assert_eq!(
            deploy_hub(&[(DEPLOY_HUB_LOCATION, "host"), (DEPLOY_HUB_MODE, "plan")]).location,
            StartLocation::Host
        );
        assert_eq!(
            deploy_hub(&[(DEPLOY_HUB_LOCATION, "cage")]).location,
            StartLocation::Cage(CageMode::Auto)
        );
    }

    #[test]
    fn the_model_of_the_deploy_hub_is_any_name_or_alias_of_the_right_shape() {
        let longest = "m".repeat(LONGEST_MODEL_NAME);
        for model in [
            "sonnet",
            "sonnet[1m]",
            "claude-opus-4-1-20250805",
            "eu.vendor.model-v1:0",
            "provider/some_model@2025",
            "4o",
            &longest,
        ] {
            let padded = format!(" {model} ");

            assert_eq!(
                deploy_hub(&[(DEPLOY_HUB_MODEL, &padded)]).model.as_deref(),
                Some(model)
            );
        }
    }

    #[test]
    fn a_model_of_the_deploy_hub_of_the_wrong_shape_is_a_configuration_error() {
        let too_long = "m".repeat(LONGEST_MODEL_NAME + 1);
        for value in [
            "-sonnet",
            "--dangerously-skip-permissions",
            "[1m]",
            "sonnet 1m",
            "\"sonnet\"",
            "it's",
            "sonnet;true",
            "sonnet\nopus",
            "sonnét",
            &too_long,
        ] {
            assert_eq!(
                load(&[(DEPLOY_HUB_MODEL, value)])
                    .expect_err("not the shape of a model")
                    .to_string(),
                format!(
                    "{DEPLOY_HUB_MODEL} must be a model name or alias of at most 256 ASCII \
                     letters, digits and -_.:/@[], starting with a letter or digit, got {value:?}"
                )
            );
        }
    }

    #[test]
    fn the_window_of_the_deploy_hub_is_not_that_of_the_other_sessions() {
        let start = load(&[(START_WINDOW, "1"), (DEPLOY_HUB_WINDOW, "off")])
            .expect("valid values")
            .start;

        assert!(start.open_window);
        assert!(!start.deploy_hub.open_window);
        assert!(!deploy_hub(&[(START_WINDOW, "1")]).open_window);
    }

    #[test]
    fn a_bad_setting_of_the_deploy_hub_is_a_configuration_error() {
        for (variable, value, must) in [
            (DEPLOY_HUB_DIRECTORY, "code/hub", "an absolute directory"),
            (DEPLOY_HUB_DIRECTORY, "~other/hub", "an absolute directory"),
            (DEPLOY_HUB_LOCATION, "Cage", "cage or host"),
            (
                DEPLOY_HUB_MODE,
                "acceptEdits",
                "one of auto, default, accept-edits, plan, dont-ask, bypass",
            ),
            (DEPLOY_HUB_WINDOW, "1", "on or off"),
        ] {
            assert_eq!(
                load(&[(variable, value)])
                    .expect_err("not a value of the setting")
                    .to_string(),
                format!("{variable} must be {must}, got {value:?}")
            );
        }
    }

    #[test]
    fn the_task_activity_is_full_or_off() {
        for (value, setting) in [
            ("full", TaskActivitySetting::Full),
            ("off", TaskActivitySetting::Off),
        ] {
            let config = load(&[(TASK_ACTIVITY, value)]).expect("valid");
            assert_eq!(config.task_activity, setting);
        }

        for bad in ["Full", "OFF", "0", "no", " off"] {
            let error = load(&[(TASK_ACTIVITY, bad)]).expect_err("neither of the two");
            assert_eq!(
                error.to_string(),
                format!("AGENT_BOARD_TASK_ACTIVITY must be full or off, got {bad:?}")
            );
        }
    }

    #[test]
    fn patterns_of_denied_files_are_added_to_the_fixed_ones() {
        let config = load(&[(CHANGES_DENY, " *.vault, ,my notes,private/ ,,")]).expect("valid");

        assert_eq!(
            config.changes_deny,
            DenyList::with_added(["*.vault", "my notes", "private/"]).expect("patterns")
        );
        assert_ne!(config.changes_deny, DenyList::default());
    }

    #[test]
    fn a_pattern_that_names_no_file_is_refused_with_its_variable() {
        for bad in ["src/key", "/", "*.vault,a/b"] {
            let error = load(&[(CHANGES_DENY, bad)]).expect_err("no pattern of a name");
            assert!(
                error.to_string().starts_with("AGENT_BOARD_CHANGES_DENY: "),
                "{error}"
            );
        }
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
                matches!(
                    &error,
                    ConfigError::InvalidWorkRoot { variable, value }
                        if variable == CAGE_WORK_ROOTS && value == bad
                ),
                "{bad}: {error}"
            );
        }
        assert_eq!(
            load(&[(CAGE_WORK_ROOTS, "/work, code")])
                .expect_err("not an absolute directory")
                .to_string(),
            "AGENT_BOARD_CAGE_WORK_ROOTS must list absolute directories, got \"code\""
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

    fn push(variables: &[(&str, &str)]) -> PushSettings {
        load(variables).expect("valid").push
    }

    fn on(private_directory: &str) -> PushNotifications {
        PushNotifications::On {
            private_directory: PathBuf::from(private_directory),
        }
    }

    #[test]
    fn push_notifications_are_switched_as_the_other_switches_are() {
        for word in ["1", "true", "yes", " YES "] {
            assert_eq!(
                push(&[(PUSH_NOTIFICATIONS, word)]).notifications,
                on("/home/tester/.local/state/agent-board"),
                "{word:?}"
            );
        }
        for word in ["", "  ", "0", "false", "no", "No"] {
            assert_eq!(
                push(&[(PUSH_NOTIFICATIONS, word)]).notifications,
                PushNotifications::Off(PushOff::NotOn),
                "{word:?}"
            );
        }
        let error = load(&[(PUSH_NOTIFICATIONS, "on")]).expect_err("not a switch");
        assert!(
            matches!(
                &error,
                ConfigError::InvalidSwitch { variable, .. } if variable == PUSH_NOTIFICATIONS
            ),
            "{error}"
        );
    }

    #[test]
    fn the_away_time_is_a_whole_number_of_seconds_up_to_a_day() {
        assert_eq!(push(&[]).away_after, Duration::from_mins(2));
        for (text, seconds) in [("1", 1), (" 300 ", 300), ("86400", 86_400)] {
            assert_eq!(
                push(&[(AWAY_AFTER_SECONDS, text)]).away_after.as_secs(),
                seconds,
                "{text:?}"
            );
        }
        let too_large = "99999999999999999999";
        for bad in ["0", "86401", "-1", "1.5", "2m", "soon", " ", too_large] {
            let error = load(&[(AWAY_AFTER_SECONDS, bad)]).expect_err("not an away time");
            assert_eq!(
                error.to_string(),
                format!(
                    "AGENT_BOARD_AWAY_AFTER_SECONDS must be a whole number of seconds from 1 to 86400, got {bad:?}"
                )
            );
        }
    }

    #[test]
    fn a_named_private_directory_must_be_absolute() {
        assert_eq!(
            push(&[(PRIVATE_DIR, "/srv/private")]).private_directory,
            Some(PathBuf::from("/srv/private"))
        );
        for bad in ["private", "./private", "~/private", " "] {
            let error = load(&[(PRIVATE_DIR, bad)]).expect_err("not absolute");
            assert_eq!(
                error.to_string(),
                format!("AGENT_BOARD_PRIVATE_DIR must be an absolute directory, got {bad:?}")
            );
        }
    }

    #[test]
    fn a_board_with_its_own_state_directory_needs_its_own_private_one_for_push() {
        let settings = push(&[(STATE, "/srv/board"), (PUSH_NOTIFICATIONS, "1")]);
        assert_eq!(
            settings.notifications,
            PushNotifications::Off(PushOff::OwnStateWithoutPrivateDirectory)
        );
        assert_eq!(settings.private_directory, None);

        let settings = push(&[(STATE, "/srv/board")]);
        assert_eq!(
            settings.notifications,
            PushNotifications::Off(PushOff::NotOn)
        );
        assert_eq!(settings.private_directory, None);

        let settings = push(&[
            (STATE, "/srv/board"),
            (PUSH_NOTIFICATIONS, "1"),
            (PRIVATE_DIR, "/srv/private"),
        ]);
        assert_eq!(settings.notifications, on("/srv/private"));
        assert_eq!(PushOff::NotOn.reason(), "the setting is not on");
        assert_eq!(
            PushOff::OwnStateWithoutPrivateDirectory.reason(),
            "AGENT_BOARD_STATE is set without AGENT_BOARD_PRIVATE_DIR"
        );
    }

    #[test]
    fn reading_the_settings_makes_no_directory() {
        let home = tempfile::tempdir().unwrap();

        let config = load_in(home.path(), &[(PUSH_NOTIFICATIONS, "1")]).expect("valid");

        assert_eq!(
            config.push.private_directory,
            Some(home.path().join(".local/state/agent-board"))
        );
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
    }

    fn usage(variables: &[(&str, &str)]) -> UsageSettings {
        load(variables).expect("valid").usage
    }

    #[test]
    fn reading_usage_is_switched_as_the_other_switches_are() {
        assert!(!usage(&[]).enabled);
        for word in ["1", "true", "yes", " YES "] {
            assert!(usage(&[(USAGE, word)]).enabled, "{word:?}");
        }
        for word in ["", "  ", "0", "false", "no", "No"] {
            assert!(!usage(&[(USAGE, word)]).enabled, "{word:?}");
        }
        let error = load(&[(USAGE, "on")]).expect_err("not a switch");
        assert!(
            matches!(
                &error,
                ConfigError::InvalidSwitch { variable, .. } if variable == USAGE
            ),
            "{error}"
        );
    }

    #[test]
    fn the_tag_edge_is_on_unless_it_is_switched_off() {
        assert!(load(&[]).expect("valid").tag_edge);
        for (word, on) in [("1", true), (" Yes ", true), ("0", false), ("No", false)] {
            let config = load(&[(TAG_EDGE, word)]).expect("valid");
            assert_eq!(config.tag_edge, on, "{word:?}");
        }
        let error = load(&[(TAG_EDGE, "off")]).expect_err("not a switch");
        assert!(
            matches!(
                &error,
                ConfigError::InvalidSwitch { variable, value }
                    if variable == TAG_EDGE && value == "off"
            ),
            "{error}"
        );
    }

    #[test]
    fn deployments_are_followed_unless_it_is_switched_off() {
        assert!(load(&[]).expect("valid").deploy_follow);
        for (word, on) in [("1", true), (" Yes ", true), ("0", false), ("No", false)] {
            let config = load(&[(DEPLOY_FOLLOW, word)]).expect("valid");
            assert_eq!(config.deploy_follow, on, "{word:?}");
        }
        let error = load(&[(DEPLOY_FOLLOW, "off")]).expect_err("not a switch");
        assert!(
            matches!(
                &error,
                ConfigError::InvalidSwitch { variable, value }
                    if variable == DEPLOY_FOLLOW && value == "off"
            ),
            "{error}"
        );
    }

    #[test]
    fn the_usage_command_is_cswap_unless_one_is_named() {
        assert_eq!(usage(&[]).command, "cswap");
        for empty in ["", "  "] {
            assert_eq!(
                usage(&[(USAGE_COMMAND, empty)]).command,
                "cswap",
                "{empty:?}"
            );
        }
        assert_eq!(
            usage(&[(USAGE_COMMAND, " /opt/tools/usage ")]).command,
            "/opt/tools/usage"
        );
    }

    #[test]
    fn usage_is_read_every_5_minutes_unless_at_least_4_are_set() {
        for (text, minutes, adjustment) in [
            ("", 5, None),
            ("  ", 5, None),
            ("4", 4, None),
            (" 60 ", 60, None),
            ("3", 4, Some(RefreshAdjustment::RaisedToLeast)),
            ("0", 4, Some(RefreshAdjustment::RaisedToLeast)),
            ("abc", 5, Some(RefreshAdjustment::NotWholeMinutes)),
            ("4.5", 5, Some(RefreshAdjustment::NotWholeMinutes)),
            ("-1", 5, Some(RefreshAdjustment::NotWholeMinutes)),
            ("4294967296", 5, Some(RefreshAdjustment::NotWholeMinutes)),
        ] {
            let settings = usage(&[(USAGE_REFRESH_MINUTES, text)]);
            assert_eq!(settings.refresh, Duration::from_mins(minutes), "{text:?}");
            assert_eq!(settings.adjustment, adjustment, "{text:?}");
        }
        assert_eq!(usage(&[]).refresh, Duration::from_mins(5));
        assert_eq!(
            RefreshAdjustment::RaisedToLeast.reason(),
            "4 minutes is the least"
        );
        assert_eq!(
            RefreshAdjustment::NotWholeMinutes.reason(),
            "the setting is not a whole number of minutes"
        );
    }

    #[test]
    fn a_subscription_is_warned_of_from_80_percent_unless_another_share_is_set() {
        assert_eq!(usage(&[]).warn_at_percent, 80);
        for (text, percent) in [
            ("", 80),
            ("  ", 80),
            ("1", 1),
            ("80", 80),
            (" 65 ", 65),
            ("100", 100),
        ] {
            let settings = usage(&[(USAGE_WARN_PERCENT, text)]);
            assert_eq!(settings.warn_at_percent, percent, "{text:?}");
        }
    }

    #[test]
    fn a_share_to_warn_from_that_is_none_is_refused_with_usage_on_or_off() {
        for text in ["0", "101", "256", "-1", "80.5", "80%", "eighty"] {
            for switch in ["1", "0"] {
                let error =
                    load(&[(USAGE, switch), (USAGE_WARN_PERCENT, text)]).expect_err("not a share");
                assert!(
                    matches!(
                        &error,
                        ConfigError::InvalidUsageWarnPercent { variable, value }
                            if variable == USAGE_WARN_PERCENT && value == text
                    ),
                    "{text:?}: {error}"
                );
                assert!(error.to_string().contains(USAGE_WARN_PERCENT), "{error}");
            }
        }
    }

    fn load_in(home: &Path, variables: &[(&str, &str)]) -> Result<Config, ConfigError> {
        Config::from_lookup(
            |name| {
                variables
                    .iter()
                    .find(|(variable, _)| *variable == name)
                    .map(|&(_, value)| value.to_owned())
            },
            Some(home),
        )
    }

    #[test]
    fn every_setting_is_read() {
        let home = tempfile::tempdir().unwrap();
        let variables = [
            ("AGENT_BOARD_STATE", "/srv/board"),
            ("AGENT_BOARD_PORT", "8080"),
            ("AGENT_BOARD_RUNTIME_DIR", "/tmp/board"),
            ("AGENT_BOARD_PROJECTS_DIR", "/srv/projects"),
            ("AGENT_BOARD_DEPLOY_OWNERS", "acme"),
            ("AGENT_BOARD_LISTEN_ADDRESSES", "10.0.0.2"),
            ("AGENT_BOARD_HOST_NAMES", "board.lan"),
            ("AGENT_BOARD_HTTPS_ADDRESS", "https://desk.example/"),
            ("AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES", "yes"),
            ("AGENT_BOARD_START_WINDOW", "0"),
            ("AGENT_BOARD_TERMINAL", "foot"),
            ("AGENT_BOARD_WINDOW_MANAGER", "plain"),
            ("AGENT_BOARD_SESSION_OUTPUT", "DP-3"),
            ("AGENT_BOARD_CAGE_WORK_ROOTS", "/work"),
            ("AGENT_BOARD_TASK_ACTIVITY", "off"),
        ];

        let config = load_in(home.path(), &variables).expect("valid");

        assert_eq!(
            config,
            Config {
                state_dir: PathBuf::from("/srv/board"),
                port: 8080,
                projects_dir: PathBuf::from("/srv/projects"),
                deploy_owners: owners(&["acme"]),
                listen: ListenAddresses::new(vec![ip("10.0.0.2")], vec!["board.lan".to_owned()])
                    .allow_public_addresses(true)
                    .with_https_address(Some(HttpsAddress::new("desk.example".to_owned(), None))),
                control_sockets: Some(PathBuf::from("/tmp/board/agent-board")),
                search_path: None,
                start: StartSettings {
                    open_window: false,
                    terminal: "foot".to_owned(),
                    window_manager: Some(WindowManager::Plain),
                    session_output: Some("DP-3".to_owned()),
                    cage_work_roots: roots(&["/work"]),
                    home: Some(home.path().to_owned()),
                    deploy_hub: DeployHubSettings::defaults(),
                },
                push: PushSettings::defaults(None),
                usage: UsageSettings::defaults(),
                task_activity: TaskActivitySetting::Off,
                changes_deny: DenyList::default(),
                tag_edge: true,
                deploy_follow: true,
            }
        );
    }

    #[test]
    fn an_error_names_the_variable_that_was_read() {
        for (variable, value, message) in [
            ("AGENT_BOARD_PORT", "x", "must be a port number"),
            (
                "AGENT_BOARD_LISTEN_ADDRESSES",
                "lan",
                "must list IP addresses",
            ),
            ("AGENT_BOARD_HOST_NAMES", "a_b", "must list host names"),
            (
                "AGENT_BOARD_HTTPS_ADDRESS",
                "desk.example",
                "must be https://",
            ),
            (
                "AGENT_BOARD_ALLOW_PUBLIC_ADDRESSES",
                "maybe",
                "must be 1, true",
            ),
            (
                "AGENT_BOARD_WINDOW_MANAGER",
                "sway",
                "must be umbriel or plain",
            ),
            ("AGENT_BOARD_CAGE_WORK_ROOTS", "code", "must list absolute"),
        ] {
            let error = load(&[(variable, value)])
                .expect_err("not valid")
                .to_string();
            assert!(
                error.starts_with(&format!("{variable} {message}")),
                "{error}"
            );
        }
    }
}
