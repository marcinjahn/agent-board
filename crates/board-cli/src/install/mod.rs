//! The `install` command's logic: running the board as the user's service from this checkout, and
//! taking out what earlier versions put into the user's Claude setup.
//!
//! Every function takes an [`InstallContext`] instead of reading the process
//! environment, so the whole module can be exercised against temporary directories.

pub mod deploy_watch;
pub mod prerequisites;
pub mod service;
pub mod service_files;
pub mod settings;
pub mod skill_link;
#[cfg(test)]
mod test_support;
mod text_file;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use board_session_host::socket_dir::SocketDirectory;
use thiserror::Error;

use crate::checkout::Checkout;
use crate::env_file;
use crate::running_sessions::{self, SessionsNotEnded};
use crate::service::{Service, Systemctl, SystemctlError};
use board_core::config::Endpoint;
use settings::Hook;

/// How `deploy-watch`'s test support names the board's test support: through the `board` skill
/// link, beside `deploy-watch`'s own directory.
const DEPLOY_WATCH_FIXTURE_IMPORT: &str =
    r#"HERE.parent.parent / "board" / "tests" / "support.py""#;
const INSTALLED_BINARY: &str = "agent-board";
const INSTALLED_BINARY_DIR: &str = ".bin";

/// What to tell the user once `install` has succeeded: an earlier version needs what this one
/// takes out, and only its own `install` puts that back.
pub const GOING_BACK: &str = "To go back to an earlier version: end every session, put this \
     checkout back to the earlier commit first, build it with scripts/build, and run that build's \
     `.bin/agent-board install` (`.bin/session-board install` if it predates the name \
     agent-board), which puts the hooks and the skill link back.";

/// The locations `install` works on.
#[derive(Debug, Clone)]
pub struct InstallContext {
    /// The user's home directory.
    pub home: PathBuf,
    /// The root of this repository's checkout.
    pub repo_root: PathBuf,
    /// The directory holding the board's state.
    pub state_dir: PathBuf,
    /// The port the board server listens on.
    pub port: u16,
    /// The directory holding the control sockets of the running sessions.
    pub socket_dir: SocketDirectory,
    /// The directory that holds per-user configuration, `$XDG_CONFIG_HOME` or `~/.config`.
    pub config_home: PathBuf,
    /// Runs `systemctl --user`.
    pub systemctl: Systemctl,
    /// Whether `install` runs inside an agent cage.
    pub in_cage: bool,
}

impl InstallContext {
    /// The context for the installed binary `exe` of a checkout. `config_home` is the value of
    /// `XDG_CONFIG_HOME`; anything but an absolute path counts as unset.
    ///
    /// # Errors
    ///
    /// Fails inside a cage, when `home` or `socket_dir` is unknown, or when `exe` is not
    /// `<checkout>/.bin/agent-board` of a built checkout.
    pub fn for_binary(
        exe: &Path,
        home: Option<PathBuf>,
        endpoint: Endpoint,
        config_home: Option<PathBuf>,
        socket_dir: Option<SocketDirectory>,
        in_cage: bool,
    ) -> Result<Self, InstallError> {
        refuse_in_cage(in_cage)?;
        let home = home.ok_or(InstallError::UnknownHome)?;
        let config_home =
            env_file::config_home(config_home, Some(&home)).ok_or(InstallError::UnknownHome)?;
        Ok(Self {
            repo_root: locate_checkout(exe)?,
            state_dir: endpoint.state_dir,
            port: endpoint.port,
            socket_dir: socket_dir.ok_or(InstallError::UnknownRuntimeDirectory)?,
            config_home,
            systemctl: Systemctl::default(),
            home,
            in_cage,
        })
    }

    /// The board service `install` sets up.
    #[must_use]
    pub fn service(&self) -> Service {
        Service::of_install(Some(&self.home))
    }

    /// The systemd user unit of the board service.
    #[must_use]
    pub fn unit_path(&self) -> PathBuf {
        self.config_home
            .join("systemd")
            .join("user")
            .join(self.service().name())
    }

    /// The environment file the board service reads its settings from.
    #[must_use]
    pub fn env_file_path(&self) -> PathBuf {
        env_file::path(&self.config_home, Some(&self.home))
    }

    /// The directory holding the user's Claude configuration.
    #[must_use]
    pub fn claude_dir(&self) -> PathBuf {
        self.home.join(".claude")
    }

    /// The directory the skill loader scans for skills.
    #[must_use]
    pub fn skills_dir(&self) -> PathBuf {
        self.claude_dir().join("skills")
    }

