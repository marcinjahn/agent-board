//! One call of `git`, with the environment and the switches that every call has.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use super::{ReadFailure, UserConfiguration};

const ENVIRONMENT: [(&str, &str); 8] = [
    ("LC_ALL", "C"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_ATTR_NOSYSTEM", "1"),
    ("GIT_OPTIONAL_LOCKS", "0"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_NO_LAZY_FETCH", "1"),
    ("GIT_LITERAL_PATHSPECS", "1"),
];

/// They hold no program back that the neutral directory would let run; they are there for the
/// calls that look at the repository itself.
const SWITCHES: [&str; 7] = [
    "--no-pager",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "credential.helper=",
];

/// The `git` that is run, and its bounds.
#[derive(Debug)]
pub(super) struct Git {
    pub program: OsString,
    pub call_limit: Duration,
    pub output_limit: u64,
}

/// What `git` is asked, and where.
pub(super) struct Call {
    directory: PathBuf,
    options: Vec<OsString>,
    environment: Vec<(&'static str, OsString)>,
    with_user_configuration: bool,
    arguments: Vec<OsString>,
    input: Option<Vec<u8>>,
    output_limit: Option<u64>,
}

impl Call {
    pub fn new(directory: &Path) -> Self {
        Self {
            directory: directory.to_owned(),
            options: Vec::new(),
            environment: Vec::new(),
            with_user_configuration: false,
            arguments: Vec::new(),
            input: None,
            output_limit: None,
        }
    }

    /// With `input` as its standard input, which is closed otherwise.
    pub fn input(mut self, input: Vec<u8>) -> Self {
        self.input = Some(input);
        self
    }

    /// With another bound of its output than calls have.
    pub fn print_up_to(mut self, limit: u64) -> Self {
        self.output_limit = Some(limit);
        self
    }

    /// With the setting `name=value`.
    pub fn setting(self, setting: impl Into<OsString>) -> Self {
        self.option("-c").option(setting)
    }

    /// With an option that stands before the name of the command.
    pub fn option(mut self, option: impl Into<OsString>) -> Self {
        self.options.push(option.into());
        self
    }

    pub fn variable(mut self, name: &'static str, value: impl Into<OsString>) -> Self {
        self.environment.push((name, value.into()));
        self
    }

    /// With the user's own configuration, which every other call goes without.
    pub fn with_user_configuration(mut self, configuration: &UserConfiguration) -> Self {
        self.with_user_configuration = true;
        for (name, directory) in [
            ("HOME", &configuration.home),
            ("XDG_CONFIG_HOME", &configuration.config_home),
        ] {
            if let Some(directory) = directory {
                self = self.variable(name, directory);
            }
        }
        self
    }

    pub fn arguments(mut self, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> Self {
        self.arguments.extend(
            arguments
                .into_iter()
                .map(|argument| argument.as_ref().into()),
        );
        self
    }
}

impl Git {
    /// What `git` prints for `call`, if it ends well.
    pub async fn read(&self, call: Call) -> Result<Vec<u8>, ReadFailure> {
        let (status, output) = self.run(call).await?;
        if status.success() {
            Ok(output)
        } else {
            Err(ReadFailure::Failed(status))
        }
    }

    /// As [`Git::read`], for a command that ends with 1 to say that there is none.
    pub async fn read_or_none(&self, call: Call) -> Result<Option<Vec<u8>>, ReadFailure> {
        let (status, output) = self.run(call).await?;
        match status.code() {
            Some(0) => Ok(Some(output)),
            Some(1) => Ok(None),
            _ => Err(ReadFailure::Failed(status)),
        }
    }

    async fn run(&self, call: Call) -> Result<(ExitStatus, Vec<u8>), ReadFailure> {
        let mut command = Command::new(&self.program);
        command.env_clear().envs(ENVIRONMENT);
        if let Some(search_path) = std::env::var_os("PATH") {
            command.env("PATH", search_path);
        }
        if call.with_user_configuration {
            command.env_remove("GIT_CONFIG_GLOBAL");
        }
        let mut child = command
            .envs(call.environment)
            .args(SWITCHES)
            .args(call.options)
            .arg("-C")
            .arg(call.directory)
            .args(call.arguments)
            .stdin(if call.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| ReadFailure::NotStarted(error.kind()))?;
        let limit = call.output_limit.unwrap_or(self.output_limit);
        let input = child.stdin.take().zip(call.input);
        let write = async move {
            if let Some((mut stdin, input)) = input {
                // It fails for a program that has ended, whose status tells more.
                let _ = stdin.write_all(&input).await;
            }
        };
        let stdout = child.stdout.take();
        let read = async move {
            let mut output = Vec::new();
            if let Some(stdout) = stdout {
                stdout
                    .take(limit + 1)
                    .read_to_end(&mut output)
                    .await
                    .map_err(|_| ReadFailure::CannotBeRead)?;
            }
            Ok(output)
        };
        let ended = tokio::time::timeout(self.call_limit, async {
            let ((), output) = tokio::join!(write, read);
            let output = output?;
            if u64::try_from(output.len()).map_or(true, |length| length > limit) {
                return Err(ReadFailure::CannotBeRead);
            }
            let status = child.wait().await.map_err(|_| ReadFailure::CannotBeRead)?;
            Ok((status, output))
        })
        .await
        .unwrap_or(Err(ReadFailure::TimedOut));
        if ended.is_err() {
            // Waits for the killed program, so that none is left behind. It fails only for a
            // program that has ended already.
            let _ = child.kill().await;
        }
        ended
    }
}
