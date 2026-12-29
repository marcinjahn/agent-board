//! Asking the session hosts listening in the control-socket directory: which there are, what one
//! says of itself, and whose program a process belongs to.

use std::time::Duration;

use board_core::config::Config;
use board_core::procfs;
use board_session_host::client::{self, ClientError};
use board_session_host::end::EndTimings;
use board_session_host::list::{self, ListedState};
use board_session_host::protocol::{self, Message, Role, SessionInfo, SessionKind};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use tokio::task::JoinError;

use crate::resumed_starts::KnownProgram;
use crate::typed_delivery::DeliveryTimings;

/// How long one session host has to send its session information, for a caller of
/// [`session_info`].
pub(crate) const ASK_TIMEOUT: Duration = Duration::from_secs(2);

/// How long the server waits for a session host that it ends or types into.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionHostTimings {
    pub ending: EndTimings,
    pub delivery: DeliveryTimings,
}

/// The session host whose program is `pid` or the nearest of its ancestors, if any. Where that
/// program is a shell there is none: what runs in a shell is not that session, nor part of a
/// session the shell may itself run in. Every call asks the session hosts afresh; one that does not
/// answer as a running session takes no part.
pub(crate) async fn find(config: &Config, pid: u32) -> Result<Option<SessionInfo>, JoinError> {
    let Some(path) = config.control_sockets.clone() else {
        return Ok(None);
    };
    let sessions = running(&SocketDirectory::new(path)).await;
    if sessions.is_empty() {
        return Ok(None);
    }
    let ancestry =
        tokio::task::spawn_blocking(move || procfs::self_and_ancestors(pid, procfs::parent))
            .await?;
    Ok(controlling(&sessions, &ancestry).cloned())
}

/// The session information the session host of `name` sends first, asked as a listing. The wait
/// for it after the handshake is the caller's to bound, with [`ASK_TIMEOUT`].
pub(crate) async fn session_info(
    directory: &SocketDirectory,
    name: &SessionName,
) -> Result<SessionInfo, ClientError> {
    let mut connection = client::connect(directory, name, Role::Listing).await?;
    match protocol::read_message(&mut connection.stream).await? {
        Some(Message::SessionInfo(info)) => Ok(info),
        _ => Err(ClientError::NotAnswering(name.clone())),
    }
}

/// Whether the session host of `name` that runs the program `program_pid` has ended. One that is
/// there and does not say what it runs counts as running.
pub(crate) async fn has_ended(directory: &SocketDirectory, name: &str, program_pid: u32) -> bool {
    // No session host can have a name that is not valid.
    let Ok(name) = name.parse() else {
        return true;
    };
    !runs(directory, &KnownProgram::Linked { name, program_pid }).await
}

/// Whether `program` still runs. A session host that is there and does not say what it runs counts
/// as running it.
pub(crate) async fn runs(directory: &SocketDirectory, program: &KnownProgram) -> bool {
    let name = program.name();
    match tokio::time::timeout(ASK_TIMEOUT, session_info(directory, name)).await {
        Ok(Ok(info)) => program.is_told_by(&info),
        Ok(Err(ClientError::NoSuchSession(_))) => false,
        Ok(Err(_)) => directory.is_claimed(name).unwrap_or(true),
        Err(_) => true,
    }
}

/// The names that have a control socket in `directory`, or `None`, which is logged, when they
/// cannot be listed. It blocks on the filesystem.
pub(crate) fn with_socket(directory: &SocketDirectory) -> Option<Vec<SessionName>> {
    directory
        .sessions()
        .inspect_err(|error| {
            tracing::warn!(
                "cannot list the control sockets in {}: {error}",
                directory.path().display()
            );
        })
        .ok()
}

async fn running(dir: &SocketDirectory) -> Vec<SessionInfo> {
    match list::list(dir).await {
        Ok(listed) => listed
            .into_iter()
            .filter_map(|listed| match listed.state {
                ListedState::Running(info) => Some(info),
                _ => None,
            })
            .collect(),
        Err(error) => {
            tracing::warn!(
                "cannot list the session hosts in {}: {error}",
                dir.path().display()
            );
            Vec::new()
        }
    }
}

/// The session whose program is the nearest process of `ancestry`, a process followed by its
/// ancestors, unless that program is a shell.
fn controlling<'a>(sessions: &'a [SessionInfo], ancestry: &[u32]) -> Option<&'a SessionInfo> {
    ancestry
        .iter()
        .find_map(|&pid| sessions.iter().find(|session| session.program_pid == pid))
        .filter(|session| session.kind != SessionKind::Shell)
}

#[cfg(test)]
mod tests {
    use board_session_host::Size;
    use board_session_host::protocol::SessionLocation;

    use super::*;

    fn session(name: &str, program_pid: u32) -> SessionInfo {
        SessionInfo {
            name: name.to_owned(),
            kind: SessionKind::Claude,
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid,
            session_host_pids: vec![program_pid - 1, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
            takes_deliveries: false,
            resumed_start: None,
        }
    }

    fn shell(name: &str, program_pid: u32) -> SessionInfo {
        SessionInfo {
            kind: SessionKind::Shell,
            ..session(name, program_pid)
        }
    }

    fn name(found: Option<&SessionInfo>) -> Option<&str> {
        found.map(|session| session.name.as_str())
    }

    #[test]
    fn the_program_that_is_the_process_controls_it() {
        let sessions = [session("other", 300), session("api", 200)];
        assert_eq!(name(controlling(&sessions, &[200, 150, 1])), Some("api"));
    }

    #[test]
    fn a_program_that_is_an_ancestor_controls_the_process() {
        let sessions = [session("api", 150)];
        assert_eq!(name(controlling(&sessions, &[200, 150, 1])), Some("api"));
    }

    #[test]
    fn the_nearest_of_two_ancestors_controls_the_process() {
        let sessions = [session("outer", 100), session("inner", 150)];
        assert_eq!(
            name(controlling(&sessions, &[200, 150, 100, 1])),
            Some("inner")
        );
    }

    #[test]
    fn a_process_outside_every_program_has_no_session_host() {
        let sessions = [session("api", 300)];
        assert_eq!(name(controlling(&sessions, &[200, 150, 1])), None);
        assert_eq!(name(controlling(&[], &[200, 1])), None);
    }

    #[test]
    fn a_process_in_a_shell_has_no_session_host() {
        let sessions = [shell("shell", 150)];
        assert_eq!(name(controlling(&sessions, &[200, 150, 1])), None);
    }

    #[test]
    fn a_process_in_a_shell_inside_a_session_has_no_session_host() {
        let sessions = [session("outer", 100), shell("inner", 150)];
        assert_eq!(name(controlling(&sessions, &[200, 150, 100, 1])), None);
    }

    #[test]
    fn a_session_inside_a_shell_controls_its_processes() {
        let sessions = [shell("outer", 100), session("inner", 150)];
        assert_eq!(
            name(controlling(&sessions, &[200, 150, 100, 1])),
            Some("inner")
        );
    }
}