    /// Where an earlier `install` linked the checkout as the `board` skill.
    #[must_use]
    pub fn skill_link(&self) -> PathBuf {
        self.skills_dir().join("board")
    }

    /// The Claude Code user settings file.
    #[must_use]
    pub fn settings_path(&self) -> PathBuf {
        self.claude_dir().join("settings.json")
    }

    /// The test support of the `deploy-watch` skill.
    #[must_use]
    pub fn deploy_watch_test_support_path(&self) -> PathBuf {
        self.skills_dir()
            .join("deploy-watch")
            .join("tests")
            .join("support.py")
    }

    /// The Python fixture that starts the board for tests outside this repository.
    #[must_use]
    pub fn python_fixture_path(&self) -> PathBuf {
        self.repo_root.join("tests").join("support.py")
    }
}

fn refuse_in_cage(in_cage: bool) -> Result<(), InstallError> {
    if in_cage {
        Err(InstallError::InCage)
    } else {
        Ok(())
    }
}

/// The checkout that `exe` is the installed binary of, `exe` being
/// `<checkout>/.bin/agent-board`.
fn locate_checkout(exe: &Path) -> Result<PathBuf, InstallError> {
    let exe = fs::canonicalize(exe).map_err(InstallError::io("resolve", exe))?;
    let checkout = Checkout::of_binary(&exe);
    let is_checkout = exe.file_name().is_some_and(|name| name == INSTALLED_BINARY)
        && exe
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|name| name == INSTALLED_BINARY_DIR)
        && checkout.root().join("Cargo.toml").is_file()
        && checkout.root().join("crates/board-cli").is_dir()
        && checkout.agent_board().is_file();
    if is_checkout {
        Ok(checkout.root().to_path_buf())
    } else {
        Err(InstallError::NotInstalledBinary)
    }
}

/// One part of `install`.
type Step = fn(&InstallContext) -> Result<Vec<Action>, InstallError>;

/// Checks that no session runs, then runs every `install` step in order, stopping at the first
/// error, and returns what each step did.
///
/// # Errors
///
/// Fails inside a cage or while a session runs, before touching anything, and otherwise with the
/// first failing step's error; the steps before it stay done.
pub fn run(ctx: &InstallContext) -> Result<Vec<Action>, InstallError> {
    let mut actions = Vec::new();
    run_reporting(ctx, |action| actions.push(action.clone()))?;
    Ok(actions)
}

/// Like [`run`], but hands each action to `report` as soon as its step is done, so that a
/// caller can show the work completed before a later step fails.
///
/// # Errors
///
/// As [`run`].
pub fn run_reporting(
    ctx: &InstallContext,
    mut report: impl FnMut(&Action),
) -> Result<(), InstallError> {
    refuse_in_cage(ctx.in_cage)?;
    // Sessions run this binary and the hooks that the steps remove.
    running_sessions::require_none(&ctx.socket_dir)?;
    // The `deploy-watch` test support may still load the board's through the skill link, so it is
    // repointed before the link goes.
    let steps: [Step; 6] = [
        prerequisites::check,
        deploy_watch::repoint_test_support,
        settings::remove_hooks,
        skill_link::remove,
        service_files::install,
        service::start,
    ];
    for step in steps {
        for action in step(ctx)? {
            report(&action);
        }
    }
    Ok(())
}

