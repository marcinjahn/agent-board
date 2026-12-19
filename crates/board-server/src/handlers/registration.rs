//! A session's registration report, which links its board to the controllable session it runs in.

use std::sync::Arc;

use board_core::board::{Board, Fields, Link};
use board_core::store::LoadError;
use board_session_host::protocol::{SessionInfo, SessionLocation};
use serde_json::{Value, json};

use crate::error::Error;
use crate::handlers::new_board;
use crate::routes::Id;
use crate::session_hosts;
use crate::state::{AppState, Locked};

/// A registration report: `{hostPid, cwd}`.
#[derive(Debug, PartialEq, Eq)]
struct Registration {
    /// The session's process id on the host.
    host_pid: u32,
    cwd: String,
}

impl Registration {
    fn from_request(body: &Fields) -> Result<Self, Error> {
        let host_pid = body
            .get("hostPid")
            .and_then(Value::as_u64)
            .and_then(|pid| u32::try_from(pid).ok())
            .filter(|&pid| pid > 0)
            .ok_or_else(|| Error::bad_request("hostPid must be a positive whole number"))?;
        let cwd = match body.get("cwd") {
            Some(Value::String(cwd)) if !cwd.is_empty() => cwd.clone(),
            _ => return Err(Error::bad_request("cwd must be a non-empty string")),
        };
        Ok(Self { host_pid, cwd })
    }
}

/// Links the session to the session host whose program it runs under, or unlinks it when it runs
/// under none. The session hosts are asked before the board lock is taken, as they may take a
/// while to answer.
pub(crate) async fn register(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let registration = Registration::from_request(body)?;
    let session_host = session_hosts::find(&app.config, registration.host_pid).await?;
    let controllable = session_host.is_some();
    app.with_lock(move |locked| match session_host {
        Some(info) => {
            let releases = releases_replaced(&info, registration.host_pid);
            link(
                locked,
                &sid,
                &Link {
                    name: info.name,
                    program_pid: info.program_pid,
                    location: info.location.to_string(),
                    cwd: registration.cwd,
                },
                releases,
            )
        }
        None => unlink(locked, &sid),
    })
    .await?;
    Ok(json!({"controllable": controllable}))
}

/// Whether a report releases the session ids that lose the link. On the host, a process under
/// the program, such as a nested `claude`, may report while the program's own session still
/// runs; in a cage every report carries the wrapper's process id, so a nested one cannot be
/// told apart.
fn releases_replaced(session_host: &SessionInfo, host_pid: u32) -> bool {
    session_host.location != SessionLocation::Host || host_pid == session_host.program_pid
}

/// Links the session's board, created if there is none, and takes the link from every other
/// board, since a session host runs one session at a time. The boards that lose the link are
/// released when `releases` is true.
fn link(locked: &mut Locked<'_>, sid: &Id, link: &Link, releases: bool) -> Result<(), Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => new_board(),
        Err(error) => return Err(error.into()),
    };
    for (other, listed) in locked.all_boards()? {
        let Ok(mut other_board) = listed else {
            continue;
        };
        let same_program = other_board
            .link()
            .is_some_and(|held| held.name == link.name && held.program_pid == link.program_pid);
        if other != sid.as_str() && same_program {
            other_board.remove_link();
            locked.store().touch(&mut other_board)?;
            locked.save(&other, &other_board)?;
            if releases {
                release(locked, &other, &other_board);
            }
        }
    }
    if board.link().as_ref() != Some(link) {
        board.set_link(link);
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
    }
    Ok(())
}

/// Releases a session id whose board has just lost the link: a bare board is deleted with its
/// lifeline, any other is kept and has its lifeline ended. A failure is logged and does not
/// stop the link from moving.
fn release(locked: &Locked<'_>, sid: &str, board: &Board) {
    let released = if board.is_bare() {
        locked.delete(sid)
    } else {
        locked.store().end_lifeline(sid)
    };
    if let Err(error) = released {
        tracing::warn!("cannot release session {sid}: {error}");
    }
}

/// Takes the link from the session's board, which no longer runs under its session host.
fn unlink(locked: &mut Locked<'_>, sid: &Id) -> Result<(), Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if board.remove_link() {
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use board_session_host::Size;

    use super::*;

    fn session_host(location: SessionLocation, program_pid: u32) -> SessionInfo {
        SessionInfo {
            name: "api".to_owned(),
            location,
            directory: "/work".to_owned(),
            program_pid,
            session_host_pids: vec![program_pid - 1, 1],
            size: Size { cols: 80, rows: 24 },
            viewers: Vec::new(),
            size_owner: None,
        }
    }

    #[test]
    fn only_the_programs_own_process_releases_on_the_host() {
        let on_host = session_host(SessionLocation::Host, 5000);
        assert!(releases_replaced(&on_host, 5000));
        assert!(!releases_replaced(&on_host, 5001));
    }

    #[test]
    fn every_report_releases_in_a_cage() {
        let in_cage = session_host(SessionLocation::Cage, 5000);
        assert!(releases_replaced(&in_cage, 5001));
        assert!(releases_replaced(&in_cage, 5000));
    }

    #[test]
    fn the_board_a_report_creates_is_bare() {
        let mut board = new_board();
        board.set_link(&Link {
            name: "api".to_owned(),
            program_pid: 5000,
            location: "host".to_owned(),
            cwd: "/work".to_owned(),
        });
        board.set_seq(7);
        assert!(board.is_bare());
    }

    fn parse(body: &Value) -> Result<Registration, String> {
        let Value::Object(fields) = body else {
            panic!("a JSON object");
        };
        Registration::from_request(fields).map_err(|error| error.to_string())
    }

    #[test]
    fn a_report_is_the_host_pid_with_the_working_directory() {
        assert_eq!(
            parse(&json!({"hostPid": 48230, "cwd": "/home/user/code/api", "other": 1})),
            Ok(Registration {
                host_pid: 48230,
                cwd: "/home/user/code/api".to_owned(),
            })
        );
        assert!(parse(&json!({"hostPid": u32::MAX, "cwd": "/"})).is_ok());
    }

    #[test]
    fn the_host_pid_must_be_a_positive_whole_number() {
        for host_pid in [
            None,
            Some(json!(0)),
            Some(json!(-5)),
            Some(json!(u64::from(u32::MAX) + 1)),
            Some(json!(12.5)),
            Some(json!(12.0)),
            Some(json!("48230")),
            Some(Value::Null),
        ] {
            let mut body = json!({"cwd": "/work"});
            if let Some(host_pid) = host_pid.clone() {
                body["hostPid"] = host_pid;
            }
            assert_eq!(
                parse(&body),
                Err("hostPid must be a positive whole number".to_owned()),
                "{host_pid:?}"
            );
        }
    }

    #[test]
    fn the_working_directory_must_be_a_non_empty_string() {
        for cwd in [
            None,
            Some(json!("")),
            Some(json!(7)),
            Some(json!(["/work"])),
        ] {
            let mut body = json!({"hostPid": 48230});
            if let Some(cwd) = cwd.clone() {
                body["cwd"] = cwd;
            }
            assert_eq!(
                parse(&body),
                Err("cwd must be a non-empty string".to_owned()),
                "{cwd:?}"
            );
        }
    }
}
