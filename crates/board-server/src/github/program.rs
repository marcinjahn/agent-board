//! Runs `gh`.

use std::process::{ExitStatus, Stdio};

use tokio::io::AsyncReadExt;
use tokio::process::Command;

use super::call::Call;
use super::{GithubSettings, NotRead};

/// Keeps `gh` from asking anything, from telling of a newer release and from colouring what it
/// prints.
const ENVIRONMENT: [(&str, &str); 3] = [
    ("GH_PROMPT_DISABLED", "1"),
    ("GH_NO_UPDATE_NOTIFIER", "1"),
    ("NO_COLOR", "1"),
];

/// Where `gh` runs, always there and no repository, so that no repository's configuration has a
/// say in what it does.
const DIRECTORY: &str = "/";

/// What a `gh` that ended by itself left.
pub(super) struct Finished {
    pub status: ExitStatus,
    pub output: Vec<u8>,
}

impl Finished {
    /// What was printed, if the program ended well.
    pub(super) fn if_successful(self) -> Result<Vec<u8>, NotRead> {
        if self.status.success() {
            Ok(self.output)
        } else {
            Err(NotRead::Failed(self.status))
        }
    }
}

/// Runs `gh` for `call` and gives what it left, if it ended in time.
pub(super) async fn run(settings: &GithubSettings, call: &Call<'_>) -> Result<Finished, NotRead> {
    let mut child = Command::new(&settings.program)
        .args(call.arguments())
        .envs(ENVIRONMENT)
        .current_dir(DIRECTORY)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| NotRead::NotStarted(error.kind()))?;
    let mut stdout = child.stdout.take();
    let mut output = Vec::new();
    // The pipe is emptied while the program is waited for: a long answer would otherwise fill it
    // and keep the program from ending.
    let finished = tokio::time::timeout(settings.timeout, async {
        tokio::try_join!(
            async {
                match &mut stdout {
                    Some(stdout) => stdout.read_to_end(&mut output).await,
                    None => Ok(0),
                }
            },
            child.wait(),
        )
    })
    .await;
    let Ok(finished) = finished else {
        // Waits for the killed program, so that none is left behind. It fails only for a program
        // that has ended already.
        let _ = child.kill().await;
        return Err(NotRead::TimedOut);
    };
    let (_, status) = finished.map_err(|_| NotRead::Unreadable)?;
    Ok(Finished { status, output })
}
