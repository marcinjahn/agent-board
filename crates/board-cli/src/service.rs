//! The board's systemd user service: its name, who runs the server for a process, and a runner
//! for `systemctl --user`.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use board_core::settings::{Setting, Settings};
use board_core::{config, forwarding};

use crate::cage;

pub const SERVICE_VARIABLE: &str = "AGENT_BOARD_SERVICE";

const SERVICE_SUFFIX: &str = ".service";

#[derive(Debug, thiserror::Error)]
#[error("{variable} must be the name of a systemd service, ending in .service, got {value:?}")]
pub struct InvalidService {
    variable: String,
    value: String,
}

/// The name of a systemd user service.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service(String);

impl Service {
    /// Accepts a non-empty name of ASCII letters, digits and `:_.@-\`, that does not start with
    /// `-` and ends with `.service`; `None` for any other value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let valid = value.ends_with(SERVICE_SUFFIX)
            && !value.starts_with('-')
            && value
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || ":_.@-\\".contains(c));
        valid.then(|| Self(value.to_owned()))
    }

    /// The service of the install below `home`, the user's home directory, if known.
    #[must_use]
    pub fn of_install(home: Option<&Path>) -> Self {
        Self::of_name(forwarding::install_name(home))
    }

    /// The service of an install that goes by `install_name`.
    pub(crate) fn of_name(install_name: &str) -> Self {
        Self(format!("{install_name}{SERVICE_SUFFIX}"))
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Who runs the board server for a process, decided once from the environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerControl {
    /// The server is the host's service, and this process starts it through `systemctl --user`.
    Unit(Service),
    /// The server is the host's service, but this process runs in an agent cage: it only talks
    /// to the server and never starts or stops it.
    Cage(Service),
    /// The process has its own state directory or port and no service: the server is one that
    /// somebody runs by hand with `agent-board serve`. Nothing ever starts, stops or restarts
    /// it, and the process never controls a service. Reading the user manager's environment to
    /// start a session from the page is independent of this.
    Manual,
}

impl ServerControl {
    /// Reads the decision from the process environment.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidService`] when `AGENT_BOARD_SERVICE` is not a service name.
    pub fn from_env() -> Result<Self, InvalidService> {
        Self::from_lookup(
            |name| std::env::var(name).ok(),
            std::env::home_dir().as_deref(),
        )
    }

    /// Reads the decision through `lookup`; an empty value counts as unset. `home` is the user's
    /// home directory, if known, whose install names the default service.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidService`] when `AGENT_BOARD_SERVICE` is not a service name.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
        home: Option<&Path>,
    ) -> Result<Self, InvalidService> {
        let settings = Settings::new(&lookup);
        let service = settings.get(SERVICE_VARIABLE);
        let own_endpoint =
            settings.get(config::STATE).is_some() || settings.get(config::PORT).is_some();
        if service.is_none() && own_endpoint {
            return Ok(Self::Manual);
        }
        let service = match service {
            Some(Setting { variable, value }) => {
                Service::parse(&value).ok_or(InvalidService { variable, value })?
            }
            None => Service::of_install(home),
        };
        if cage::in_cage(&lookup) {
            Ok(Self::Cage(service))
        } else {
            Ok(Self::Unit(service))
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SystemctlError {
    #[error("cannot run {}: {source}", program.display())]
    NotRunnable { program: PathBuf, source: io::Error },
    #[error("{detail}")]
    Failed { command: String, detail: String },
}

impl SystemctlError {
    /// The `systemctl --user` arguments that failed, when the program ran at all.
    #[must_use]
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::NotRunnable { .. } => None,
            Self::Failed { command, .. } => Some(command),
        }
    }
}

/// Runs `systemctl --user`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Systemctl {
    program: PathBuf,
}

impl Default for Systemctl {
    fn default() -> Self {
        Self::new("systemctl")
    }
}

