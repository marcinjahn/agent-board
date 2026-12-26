//! One run of the program that reports the usage, as a transient unit of the user manager.
//!
//! A run may be renewing a login, and one that is cut short can lose it. So the run lives outside
//! the board's own unit, under a name that only one run can have at a time, and nothing here ends
//! it: only the unit's own time limit does.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;

use board_desktop::user_manager::find_program_in;
use jiff::Timestamp;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::{Child, Command};

use super::reading::{self, Reading, ReadingFailure};

const MAX_OUTPUT_BYTES: usize = 1_000_000;

const CLIENT_OPTIONS: [&str; 7] = [
    "--user",
    "--quiet",
    "--collect",
    "--pipe",
    "--wait",
    "--service-type=exec",
    "--expand-environment=no",
];

/// The time a run has, after which it is asked to end with the signal that the program handles,
/// long before it is killed. The user manager may hold the two variables from elsewhere, and they
/// would point the program at other logins than the user's.
const UNIT_PROPERTIES: [&str; 4] = [
    "RuntimeMaxSec=900",
    "KillSignal=SIGINT",
    "TimeoutStopSec=240",
    "UnsetEnvironment=CLAUDE_CONFIG_DIR CLAUDE_SECURESTORAGE_CONFIG_DIR",
];

/// How the board runs the program that reports the usage.
#[derive(Clone)]
pub struct UsageRunSettings {
    /// The `systemd-run` that starts a run: a name to look up on the server's `PATH`, or an
    /// absolute path.
    pub systemd_run: String,
    /// The `systemctl` that tells whether a run is alive, given as `systemd_run` is.
    pub systemctl: String,
    /// The name of the unit, without `.service`. All boards of a user share it, so that two of
    /// them never have a run at the same time.
    pub unit: String,
    /// How long a run is waited for (default 20 min), which is longer than the unit lets it live.
    pub patience: Duration,
    /// How long `systemctl` is waited for (default 10 s).
    pub question_patience: Duration,
    /// The `XDG_DATA_HOME` a run is given; the server's own by default.
    pub data_home: Option<OsString>,
    /// Tells the time a reading was taken.
    pub clock: Arc<dyn Fn() -> Timestamp + Send + Sync>,
}

impl Default for UsageRunSettings {
    fn default() -> Self {
        Self {
            systemd_run: "systemd-run".to_owned(),
            systemctl: "systemctl".to_owned(),
            unit: "agent-board-usage".to_owned(),
            patience: Duration::from_mins(20),
            question_patience: Duration::from_secs(10),
            data_home: std::env::var_os("XDG_DATA_HOME"),
            clock: Arc::new(Timestamp::now),
        }
    }
}

/// Why a run gave no reading. No reason holds a path or anything a program printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RunFailure {
    #[error("tool_not_found")]
    ToolNotFound,
    #[error("run_not_started")]
    RunNotStarted,
    #[error("too_much_output")]
    TooMuchOutput,
    #[error("took_too_long")]
    TookTooLong,
    #[error(transparent)]
    Reading(#[from] ReadingFailure),
}

/// What came of an attempt to run the program.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Outcome {
    Read(Reading),
    /// Another run is alive, perhaps one of an earlier server, so this one was refused.
    UnderWay,
    Failed(RunFailure),
}

/// Runs `tool`, a name or an absolute path, and reads its answer. Dropping the future abandons the
/// run without ending it.
pub(super) async fn run(
    settings: &UsageRunSettings,
    tool: &str,
    search_path: Option<&OsStr>,
) -> Outcome {
    let search_path = search_path.unwrap_or_default();
    // Checked before each run, as systemd writes the path of a program it cannot run to the
    // journal.
    let Some(tool) = find_program_in(search_path, tool).filter(|tool| tool.is_absolute()) else {
        return Outcome::Failed(RunFailure::ToolNotFound);
    };
    let Some(client) = find_program_in(search_path, &settings.systemd_run)
        .and_then(|systemd_run| start(settings, &systemd_run, &tool).ok())
    else {
        return Outcome::Failed(RunFailure::RunNotStarted);
    };
    // The run writes its answer to a pipe of the client's. A task of its own keeps reading it when
    // the wait below is over, so that the run does not fail at its next write.
    let ended = tokio::spawn(wait_for(client));
    let Ok(ended) = tokio::time::timeout(settings.patience, ended).await else {
        return Outcome::Failed(RunFailure::TookTooLong);
    };
    let Ok(Ended { status, output }) = ended else {
        return Outcome::Failed(ReadingFailure::NoAnswer.into());
    };
    let Output::Whole(output) = output else {
        return Outcome::Failed(RunFailure::TooMuchOutput);
    };
    match reading::read(&output) {
        Ok(reading) => Outcome::Read(reading),
        // A refused start prints nothing to standard output and ends with an error.
        Err(ReadingFailure::NoAnswer)
            if !status.is_some_and(|status| status.success())
                && is_alive(settings, search_path).await =>
        {
            Outcome::UnderWay
        }
        Err(failure) => Outcome::Failed(failure.into()),
    }
}

