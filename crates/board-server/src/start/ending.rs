//! Why a start that the server watches failed, and whether its session host is still there.

use board_session_host::error_file;
use board_session_host::socket_dir::{SessionName, SocketDirectory};

use super::failure::StartFailure;
use crate::starting::HostIdentity;
use crate::state::AppState;

/// Why a start failed whose session host left no report.
const ENDED_EARLY: &str = "it ended before it registered";
/// How many characters of a program's line are quoted.
const QUOTED_LIMIT: usize = 200;

/// When the server learned that a watched start failed.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Learned {
    WhileStarting,
    ByWatch,
}

/// Why a watched start failed, as the page shows it. A program that ended is quoted with the last
/// line it printed, for the page alone: what a program printed goes into no log.
pub(crate) fn reason(failure: &StartFailure, learned: Learned) -> String {
    let StartFailure::Ended { exit_code, output } = failure else {
        return failure.to_string();
    };
    let ended = match learned {
        Learned::WhileStarting => failure.to_string(),
        Learned::ByWatch => format!("{ENDED_EARLY}, with exit status {exit_code}"),
    };
    match last_line(output) {
        Some(line) => format!("{ended}; its last line was \"{line}\""),
        None => ended,
    }
}

/// The last line of `output` that is not blank, cut to [`QUOTED_LIMIT`].
fn last_line(output: &str) -> Option<String> {
    let line = output
        .lines()
        .rev()
        .map(printable)
        .find(|line| !line.is_empty())?;
    Some(match line.char_indices().nth(QUOTED_LIMIT) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line,
    })
}

/// `line` without control characters, where a tab is a space, and trimmed.
fn printable(line: &str) -> String {
    let printed: String = line
        .chars()
        .map(|character| if character == '\t' { ' ' } else { character })
        .filter(|character| !character.is_control())
        .collect();
    printed.trim().to_owned()
}

/// Why the started session host `name` of `identity` has ended, `None` while it has not. One that
/// does not answer in time has not.
pub(crate) async fn why_gone(
    app: &AppState,
    name: &SessionName,
    identity: HostIdentity,
) -> Option<String> {
    if let Some(path) = app.config.control_sockets.clone() {
        // Asking forgets the start of a session host that is gone.
        app.starting
            .ask_one(&SocketDirectory::new(path), name)
            .await;
    }
    if app.starting.remembers(name, identity) {
        return None;
    }
    let reported = reported(app, name).await;
    Some(reported.unwrap_or_else(|| ENDED_EARLY.to_owned()))
}

/// What the session host left to say of its end. A later start under the same name has the report
/// to itself.
async fn reported(app: &AppState, name: &SessionName) -> Option<String> {
    let sockets = SocketDirectory::new(app.config.control_sockets.clone()?);
    let name = name.clone();
    let _start = app.starts.lock().await;
    if app.starting.is_remembered(&name) {
        return None;
    }
    let taken = tokio::task::spawn_blocking(move || {
        error_file::take(&sockets, &name)
            .inspect_err(|error| tracing::warn!("cannot read the report of {name}: {error}"))
    })
    .await;
    let report = taken.ok()?.ok()??;
    Some(reason(&StartFailure::from(report), Learned::ByWatch))
}

#[cfg(test)]
mod tests {
    use board_session_host::error_file::ErrorReport;

    use super::*;

    const AT_ONCE: &str = "the session ended at once with exit status";
    const LATER: &str = "it ended before it registered, with exit status";

    #[test]
    fn a_program_that_ended_is_said_with_its_exit_status_and_its_last_line() {
        let long = "ż".repeat(250);
        let just_fits = "ż".repeat(200);
        let cut = format!("{just_fits}…");
        let table: [(u8, &[u8], Option<&str>); 7] = [
            (
                1,
                b"the made-up program gave up\r\n",
                Some("the made-up program gave up"),
            ),
            (0, b"first\r\n  last  \r\n\r\n \t \r\n\r\n", Some("last")),
            (1, b"", None),
            (1, b"\r\n  \r\n\t\r\n", None),
            (1, long.as_bytes(), Some(&cut)),
            (1, just_fits.as_bytes(), Some(&just_fits)),
            (
                1,
                b"\x1b[31mred\x1b[0m\twords\x07\r\n\x1b[2K\x1b[0m\r\n",
                Some("red words"),
            ),
        ];
        let name = "work".parse().unwrap();

        for (exit_code, printed, line) in table {
            let failure = StartFailure::from(ErrorReport::ended(&name, exit_code, printed));
            let quoted = line.map_or_else(String::new, |line| {
                format!("; its last line was \"{line}\"")
            });

            for (learned, ended) in [(Learned::WhileStarting, AT_ONCE), (Learned::ByWatch, LATER)] {
                assert_eq!(
                    reason(&failure, learned),
                    format!("{ended} {exit_code}{quoted}"),
                    "{learned:?} {printed:?}"
                );
            }
        }
    }

    #[test]
    fn a_launcher_that_failed_is_said_in_its_own_words() {
        let name = "work".parse().unwrap();
        let failure = StartFailure::from(ErrorReport::failed(&name, "claude-cage is not on PATH"));

        for learned in [Learned::WhileStarting, Learned::ByWatch] {
            assert_eq!(
                reason(&failure, learned),
                "the launcher failed: claude-cage is not on PATH"
            );
        }
    }
}