/// One thing `install` did, or found already done. Displays as one report line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// The user's systemd answers `systemctl --user`.
    SystemdUserAvailable,
    /// A board hook was taken out of the settings.
    HookRemoved {
        hook: Hook,
        path: PathBuf,
        command: String,
    },
    /// The settings hold none of the board's hooks.
    NoHooksToRemove { path: PathBuf },
    /// The link that made this checkout the `board` skill was removed.
    SkillLinkRemoved { link: PathBuf, repo_root: PathBuf },
    /// There is nothing where the `board` skill link was.
    SkillLinkAbsent { link: PathBuf },
    /// What is at the `board` skill's path is no link to this checkout and was left alone.
    SkillLinkLeft { link: PathBuf, repo_root: PathBuf },
    /// The `deploy-watch` test support now loads the Python fixture by its absolute path.
    DeployWatchRepointed { path: PathBuf, fixture: PathBuf },
    /// The `deploy-watch` test support already loads the Python fixture by its absolute path.
    DeployWatchAlreadyRepointed { path: PathBuf, fixture: PathBuf },
    /// The `deploy-watch` test support loads no board test support.
    DeployWatchNoFixtureImport { path: PathBuf },
    /// There is no `deploy-watch` skill.
    DeployWatchMissing { path: PathBuf },
    /// The board service's unit was written for the first time.
    UnitWritten { path: PathBuf },
    /// The board service's unit differed and was rewritten.
    UnitUpdated { path: PathBuf },
    /// The board service's unit already had the text `install` writes.
    UnitUnchanged { path: PathBuf },
    /// The board service's environment file was created with its default text.
    EnvFileCreated { path: PathBuf },
    /// The board service's environment file exists and was left alone.
    EnvFileKept { path: PathBuf },
    /// The board service was already enabled.
    ServiceAlreadyEnabled { unit: Service },
    /// The board service was enabled, so it starts with the user's session.
    ServiceEnabled { unit: Service },
    /// A board server that the service does not run was stopped, to free the port and the state
    /// directory for the service.
    ForeignServerStopped { port: u16 },
    /// The running board service was restarted and its server answers.
    ServiceRestarted { unit: Service, port: u16 },
    /// The board service was started and its server answers.
    ServiceStarted { unit: Service, port: u16 },
}

impl fmt::Display for Action {
    #[allow(
        clippy::too_many_lines,
        reason = "one report line per action, with nothing to share between them"
    )]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SystemdUserAvailable => write!(f, "systemd user services are available"),
            Self::HookRemoved {
                hook,
                path,
                command,
            } => write!(
                f,
                "removed the {hook} hook from {}: {command}",
                path.display()
            ),
            Self::NoHooksToRemove { path } => {
                write!(f, "no board hooks to remove in {}", path.display())
            }
            Self::SkillLinkRemoved { link, repo_root } => write!(
                f,
                "removed the board skill link {} to {}",
                link.display(),
                repo_root.display()
            ),
            Self::SkillLinkAbsent { link } => {
                write!(f, "no board skill link to remove at {}", link.display())
            }
            Self::SkillLinkLeft { link, repo_root } => write!(
                f,
                "left {} as it is: it is not a link to {}",
                link.display(),
                repo_root.display()
            ),
            Self::DeployWatchRepointed { path, fixture } => write!(
                f,
                "updated {} to load the board's Python fixture {}",
                path.display(),
                fixture.display()
            ),
            Self::DeployWatchAlreadyRepointed { path, fixture } => write!(
                f,
                "{} already loads the board's Python fixture {}",
                path.display(),
                fixture.display()
            ),
            Self::DeployWatchNoFixtureImport { path } => write!(
                f,
                "{} loads no board test support to update; nothing changed",
                path.display()
            ),
            Self::DeployWatchMissing { path } => {
                write!(f, "no deploy-watch skill at {}; skipped", path.display())
            }
            Self::UnitWritten { path } => {
                write!(f, "wrote the board service unit {}", path.display())
            }
            Self::UnitUpdated { path } => {
                write!(f, "updated the board service unit {}", path.display())
            }
            Self::UnitUnchanged { path } => {
                write!(f, "the board service unit {} is up to date", path.display())
            }
            Self::EnvFileCreated { path } => write!(
                f,
                "created the board service's environment file {}",
                path.display()
            ),
            Self::EnvFileKept { path } => write!(
                f,
                "kept the board service's environment file {} as it is",
                path.display()
            ),
            Self::ServiceAlreadyEnabled { unit } => write!(f, "{unit} is already enabled"),
            Self::ServiceEnabled { unit } => {
                write!(f, "enabled {unit}, so it starts with your user session")
            }
            Self::ForeignServerStopped { port } => write!(
                f,
                "stopped the board server on port {port}, which the service does not run"
            ),
            Self::ServiceRestarted { unit, port } => write!(
                f,
                "restarted {unit}; the board answers at http://127.0.0.1:{port}/"
            ),
            Self::ServiceStarted { unit, port } => write!(
                f,
                "started {unit}; the board answers at http://127.0.0.1:{port}/"
            ),
        }
    }
}

/// Why `install` stopped.
#[derive(Debug, Error)]
pub enum InstallError {
    #[error("failed to {operation} {}: {source}", path.display())]
    Io {
        operation: &'static str,
        path: PathBuf,
        source: io::Error,
    },

