//! The controllable sessions and shells that still run, for changes that must not be made under
//! them.

use std::fmt::Write as _;

use board_core::config::BOARD_NAME;
use board_core::forwarding::OLD_BOARD_NAME;
use board_session_host::client;
use board_session_host::list::{self, ListError, Listed, ListedState};
use board_session_host::protocol::{SUPPORTED_VERSIONS, SessionKind};
use board_session_host::socket_dir::SocketDirectory;

const HOW_TO_END: &str = "End each with `agent-board kill <name>`; one that does not answer with \
     `agent-board kill --force <name>`.";

/// Why a change is refused that no session may be running through.
#[derive(Debug, thiserror::Error)]
pub enum SessionsNotEnded {
    #[error("cannot tell whether sessions are running, so nothing was changed: {0}")]
    Unknown(#[from] ListError),
    #[error(
        "sessions or shells are still running, so nothing was changed:{}\n{HOW_TO_END}",
        lines(.0)
    )]
    Running(Vec<Listed>),
}

/// Passes only when no session of `dir` runs, in whatever state: one that cannot be asked counts as
/// running. Ends nothing. A directory that does not exist holds no session, and a leftover socket
/// that nothing owns is removed, as every listing does.
///
/// # Errors
///
/// Returns [`SessionsNotEnded::Running`] naming every session with its state, and
/// [`SessionsNotEnded::Unknown`] when the directory cannot be read.
pub fn require_none(dir: &SocketDirectory) -> Result<(), SessionsNotEnded> {
    refuse_any(client::run(list::list(dir))?)
}

/// As [`require_none`], also looking beside `dir` under each name an install has had: a session
/// started before the names changed keeps its socket in the directory of the old name.
///
/// # Errors
///
/// As [`require_none`].
pub fn require_none_under_any_name(dir: &SocketDirectory) -> Result<(), SessionsNotEnded> {
    let mut paths = vec![dir.path().to_owned()];
    for name in [OLD_BOARD_NAME, BOARD_NAME] {
        let path = dir.path().with_file_name(name);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    let mut listed = Vec::new();
    for path in paths {
        listed.extend(client::run(list::list(&SocketDirectory::new(path)))?);
    }
    refuse_any(listed)
}

fn refuse_any(listed: Vec<Listed>) -> Result<(), SessionsNotEnded> {
    if listed.is_empty() {
        Ok(())
    } else {
        Err(SessionsNotEnded::Running(listed))
    }
}

/// Why a session in `state` cannot be described; `None` for one that answers.
pub(crate) fn unavailable_reason(state: &ListedState) -> Option<String> {
    match state {
        ListedState::Running(_) => None,
        ListedState::Incompatible { versions } => Some(format!(
            "cannot be reached: started by an agent-board that speaks protocol version{} {}; \
             this one speaks {}",
            if versions.len() == 1 { "" } else { "s" },
            join(versions),
            join(SUPPORTED_VERSIONS),
        )),
        ListedState::NotAnswering => Some("not answering".to_owned()),
        ListedState::Unreadable(reason) => Some(format!("cannot be read: {reason}")),
    }
}

/// One indented line per session, each after a line break.
fn lines(listed: &[Listed]) -> String {
    let mut lines = String::new();
    for session in listed {
        let state = match &session.state {
            ListedState::Running(info) => {
                let what = match info.kind {
                    SessionKind::Claude => "Claude session",
                    SessionKind::Shell => "shell",
                    SessionKind::Unknown => "session of an unknown kind",
                };
                format!("{what} running in {}", info.directory)
            }
            state => unavailable_reason(state).unwrap_or_default(),
        };
        let _ = write!(lines, "\n  {}: {state}", session.name);
    }
    lines
}

fn join(versions: &[u16]) -> String {
    versions
        .iter()
        .map(u16::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