fn start(settings: &UsageRunSettings, systemd_run: &Path, tool: &Path) -> io::Result<Child> {
    let mut command = Command::new(systemd_run);
    command
        .args(CLIENT_OPTIONS)
        .arg(format!("--unit={}", settings.unit))
        .arg("--description=Agent board: usage reading")
        .args(UNIT_PROPERTIES.iter().flat_map(|property| ["-p", property]))
        .arg("--setenv=HOME");
    match &settings.data_home {
        Some(directory) => command
            .env("XDG_DATA_HOME", directory)
            .arg("--setenv=XDG_DATA_HOME"),
        None => command.env_remove("XDG_DATA_HOME"),
    };
    command
        .arg("--")
        .arg(tool)
        .args(["list", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        // The run is given this very file and may outlive the server, when a write to a pipe would
        // fail and could end it in the middle of renewing a login.
        .stderr(Stdio::null())
        // Ctrl+C in the terminal of a board is not meant for the run.
        .process_group(0)
        .spawn()
}

struct Ended {
    /// `None` when it could not be learned.
    status: Option<ExitStatus>,
    output: Output,
}

enum Output {
    Whole(Vec<u8>),
    TooMuch,
}

/// Waits for the client to end, reading its standard output to the end, as a full pipe would hold
/// up the run.
async fn wait_for(mut client: Child) -> Ended {
    let stdout = client.stdout.take();
    let (output, status) = tokio::join!(keep_up_to(MAX_OUTPUT_BYTES, stdout), client.wait());
    Ended {
        status: status.ok(),
        output,
    }
}

/// Reads `pipe` to its end and keeps what it gave if that is at most `limit` bytes.
async fn keep_up_to(limit: usize, pipe: Option<impl AsyncRead + Unpin>) -> Output {
    let Some(mut pipe) = pipe else {
        return Output::Whole(Vec::new());
    };
    let mut kept = Vec::new();
    let mut is_too_much = false;
    let mut buffer = vec![0; 8192];
    while let Ok(count @ 1..) = pipe.read(&mut buffer).await {
        if kept.len() + count > limit {
            is_too_much = true;
            kept = Vec::new();
        }
        if !is_too_much {
            kept.extend_from_slice(&buffer[..count]);
        }
    }
    if is_too_much {
        Output::TooMuch
    } else {
        Output::Whole(kept)
    }
}

/// Whether a run is alive under the unit's name, as far as `systemctl` says so clearly.
async fn is_alive(settings: &UsageRunSettings, search_path: &OsStr) -> bool {
    let Some(systemctl) = find_program_in(search_path, &settings.systemctl) else {
        return false;
    };
    let answer = ask(&systemctl, &settings.unit);
    match tokio::time::timeout(settings.question_patience, answer).await {
        Ok(Ok(answer)) => answer.status.success() && says_alive(&answer.stdout),
        Ok(Err(_)) | Err(_) => false,
    }
}

async fn ask(systemctl: &Path, unit: &str) -> io::Result<std::process::Output> {
    Command::new(systemctl)
        .args(["--user", "show"])
        .arg(format!("{unit}.service"))
        .args(["-p", "LoadState,ActiveState,SubState,MainPID"])
        .stdin(Stdio::null())
        .output()
        .await
}

fn says_alive(properties: &[u8]) -> bool {
    let properties = String::from_utf8_lossy(properties);
    let value = |name: &str| {
        properties
            .lines()
            .filter_map(|line| line.split_once('='))
            .find_map(|(key, value)| (key == name).then_some(value))
    };
    value("LoadState") == Some("loaded")
        && matches!(
            value("ActiveState"),
            Some("activating" | "active" | "deactivating")
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_are_started_with_the_real_programs_under_one_name() {
        let settings = UsageRunSettings::default();
        assert_eq!(settings.systemd_run, "systemd-run");
        assert_eq!(settings.systemctl, "systemctl");
        assert_eq!(settings.unit, "agent-board-usage");
        assert_eq!(settings.patience, Duration::from_mins(20));
    }

    #[test]
    fn a_run_is_alive_from_its_start_until_it_has_stopped() {
        for state in ["activating", "active", "deactivating"] {
            let answer = format!("MainPID=12\nLoadState=loaded\nActiveState={state}\nSubState=x\n");
            assert!(says_alive(answer.as_bytes()), "{state}");
        }
    }

    #[test]
    fn no_other_answer_counts_as_a_living_run() {
        for answer in [
            "",
            "active",
            "ActiveState=active\n",
            "LoadState=loaded\n",
            "LoadState=not-found\nActiveState=inactive\nSubState=dead\nMainPID=0\n",
            "LoadState=loaded\nActiveState=inactive\n",
            "LoadState=loaded\nActiveState=failed\n",
            "LoadState=masked\nActiveState=active\n",
        ] {
            assert!(!says_alive(answer.as_bytes()), "{answer:?}");
        }
    }

    #[tokio::test]
    async fn output_is_kept_up_to_the_limit_and_no_further() {
        let kept = async |limit| match keep_up_to(limit, Some(&b"12345"[..])).await {
            Output::Whole(bytes) => Some(bytes),
            Output::TooMuch => None,
        };
        assert_eq!(kept(5).await.as_deref(), Some(&b"12345"[..]));
        assert_eq!(kept(4).await, None);
    }
}