    #[error(
        "install runs on the host, not inside a cage: it edits your Claude Code settings, \
         which a cage cannot change"
    )]
    InCage,

    #[error("the home directory is unknown")]
    UnknownHome,

    #[error("$XDG_RUNTIME_DIR is not set, and the sessions' control sockets live there")]
    UnknownRuntimeDirectory,

    #[error(transparent)]
    Sessions(#[from] SessionsNotEnded),

    #[error(
        "install must be run as the installed binary of a board checkout \
         (<checkout>/.bin/agent-board); run scripts/build first"
    )]
    NotInstalledBinary,

    #[error("{} is not valid JSON, so it was left as it is: {source}", path.display())]
    SettingsInvalid {
        path: PathBuf,
        source: serde_json::Error,
    },

    #[error(
        "the board's Python fixture path {} is not valid UTF-8, so deploy-watch cannot load it",
        path.display()
    )]
    FixturePathNotUtf8 { path: PathBuf },

    #[error(
        "systemd user services are not available ({detail}); the board server runs as a systemd \
         user service, so install systemd and make sure `systemctl --user` works in your \
         session, then run install again"
    )]
    SystemdUserUnavailable { detail: String },

    #[error(
        "the path {} cannot be written into a systemd unit (it contains whitespace, a quote, \
         a backslash or a control character); move the checkout or the configuration home to a \
         plain path",
        path.display()
    )]
    UnitPath { path: PathBuf },

    #[error("failed to stop the board server on port {port}: {source}")]
    Shutdown { port: u16, source: ureq::Error },

    #[error(
        "the board server on port {port} still answers {limit} s after it was asked to stop; \
         stop it, then run install again",
        limit = service::STOP_LIMIT.as_secs()
    )]
    ServerDidNotStop { port: u16 },

    #[error(
        "a board server still holds the state directory {}; stop it, then run install again",
        state_dir.display()
    )]
    StateDirLocked { state_dir: PathBuf },

    #[error("`systemctl --user {command}` failed: {source}")]
    Systemctl {
        command: String,
        source: SystemctlError,
    },

    #[error(
        "{unit} was started, but no board server answers on port {port} after {limit} s; see \
         `journalctl --user -u {unit}`",
        limit = service::START_LIMIT.as_secs()
    )]
    ServiceNotAnswering { unit: Service, port: u16 },
}

impl InstallError {
    pub(crate) fn io(operation: &'static str, path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io {
            operation,
            path,
            source,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::os::unix::net::UnixListener;

    use super::*;
    use test_support::{
        Fixture, OLD_COMMAND, OnShutdown, StubServer, backdate, modified, unused_port,
    };

    fn endpoint(port: u16) -> Endpoint {
        Endpoint {
            state_dir: PathBuf::from("/srv/board-state"),
            port,
        }
    }

    fn context_for(
        fixture: &Fixture,
        config_home: Option<&str>,
    ) -> Result<InstallContext, InstallError> {
        InstallContext::for_binary(
            &fixture.installed_binary(),
            Some(fixture.ctx.home.clone()),
            endpoint(4),
            config_home.map(PathBuf::from),
            Some(fixture.ctx.socket_dir.clone()),
            false,
        )
    }

    /// Every file and link below `directory`, with its content or target.
    fn contents_below(directory: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut contents = BTreeMap::new();
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let metadata = fs::symlink_metadata(&path).unwrap();
            if metadata.is_dir() {
                contents.insert(path.clone(), Vec::new());
                contents.extend(contents_below(&path));
            } else if metadata.is_symlink() {
                let target = fs::read_link(&path).unwrap();
                contents.insert(path, target.into_os_string().into_encoded_bytes());
            } else if metadata.is_file() {
                let content = fs::read(&path).unwrap();
                contents.insert(path, content);
            }
        }
        contents
    }

    #[test]
    fn the_checkout_is_found_from_its_installed_binary() {
        let fixture = Fixture::bare(unused_port());

        let context = context_for(&fixture, None).unwrap();

        assert_eq!(context.repo_root, fixture.ctx.repo_root);
        assert_eq!(context.home, fixture.ctx.home);
        assert_eq!(context.port, 4);
        assert_eq!(context.state_dir, PathBuf::from("/srv/board-state"));
        assert_eq!(context.systemctl, Systemctl::default());
    }