impl Systemctl {
    pub fn new(program: impl Into<PathBuf>) -> Self {
        Self {
            program: program.into(),
        }
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn start(&self, service: &Service) -> Result<(), SystemctlError> {
        self.succeed(&["start", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn restart(&self, service: &Service) -> Result<(), SystemctlError> {
        self.succeed(&["restart", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn enable(&self, service: &Service) -> Result<(), SystemctlError> {
        self.succeed(&["enable", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn stop(&self, service: &Service) -> Result<(), SystemctlError> {
        self.succeed(&["stop", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn disable(&self, service: &Service) -> Result<(), SystemctlError> {
        self.succeed(&["disable", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn daemon_reload(&self) -> Result<(), SystemctlError> {
        self.succeed(&["daemon-reload"])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] when `systemctl` cannot run or exits with a failure.
    pub fn show_environment(&self) -> Result<(), SystemctlError> {
        self.succeed(&["show-environment"])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] only when `systemctl` cannot run; any exit status other than
    /// success means the service is not active.
    pub fn is_active(&self, service: &Service) -> Result<bool, SystemctlError> {
        self.probe(&["is-active", "--quiet", service.name()])
    }

    /// # Errors
    ///
    /// Returns [`SystemctlError`] only when `systemctl` cannot run; any exit status other than
    /// success means the service is not enabled.
    pub fn is_enabled(&self, service: &Service) -> Result<bool, SystemctlError> {
        self.probe(&["is-enabled", "--quiet", service.name()])
    }

    fn succeed(&self, args: &[&str]) -> Result<(), SystemctlError> {
        let output = self.run(args)?;
        if output.status.success() {
            return Ok(());
        }
        let last_line = String::from_utf8_lossy(&output.stderr)
            .lines()
            .map(str::trim)
            .rfind(|line| !line.is_empty())
            .map(str::to_owned);
        let detail = last_line.unwrap_or_else(|| match output.status.code() {
            Some(code) => format!("systemctl exited with status {code}"),
            None => "killed by a signal".to_owned(),
        });
        Err(SystemctlError::Failed {
            command: args.join(" "),
            detail,
        })
    }

    fn probe(&self, args: &[&str]) -> Result<bool, SystemctlError> {
        Ok(self.run(args)?.status.success())
    }

    fn run(&self, args: &[&str]) -> Result<std::process::Output, SystemctlError> {
        Command::new(&self.program)
            .arg("--user")
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|source| SystemctlError::NotRunnable {
                program: self.program.clone(),
                source,
            })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::cage::CAGE_VARIABLE;

    fn control(variables: &[(&str, &str)]) -> ServerControl {
        let variables: HashMap<String, String> = variables
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        ServerControl::from_lookup(|name| variables.get(name).cloned(), None)
            .expect("valid environment")
    }

    fn service(name: &str) -> Service {
        Service::parse(name).expect("valid service")
    }

    #[test]
    fn server_control_follows_the_environment() {
        let board_test = || service("board-test.service");
        let cases = [
            (
                "nothing set",
                vec![],
                ServerControl::Unit(Service::of_install(None)),
            ),
            (
                "only a state directory",
                vec![(config::STATE, "/srv/board")],
                ServerControl::Manual,
            ),
            (
                "only a port",
                vec![(config::PORT, "8080")],
                ServerControl::Manual,
            ),
            (
                "state directory and a service",
                vec![
                    (config::STATE, "/srv/board"),
                    (SERVICE_VARIABLE, "board-test.service"),
                ],
                ServerControl::Unit(board_test()),
            ),
            (
                "port and a service",
                vec![
                    (config::PORT, "8080"),
                    (SERVICE_VARIABLE, "board-test.service"),
                ],
                ServerControl::Unit(board_test()),
            ),
            (
                "empty values",
                vec![
                    (config::STATE, ""),
                    (config::PORT, ""),
                    (SERVICE_VARIABLE, ""),
                ],
                ServerControl::Unit(Service::of_install(None)),
            ),
            (
                "empty values around a port",
                vec![
                    (config::STATE, ""),
                    (config::PORT, "8080"),
                    (SERVICE_VARIABLE, ""),
                ],
                ServerControl::Manual,
            ),
            (
                "cage with nothing else",
                vec![(CAGE_VARIABLE, "1")],
                ServerControl::Cage(Service::of_install(None)),
            ),
            (
                "cage with a port",
                vec![(CAGE_VARIABLE, "1"), (config::PORT, "8080")],
                ServerControl::Manual,
            ),
            (
                "cage with a port and a service",
                vec![
                    (CAGE_VARIABLE, "1"),
                    (config::PORT, "8080"),
                    (SERVICE_VARIABLE, "board-test.service"),
                ],
                ServerControl::Cage(board_test()),
            ),
            (
                "empty cage variable",
                vec![(CAGE_VARIABLE, "")],
                ServerControl::Unit(Service::of_install(None)),
            ),
        ];
        for (name, variables, expected) in cases {
            assert_eq!(control(&variables), expected, "{name}");
        }
    }

    #[test]
    fn invalid_service_variable_is_an_error() {
        for variable in ["AGENT_BOARD_SERVICE", "SESSION_BOARD_SERVICE"] {
            let error = ServerControl::from_lookup(
                |name| (name == variable).then(|| "board.timer".to_owned()),
                None,
            )
            .expect_err("not a service");
            assert_eq!(
                error.to_string(),
                format!(
                    "{variable} must be the name of a systemd service, ending in .service, got \
                     \"board.timer\""
                )
            );
        }
    }

    #[test]
    fn service_names_are_validated() {
        for valid in ["agent-board.service", "board-test.service", "a@b.service"] {
            assert_eq!(Service::parse(valid).expect(valid).name(), valid);
        }
        for invalid in [
            "",
            ".",
            "-x.service",
            "x.timer",
            "a b.service",
            "x/y.service",
        ] {
            assert!(Service::parse(invalid).is_none(), "{invalid:?}");
        }
    }

    #[test]
    fn the_default_service_is_named_after_the_install() {
        let home = tempfile::tempdir().expect("temporary directory");
        let fresh = Service::of_install(Some(home.path()));
        fs::create_dir_all(home.path().join(".claude/session-board")).expect("old install");
        let old = ServerControl::from_lookup(|_| None, Some(home.path())).expect("valid");

        assert_eq!(fresh.name(), "agent-board.service");
        assert_eq!(old, ServerControl::Unit(service("session-board.service")));
    }

    #[test]
    fn old_names_of_the_settings_decide_too() {
        assert_eq!(
            control(&[("SESSION_BOARD_PORT", "8080")]),
            ServerControl::Manual
        );
        assert_eq!(
            control(&[
                ("SESSION_BOARD_STATE", "/srv/board"),
                ("SESSION_BOARD_SERVICE", "board-test.service"),
            ]),
            ServerControl::Unit(service("board-test.service"))
        );
    }

    struct StandIn {
        dir: tempfile::TempDir,
    }

    impl StandIn {
        fn new(status: i32, stderr: &str) -> Self {
            let dir = tempfile::tempdir().expect("temporary directory");
            fs::write(dir.path().join("stderr.txt"), stderr).expect("stderr text");
            let script = format!(
                "#!/bin/sh\n\
                 here=$(dirname \"$0\")\n\
                 echo \"$*\" >> \"$here/calls.log\"\n\
                 cat \"$here/stderr.txt\" >&2\n\
                 exit {status}\n"
            );
            let program = dir.path().join("systemctl");
            fs::write(&program, script).expect("script");
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).expect("executable");
            Self { dir }
        }

        fn systemctl(&self) -> Systemctl {
            Systemctl::new(self.dir.path().join("systemctl"))
        }

        fn calls(&self) -> Vec<String> {
            fs::read_to_string(self.dir.path().join("calls.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }

    #[test]
    fn each_method_runs_its_user_command() {
        let stand_in = StandIn::new(0, "");
        let systemctl = stand_in.systemctl();
        let unit = service("x.service");
        systemctl.start(&unit).expect("start");
        systemctl.restart(&unit).expect("restart");
        systemctl.enable(&unit).expect("enable");
        systemctl.stop(&unit).expect("stop");
        systemctl.disable(&unit).expect("disable");
        systemctl.daemon_reload().expect("daemon-reload");
        systemctl.show_environment().expect("show-environment");
        assert!(systemctl.is_active(&unit).expect("is-active"));
        assert!(systemctl.is_enabled(&unit).expect("is-enabled"));
        assert_eq!(
            stand_in.calls(),
            [
                "--user start x.service",
                "--user restart x.service",
                "--user enable x.service",
                "--user stop x.service",
                "--user disable x.service",
                "--user daemon-reload",
                "--user show-environment",
                "--user is-active --quiet x.service",
                "--user is-enabled --quiet x.service",
            ]
        );
    }

    #[test]
    fn probes_report_any_failing_status_as_false() {
        let stand_in = StandIn::new(3, "inactive\n");
        let systemctl = stand_in.systemctl();
        let unit = service("x.service");
        assert!(!systemctl.is_active(&unit).expect("is-active"));
        assert!(!systemctl.is_enabled(&unit).expect("is-enabled"));
    }

    #[test]
    fn failed_command_reports_the_last_stderr_line() {
        let stand_in = StandIn::new(1, "first\n  Unit x.service not found.  \n\n");
        let error = stand_in
            .systemctl()
            .start(&service("x.service"))
            .expect_err("failing start");
        assert!(matches!(error, SystemctlError::Failed { .. }));
        assert_eq!(error.to_string(), "Unit x.service not found.");
        assert_eq!(error.command(), Some("start x.service"));
    }

    #[test]
    fn failed_command_without_stderr_reports_the_status() {
        let stand_in = StandIn::new(4, "");
        let error = stand_in
            .systemctl()
            .daemon_reload()
            .expect_err("failing daemon-reload");
        assert_eq!(error.to_string(), "systemctl exited with status 4");
        assert_eq!(error.command(), Some("daemon-reload"));
    }

    #[test]
    fn missing_program_is_not_runnable() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let program = dir.path().join("absent");
        let error = Systemctl::new(&program)
            .start(&service("x.service"))
            .expect_err("missing program");
        assert!(matches!(error, SystemctlError::NotRunnable { .. }));
        assert!(
            error
                .to_string()
                .starts_with(&format!("cannot run {}: ", program.display()))
        );
        assert_eq!(error.command(), None);
        assert!(
            Systemctl::new(&program)
                .is_active(&service("x.service"))
                .is_err()
        );
    }

    #[test]
    fn default_systemctl_is_found_on_the_path() {
        assert_eq!(Systemctl::default(), Systemctl::new(Path::new("systemctl")));
    }
}
