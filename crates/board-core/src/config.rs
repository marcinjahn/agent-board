//! The server configuration, read from `SESSION_BOARD_*` environment variables.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The variable that names the state directory.
pub const STATE: &str = "SESSION_BOARD_STATE";
/// The variable that names the server port.
pub const PORT: &str = "SESSION_BOARD_PORT";
const DEPLOY_OWNERS: &str = "SESSION_BOARD_DEPLOY_OWNERS";
const REDELIVER_AFTER_SECONDS: &str = "SESSION_BOARD_REDELIVER_AFTER_SECONDS";
const UNWATCHED_AFTER_SECONDS: &str = "SESSION_BOARD_UNWATCHED_AFTER_SECONDS";
const REMIND_AFTER_SECONDS: &str = "SESSION_BOARD_REMIND_AFTER_SECONDS";

const DEFAULT_PORT: u16 = 7433;
const DEFAULT_DEPLOY_OWNERS: &str = "acmegroup";
const DEFAULT_REDELIVER_AFTER: Duration = Duration::from_secs(300);
const DEFAULT_UNWATCHED_AFTER: Duration = Duration::from_secs(60);
const DEFAULT_REMIND_AFTER: Duration = Duration::from_secs(180);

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
    #[error("the home directory is unknown, so the default state directory cannot be placed")]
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
    /// GitHub owners whose pull requests a deploy request is accepted for, lowercased.
    pub deploy_owners: BTreeSet<String>,
    /// How long a session has to confirm an input before it is delivered again.
    pub redeliver_after: Duration,
    /// How long a session may be without a watcher before it is shown as not watching.
    pub unwatched_after: Duration,
    /// How long a hand-back may wait for a watcher before it is announced; `None` turns the
    /// announcements off.
    pub remind_after: Option<Duration>,
}

impl Config {
    /// Reads the configuration from the process environment and the user's home directory.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a variable does not parse, or when the state directory is
    /// not set and the home directory is unknown.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(
            |name| std::env::var(name).ok(),
            std::env::home_dir().as_deref(),
        )
    }

    /// Reads the configuration through `lookup`, which returns the value of a variable if it is
    /// set. `home`, if known, places the default state directory; it is not needed when the
    /// state directory is set.
    ///
    /// # Errors
    ///
    /// Returns [`ConfigError`] when a variable does not parse, or when the state directory is
    /// not set and `home` is unknown.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        home: Option<&Path>,
    ) -> Result<Self, ConfigError> {
        let Endpoint { state_dir, port } = Endpoint::from_lookup(&lookup, home)?;
        let lookup = |name: &str| lookup(name).filter(|value| !value.is_empty());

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

        Ok(Self {
            state_dir,
            port,
            deploy_owners,
            redeliver_after: seconds(REDELIVER_AFTER_SECONDS, DEFAULT_REDELIVER_AFTER)?,
            unwatched_after: seconds(UNWATCHED_AFTER_SECONDS, DEFAULT_UNWATCHED_AFTER)?,
            remind_after: Some(remind_after).filter(|after| !after.is_zero()),
        })
    }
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
                deploy_owners: owners(&["acmegroup"]),
                redeliver_after: Duration::from_secs(300),
                unwatched_after: Duration::from_secs(60),
                remind_after: Some(Duration::from_secs(180)),
            }
        );
    }

    #[test]
    fn empty_variables_count_as_unset() {
        let config = load(&[
            (STATE, ""),
            (PORT, ""),
            (DEPLOY_OWNERS, ""),
            (REDELIVER_AFTER_SECONDS, ""),
            (UNWATCHED_AFTER_SECONDS, ""),
            (REMIND_AFTER_SECONDS, ""),
        ])
        .expect("empty values fall back to the defaults");
        assert_eq!(config, load(&[]).expect("defaults are valid"));
    }

    #[test]
    fn the_home_directory_is_needed_only_for_the_default_state_directory() {
        let config = Config::from_lookup(
            |name| (name == STATE).then(|| "/srv/board".to_owned()),
            None,
        )
        .expect("a set state directory needs no home");
        assert_eq!(config.state_dir, PathBuf::from("/srv/board"));

        for state in [None, Some("")] {
            let error =
                Config::from_lookup(|name| (name == STATE).then_some(state?.to_owned()), None)
                    .expect_err("the default state directory needs a home");
            assert!(matches!(error, ConfigError::UnknownHome), "{error}");
        }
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
}