    #[test]
    fn an_absolute_config_home_is_used_and_anything_else_falls_back_to_the_home() {
        let fixture = Fixture::bare(unused_port());
        let fallback = fixture.ctx.home.join(".config");

        let context = context_for(&fixture, Some("/xdg/config")).unwrap();
        assert_eq!(context.config_home, PathBuf::from("/xdg/config"));
        assert_eq!(
            context.unit_path(),
            PathBuf::from("/xdg/config/systemd/user/agent-board.service")
        );
        assert_eq!(
            context.env_file_path(),
            PathBuf::from("/xdg/config/agent-board/agent-board.env")
        );

        for unusable in [None, Some(""), Some("relative/config")] {
            let context = context_for(&fixture, unusable).unwrap();
            assert_eq!(context.config_home, fallback, "{unusable:?}");
        }
    }

    #[test]
    fn a_binary_that_is_not_an_installed_one_is_refused() {
        let fixture = Fixture::bare(unused_port());
        let elsewhere = fixture.ctx.repo_root.join("bin/agent-board");
        let incomplete = fixture.ctx.repo_root.join("bin/other");
        fs::copy(&elsewhere, &incomplete).unwrap();
        let home = Some(fixture.ctx.home.clone());

        for exe in [&elsewhere, &incomplete] {
            let error = InstallContext::for_binary(
                exe,
                home.clone(),
                endpoint(4),
                None,
                Some(fixture.ctx.socket_dir.clone()),
                false,
            )
            .unwrap_err();
            assert!(matches!(error, InstallError::NotInstalledBinary), "{error}");
        }

        let manifest = fixture.ctx.repo_root.join("Cargo.toml");
        let crate_dir = fixture.ctx.repo_root.join("crates/board-cli");
        fs::remove_file(&manifest).unwrap();
        let without_manifest = context_for(&fixture, None).unwrap_err();
        fs::write(&manifest, "").unwrap();
        fs::remove_dir(&crate_dir).unwrap();
        let without_crate = context_for(&fixture, None).unwrap_err();

        for error in [without_manifest, without_crate] {
            assert!(matches!(error, InstallError::NotInstalledBinary), "{error}");
            assert_eq!(
                error.to_string(),
                "install must be run as the installed binary of a board checkout \
                 (<checkout>/.bin/agent-board); run scripts/build first"
            );
        }
    }

    #[test]
    fn an_unknown_runtime_directory_is_refused() {
        let fixture = Fixture::bare(unused_port());

        let error = InstallContext::for_binary(
            &fixture.installed_binary(),
            Some(fixture.ctx.home.clone()),
            endpoint(4),
            None,
            None,
            false,
        )
        .unwrap_err();

        assert!(
            matches!(error, InstallError::UnknownRuntimeDirectory),
            "{error}"
        );
    }

    #[test]
    fn a_running_session_refuses_the_run_and_every_file_stays_as_it_is() {
        let fixture = Fixture::prepared(unused_port());
        let socket_dir = &fixture.ctx.socket_dir;
        socket_dir.ensure().unwrap();
        let name = "api".parse().unwrap();
        let claim = socket_dir.claim(&name).unwrap();
        let _socket = UnixListener::bind(socket_dir.socket_path(&name)).unwrap();
        let before = contents_below(fixture.root());

        let error = run(&fixture.ctx).unwrap_err();

        assert!(matches!(error, InstallError::Sessions(_)), "{error}");
        assert_eq!(
            error.to_string(),
            "sessions are still running, so nothing was changed:\n  api: not answering\n\
             End each with `agent-board kill <name>`; one that does not answer with \
             `agent-board kill --force <name>`."
        );
        assert_eq!(contents_below(fixture.root()), before);
        assert_eq!(fixture.systemctl_calls(), Vec::<String>::new());
        claim.release().unwrap();
    }

    #[test]
    fn an_unknown_home_is_refused() {
        let fixture = Fixture::bare(unused_port());

        let error = InstallContext::for_binary(
            &fixture.installed_binary(),
            None,
            endpoint(4),
            None,
            None,
            false,
        )
        .unwrap_err();

        assert!(matches!(error, InstallError::UnknownHome), "{error}");
    }

    #[test]
    fn a_cage_is_refused_before_anything_else() {
        let error = InstallContext::for_binary(
            Path::new("/nonexistent"),
            None,
            endpoint(4),
            None,
            None,
            true,
        )
        .unwrap_err();
        assert!(matches!(error, InstallError::InCage), "{error}");
        assert_eq!(
            error.to_string(),
            "install runs on the host, not inside a cage: it edits your Claude Code settings, \
             which a cage cannot change"
        );

        let mut fixture = Fixture::prepared(unused_port());
        fixture.ctx.in_cage = true;
        let settings = fixture.settings();
        let deploy_watch = fixture.deploy_watch();

        let error = run(&fixture.ctx).unwrap_err();

        assert!(matches!(error, InstallError::InCage), "{error}");
        assert!(fs::symlink_metadata(fixture.ctx.skill_link()).is_err());
        assert!(!fixture.ctx.config_home.exists());
        assert_eq!(fixture.systemctl_calls(), Vec::<String>::new());
        assert_eq!(fixture.settings(), settings);
        assert_eq!(fixture.deploy_watch(), deploy_watch);
    }

