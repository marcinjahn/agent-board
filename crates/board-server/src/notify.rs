//! Desktop notifications, through the `notify-send` of the machine the server runs on.

use std::ffi::OsString;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

/// How long `notify-send` may take before it is given up on: without a session bus it can hang.
const NOTIFY_TIMEOUT: Duration = Duration::from_secs(10);

const APP_NAME: &str = "--app-name=Session board";

#[derive(Debug, Clone)]
pub(crate) struct Notifier {
    program: OsString,
    timeout: Duration,
}

impl Notifier {
    /// A notifier that runs `program`, which is looked up on `PATH` unless it is a path.
    pub fn new(program: impl Into<OsString>) -> Self {
        Self {
            program: program.into(),
            timeout: NOTIFY_TIMEOUT,
        }
    }

    #[cfg(test)]
    fn timing_out_after(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Shows a desktop notification, where the server has a desktop to show it on: inside a
    /// container it may have neither `notify-send` nor a session bus, and then nobody is told.
    pub async fn notify(&self, summary: &str, body: &str) {
        let spawned = Command::new(&self.program)
            .arg(APP_NAME)
            .arg(summary)
            .arg(body)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn();
        let Ok(mut child) = spawned else {
            return;
        };
        if tokio::time::timeout(self.timeout, child.wait())
            .await
            .is_err()
        {
            // Whether it dies on the kill or already had does not matter to anyone.
            let _ = child.kill().await;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Instant;

    use super::*;

    fn script(directory: &Path, text: &str) -> std::path::PathBuf {
        let path = directory.join("notify-send");
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).expect("script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("executable");
        path
    }

    #[tokio::test]
    async fn the_program_is_given_the_app_name_the_summary_and_the_body() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let record = directory.path().join("args");
        let program = script(
            directory.path(),
            &format!("printf '%s\\n' \"$@\" > {}", record.display()),
        );

        Notifier::new(program).notify("Title", "Two\nlines").await;

        assert_eq!(
            fs::read_to_string(record).expect("recorded"),
            "--app-name=Session board\nTitle\nTwo\nlines\n"
        );
    }

    #[tokio::test]
    async fn a_program_that_is_missing_is_ignored() {
        Notifier::new("board-server-test-no-such-notify-send")
            .notify("Title", "Body")
            .await;
    }

    #[tokio::test]
    async fn a_program_that_hangs_is_killed_when_its_time_is_up() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let program = script(directory.path(), "exec sleep 60");

        let started = Instant::now();
        Notifier::new(program)
            .timing_out_after(Duration::from_millis(100))
            .notify("Title", "Body")
            .await;

        assert!(started.elapsed() < Duration::from_secs(30));
    }
}
