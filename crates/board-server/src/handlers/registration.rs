//! A session's registration report, which links its board to the controllable session it runs in.

use std::sync::Arc;
use std::time::Instant;

use board_core::board::{Board, Fields, Link};
use board_core::events::{PendingEvent, PendingEvents};
use board_core::store::LoadError;
use board_core::views::{self, VIEWS, ViewKind};
use board_session_host::protocol::{SessionInfo, SessionLocation};
use jiff::Timestamp;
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

const EVENT: &str = "registration";

/// What a session goes on with under its new id.
struct Carried {
    initiative_dir: Option<String>,
    /// The written views it declared, however it did.
    views: Vec<&'static str>,
}

impl Carried {
    fn of(board: &Board) -> Self {
        let declared = views::declared(&board.session());
        Self {
            initiative_dir: board.initiative_dir().map(str::to_owned),
            views: VIEWS
                .iter()
                .filter(|view| view.kind == ViewKind::Written && declared.contains(&view.name))
                .map(|view| view.name)
                .collect(),
        }
    }

    /// Gives the board what it has not decided on itself, and tells whether that was anything.
    fn give_to(self, board: &mut Board) -> bool {
        let directory = self
            .initiative_dir
            .filter(|_| !board.has_decided_on_initiative());
        let views = if board.has_decided_on_views() {
            Vec::new()
        } else {
            self.views
        };
        if let Some(directory) = &directory {
            board.set_initiative_dir(Some(directory));
        }
        for view in &views {
            board.declare_view(view);
        }
        directory.is_some() || !views.is_empty()
    }
}

/// What a registration report came to.
enum Outcome {
    Linked { released: Vec<Released> },
    NestedRun,
    NoSessionHost { link_removed: bool },
}

/// A session id that lost the link to the one reported, and what became of its board.
struct Released {
    session: String,
    board: BoardFate,
}

#[derive(Clone, Copy)]
enum BoardFate {
    Deleted,
    Kept,
}

impl Outcome {
    const fn name(&self) -> &'static str {
        match self {
            Self::Linked { .. } => "linked",
            Self::NestedRun => "nested_run",
            Self::NoSessionHost { .. } => "no_session_host",
        }
    }
}

/// Links the session to the session host whose program it runs under, or unlinks it when it runs
/// under none. A nested run on the host is answered as not controllable and changes nothing. The
/// session hosts are asked before the board lock is taken, as they may take a while to answer.
/// Every report is entered in the event log once it is decided, without the working directory.
pub(crate) async fn register(app: Arc<AppState>, sid: Id, body: &Fields) -> Result<Value, Error> {
    let registration = Registration::from_request(body)?;
    let session_host = session_hosts::find(&app.config, registration.host_pid).await?;
    let mut reported = reported_fields(&sid, registration.host_pid, session_host.as_ref());
    if session_host
        .as_ref()
        .is_some_and(|info| is_nested_run(info, registration.host_pid))
    {
        reported.push(("outcome", Outcome::NestedRun.name().into()));
        record_outside_lock(&app, reported).await;
        return Ok(json!({"controllable": false}));
    }
    let controllable = session_host.is_some();
    app.with_lock(move |locked| {
        let outcome = match session_host {
            Some(info) => {
                let released = link(
                    locked,
                    &sid,
                    &Link {
                        name: info.name,
                        program_pid: info.program_pid,
                        location: info.location.to_string(),
                        cwd: registration.cwd,
                        takes_deliveries: info.takes_deliveries,
                    },
                )?;
                // Under the board lock, so a poll never sees the old board gone without the move,
                // or the linked id still moved away.
                let moves = locked.moves();
                // A resumed id may take the link without releasing any board.
                moves.forget(sid.as_str());
                for from in &released {
                    moves.record(&from.session, sid.as_str(), Instant::now());
                }
                Outcome::Linked { released }
            }
            None => Outcome::NoSessionHost {
                link_removed: unlink(locked, &sid)?,
            },
        };
        locked.record(PendingEvents::from(registration_event(reported, &outcome)));
        Ok(())
    })
    .await?;
    Ok(json!({"controllable": controllable}))
}

/// The fields of the entry that are known before the outcome is: who reported and, when there is
/// one, the session host it runs under.
fn reported_fields(
    sid: &Id,
    host_pid: u32,
    session_host: Option<&SessionInfo>,
) -> Vec<(&'static str, Value)> {
    let mut fields = vec![("session", sid.as_str().into()), ("pid", host_pid.into())];
    if let Some(info) = session_host {
        fields.extend([
            ("name", info.name.as_str().into()),
            ("location", info.location.to_string().into()),
            ("program_pid", info.program_pid.into()),
        ]);
    }
    fields
}

