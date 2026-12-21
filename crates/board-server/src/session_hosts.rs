//! Finding the session host whose program a process belongs to, among those listening in the
//! control-socket directory.

use board_core::config::Config;
use board_core::procfs;
use board_session_host::client::{self, ClientError};
use board_session_host::list::{self, ListedState};
use board_session_host::protocol::{self, Message, Role, SessionInfo};
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use tokio::task::JoinError;

/// The session host whose program is `pid` or the nearest of its ancestors, if any. Every call
/// asks the session hosts afresh; one that does not answer as a running session takes no part.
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
/// for it after the handshake is the caller's to bound.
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
/// ancestors.
fn controlling<'a>(sessions: &'a [SessionInfo], ancestry: &[u32]) -> Option<&'a SessionInfo> {
    ancestry
        .iter()
        .find_map(|&pid| sessions.iter().find(|session| session.program_pid == pid))
}

#[cfg(test)]
mod tests {
    use board_session_host::Size;
    use board_session_host::protocol::SessionLocation;

    use super::*;

    fn session(name: &str, program_pid: u32) -> SessionInfo {
        SessionInfo {
            name: name.to_owned(),
            location: SessionLocation::Host,
            directory: "/work".to_owned(),
            program_pid,
            session_host_pids: vec![program_pid - 1, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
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
}