    #[test]
    fn every_step_runs_in_order_and_a_second_run_finds_nothing_to_remove() {
        let port = unused_port();
        let fixture = Fixture::prepared(port);
        let _unit_server = StubServer::start_when(fixture.active_marker(), port, OnShutdown::Exit);
        let ctx = &fixture.ctx;
        fs::create_dir_all(ctx.skills_dir()).unwrap();
        symlink(&ctx.repo_root, ctx.skill_link()).unwrap();
        let unit = ctx.service();
        let link = ctx.skill_link().display().to_string();
        let repo_root = ctx.repo_root.display().to_string();
        let settings = ctx.settings_path().display().to_string();
        let deploy_watch = ctx.deploy_watch_test_support_path().display().to_string();
        let python_fixture = ctx.python_fixture_path().display().to_string();
        let unit_file = ctx.unit_path().display().to_string();
        let env_file = ctx.env_file_path().display().to_string();

        let lines: Vec<String> = run(ctx).unwrap().iter().map(ToString::to_string).collect();

        assert_eq!(
            lines,
            [
                "systemd user services are available".to_owned(),
                format!(
                    "updated {deploy_watch} to load the board's Python fixture {python_fixture}"
                ),
                format!("removed the relink hook from {settings}: {OLD_COMMAND} relink"),
                format!("removed the ended hook from {settings}: {OLD_COMMAND} ended"),
                format!("removed the board skill link {link} to {repo_root}"),
                format!("wrote the board service unit {unit_file}"),
                format!("created the board service's environment file {env_file}"),
                format!("enabled {unit}, so it starts with your user session"),
                format!("started {unit}; the board answers at http://127.0.0.1:{port}/"),
            ]
        );
        let settings_after = fixture.settings();

        let lines: Vec<String> = run(ctx).unwrap().iter().map(ToString::to_string).collect();

        assert_eq!(
            lines,
            [
                "systemd user services are available".to_owned(),
                format!("{deploy_watch} already loads the board's Python fixture {python_fixture}"),
                format!("no board hooks to remove in {settings}"),
                format!("no board skill link to remove at {link}"),
                format!("the board service unit {unit_file} is up to date"),
                format!("kept the board service's environment file {env_file} as it is"),
                format!("{unit} is already enabled"),
                format!("restarted {unit}; the board answers at http://127.0.0.1:{port}/"),
            ]
        );
        assert_eq!(fixture.settings(), settings_after);
    }

    #[test]
    fn a_deploy_hub_skill_naming_the_old_command_is_left_alone() {
        let port = unused_port();
        let fixture = Fixture::prepared(port);
        let _unit_server = StubServer::start_when(fixture.active_marker(), port, OnShutdown::Exit);
        let skill = fixture.ctx.skills_dir().join("deploy-hub").join("notes.md");
        let text = format!("Deploy hub.\n\nRun `{OLD_COMMAND} show`.\n");
        fs::create_dir_all(skill.parent().unwrap()).unwrap();
        fs::write(&skill, &text).unwrap();
        let past = backdate(&skill);

        let actions = run(&fixture.ctx).unwrap();

        assert_eq!(fs::read(&skill).unwrap(), text.as_bytes());
        assert_eq!(modified(&skill), past);
        for action in actions {
            let line = action.to_string();
            assert!(!line.contains("deploy-hub"), "{line}");
        }
    }

    #[test]
    fn the_first_failing_step_stops_the_run_and_earlier_steps_are_reported() {
        let fixture = Fixture::bare(unused_port());
        fixture.write_settings("{");
        let mut reported = Vec::new();

        let error =
            run_reporting(&fixture.ctx, |action| reported.push(action.to_string())).unwrap_err();

        assert!(
            matches!(error, InstallError::SettingsInvalid { .. }),
            "{error}"
        );
        assert_eq!(reported.len(), 2);
        assert!(
            reported[1].starts_with("no deploy-watch skill "),
            "{reported:?}"
        );
        assert!(!fixture.ctx.unit_path().exists());
    }
}