fn registration_event(mut fields: Vec<(&'static str, Value)>, outcome: &Outcome) -> PendingEvent {
    fields.push(("outcome", outcome.name().into()));
    match outcome {
        Outcome::Linked { released } if !released.is_empty() => {
            let released = released.iter().map(|released| {
                let board = match released.board {
                    BoardFate::Deleted => "deleted",
                    BoardFate::Kept => "kept",
                };
                json!({"session": released.session, "board": board})
            });
            fields.push(("released", released.collect()));
        }
        Outcome::NoSessionHost { link_removed } => {
            fields.push(("link_removed", (*link_removed).into()));
        }
        Outcome::Linked { .. } | Outcome::NestedRun => {}
    }
    PendingEvent::new(EVENT, fields)
}

/// Enters a report that changed nothing, off the async workers. The log only measures, so a
/// failure to write it is passed over.
async fn record_outside_lock(app: &Arc<AppState>, fields: Vec<(&'static str, Value)>) {
    let app = Arc::clone(app);
    let written = tokio::task::spawn_blocking(move || {
        app.events().record(Timestamp::now(), EVENT, fields);
    })
    .await;
    if let Err(error) = written {
        tracing::warn!("cannot record a registration report: {error}");
    }
}

/// Whether a report comes from a `claude` the session started itself, such as `claude -p` from its
/// Bash tool. Only on the host can that be told: there the hook reports the nearest `claude`, so
/// any pid but the program's is a nested one. In a cage every report carries the wrapper's pid.
fn is_nested_run(session_host: &SessionInfo, host_pid: u32) -> bool {
    session_host.location == SessionLocation::Host && host_pid != session_host.program_pid
}

/// Links the session's board, created if there is none, and takes the link from every other
/// board, since a session host runs one session at a time. The boards that lose the link are
/// released, and returned in the order they were.
///
/// The session goes on under the new id, so it is given the initiative directory and the declared
/// views of the board that loses the link, each unless it has decided on that itself.
fn link(locked: &mut Locked<'_>, sid: &Id, link: &Link) -> Result<Vec<Released>, Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => new_board(),
        Err(error) => return Err(error.into()),
    };
    let mut released = Vec::new();
    let mut left_behind = Vec::new();
    for (other, listed) in locked.all_boards()? {
        let Ok(mut other_board) = listed else {
            continue;
        };
        let same_program = other_board
            .link()
            .is_some_and(|held| held.name == link.name && held.program_pid == link.program_pid);
        if other != sid.as_str() && same_program {
            left_behind.push((other_board.seq(), Carried::of(&other_board)));
            other_board.remove_link();
            locked.store().touch(&mut other_board)?;
            locked.save(&other, &other_board)?;
            let board = release(locked, &other, &other_board);
            released.push(Released {
                session: other,
                board,
            });
        }
    }
    // Of several boards that lose the link, the one written last is the session's latest.
    let given = left_behind
        .into_iter()
        .max_by_key(|(seq, _)| *seq)
        .is_some_and(|(_, carried)| carried.give_to(&mut board));
    if given || board.link().as_ref() != Some(link) {
        board.set_link(link);
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
    }
    Ok(released)
}

/// Releases a session id whose board has just lost the link: a bare board is deleted with its
/// lifeline, any other is kept and has its lifeline ended. A failure is logged and does not
/// stop the link from moving; a bare board that could not be deleted is still there.
fn release(locked: &Locked<'_>, sid: &str, board: &Board) -> BoardFate {
    // The dialogs and the message its events told of went with the session.
    locked.activities().forget(sid);
    let deleting = board.is_bare();
    let released = if deleting {
        locked.delete(sid)
    } else {
        locked.store().end_lifeline(sid)
    };
    match released {
        Ok(()) if deleting => BoardFate::Deleted,
        Ok(()) => BoardFate::Kept,
        Err(error) => {
            tracing::warn!("cannot release session {sid}: {error}");
            BoardFate::Kept
        }
    }
}

/// Takes the link from the session's board, which no longer runs under its session host, and
/// tells whether there was one to take.
fn unlink(locked: &mut Locked<'_>, sid: &Id) -> Result<bool, Error> {
    let mut board = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let removed = board.remove_link();
    if removed {
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
    }
    Ok(removed)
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
            takes_deliveries: false,
        }
    }

    #[test]
    fn on_the_host_a_report_from_under_the_program_is_a_nested_run() {
        let on_host = session_host(SessionLocation::Host, 5000);
        assert!(is_nested_run(&on_host, 5001));
        assert!(!is_nested_run(&on_host, 5000));
    }

    #[test]
    fn in_a_cage_no_report_is_a_nested_run() {
        let in_cage = session_host(SessionLocation::Cage, 5000);
        assert!(!is_nested_run(&in_cage, 5000));
        assert!(!is_nested_run(&in_cage, 5001));
    }

    #[test]
    fn the_board_a_report_creates_is_bare() {
        let mut board = new_board();
        board.set_link(&Link {
            name: "api".to_owned(),
            program_pid: 5000,
            location: "host".to_owned(),
            cwd: "/work".to_owned(),
            takes_deliveries: false,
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
