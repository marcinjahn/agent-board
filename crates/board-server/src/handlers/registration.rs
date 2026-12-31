//! A session's registration report, which links its board to the controllable session it runs in.

use std::cmp::Reverse;
use std::io;
use std::sync::Arc;
use std::time::Instant;

use axum::http::StatusCode;
use board_core::board::{Board, Fields, Link};
use board_core::events::{PendingEvent, PendingEvents};
use board_core::pause;
use board_core::paused_and_silenced::Moved;
use board_core::store::LoadError;
use board_core::views::{self, VIEWS, ViewKind};
use board_session_host::protocol::{SessionInfo, SessionLocation};
use board_session_host::secret::SecretDigest;
use board_session_host::socket_dir::{SessionName, SocketDirectory};
use jiff::Timestamp;
use serde_json::{Value, json};

use crate::caller::Credential;
use crate::error::Error;
use crate::handlers::resumed_start::watch_registered;
use crate::handlers::{hub_start, new_board};
use crate::hub_start::Told;
use crate::resumed_starts::RegisteredStart;
use crate::routes::Id;
use crate::session_hosts;
use crate::session_keys::Resolution;
use crate::state::{AppState, Locked};
use crate::tag_edge;
use crate::typed_delivery::{self, is_pause_message_to_type};

/// A registration report: `{hostPid, cwd}`, and `again` if it is a repeated report.
#[derive(Debug, PartialEq, Eq)]
struct Registration {
    /// The session's process id on the host.
    host_pid: u32,
    cwd: String,
    /// Whether the server asked for it, so that it may come late: it takes no link from another
    /// board.
    again: bool,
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
        let again = match body.get("again") {
            None => false,
            Some(Value::Bool(again)) => *again,
            Some(_) => return Err(Error::bad_request("again must be true or false")),
        };
        Ok(Self {
            host_pid,
            cwd,
            again,
        })
    }
}

const EVENT: &str = "registration";

/// What a session goes on with under its new id, and its earlier board keeps as well.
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

/// The session host a session is linked to.
#[derive(Clone)]
struct Host {
    link: Link,
    /// The id of the resumed start it says it was started by.
    resumed_start: Option<String>,
    /// What it tells of the start of a deploy hub, if it was started by one.
    told: Option<Told>,
}

/// What a registration report came to.
enum Outcome {
    Linked {
        released: Vec<Released>,
    },
    /// A repeated report changed nothing, as another board holds the link by now.
    Superseded,
    NestedRun,
    NoSessionHost {
        link_removed: bool,
    },
}

/// The outcome of a report that is refused, in the event log.
const REFUSED: &str = "refused";

/// Why a report with a session key links nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The report does not come from under the session host that made the key.
    NotItsTerminal,
    /// The board of the session is linked to another session host, which still runs.
    LinkedElsewhere,
    /// The session host that may have made the key did not say whether it did.
    KeyNotChecked,
}

impl Refusal {
    /// The word for it in the event log.
    const fn reason(self) -> &'static str {
        match self {
            Self::NotItsTerminal => "not_its_terminal",
            Self::LinkedElsewhere => "linked_elsewhere",
            Self::KeyNotChecked => "key_not_checked",
        }
    }

    /// The sentence for the user, who is shown it in the session.
    const fn message(self) -> &'static str {
        match self {
            Self::NotItsTerminal => {
                "this Claude does not run under the terminal its session key was made for, so its \
                 tab gets no link to a terminal: start it with `agent-board launch`"
            }
            Self::LinkedElsewhere => {
                "the board's tab of this session belongs to another terminal that still runs: end \
                 that one, then resume this session again"
            }
            // An event of a session without a link has its hook report the session again, and so does
            // one of a session that is still linked to an earlier terminal, unless it is live. That
            // report may fail as this one did.
            Self::KeyNotChecked => {
                "the board could not check this session's key just now, so its tab was left as it \
                 is: if the tab does not show this terminal after your next prompt, resume this \
                 session again"
            }
        }
    }

    const fn status(self) -> StatusCode {
        match self {
            Self::NotItsTerminal | Self::LinkedElsewhere => StatusCode::FORBIDDEN,
            Self::KeyNotChecked => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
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
            Self::Superseded => "superseded",
            Self::NestedRun => "nested_run",
            Self::NoSessionHost { .. } => "no_session_host",
        }
    }

    /// The answer to the report.
    fn reply(&self) -> Value {
        json!({"controllable": matches!(self, Self::Linked { .. })})
    }
}

/// Links the session to the session host whose program it runs under, or unlinks it when it runs
/// under none. A nested run on the host is answered as not controllable and changes nothing. The
/// session hosts are asked before the board lock is taken, as they may take a while to answer.
/// Every report is entered in the event log once it is decided, without the working directory.
///
/// A report with a session key links the session only to the session host that made the key, and
/// takes no board from another one that still runs. Without a control socket directory no key can
/// be resolved, so the report is served as one without a key.
///
/// A repeated report links the session unless another board holds the link by then: that is of the
/// id the session goes by now.
pub(crate) async fn register(
    app: Arc<AppState>,
    sid: Id,
    body: &Fields,
    credential: Credential,
) -> Result<Value, Error> {
    let registration = Registration::from_request(body)?;
    let shown = match (credential, app.config.control_sockets.clone()) {
        (Credential::SessionKey(digest), Some(path)) => Some((SocketDirectory::new(path), digest)),
        _ => None,
    };
    // Asked together, as the session waits for its hook.
    let (session_host, resolved) = tokio::join!(
        session_hosts::find(&app.config, registration.host_pid),
        resolve(&app, shown.as_ref()),
    );
    let session_host = session_host?;
    let mut reported = reported_fields(&sid, &registration, session_host.as_ref());
    if session_host
        .as_ref()
        .is_some_and(|info| is_nested_run(info, registration.host_pid))
    {
        let outcome = Outcome::NestedRun;
        reported.push(("outcome", outcome.name().into()));
        record_outside_lock(&app, reported).await;
        return Ok(outcome.reply());
    }
    match resolved.map(|resolved| Origin::of(resolved, session_host.as_ref())) {
        None | Some(Origin::ItsTerminal) => {}
        Some(Origin::Elsewhere) => {
            return Err(refuse(&app, reported, Refusal::NotItsTerminal).await);
        }
        Some(Origin::Unknown) => {
            return Err(refuse(&app, reported, Refusal::KeyNotChecked).await);
        }
    }
    let again = registration.again;
    let host = session_host.map(|info| Host {
        told: Told::of(&info),
        link: Link {
            name: info.name,
            program_pid: info.program_pid,
            location: info.location.to_string(),
            cwd: registration.cwd,
            takes_deliveries: info.takes_deliveries,
        },
        resumed_start: info.resumed_start,
    });
    let outcome = match (host, shown) {
        (Some(host), Some((directory, _))) => {
            link_unless_held(&app, &directory, &sid, &host, again, reported).await?
        }
        (host, _) => {
            let (starts, sid) = (Arc::clone(&app), sid.clone());
            app.with_lock(move |locked| {
                settle(&starts, locked, &sid, host.as_ref(), again, reported)
            })
            .await?
        }
    };
    if matches!(outcome, Outcome::Superseded) {
        return Ok(outcome.reply());
    }
    if matches!(outcome, Outcome::Linked { .. }) {
        tag_edge::start(&app, sid.clone());
    }
    // The message of a pause that moved here from the session's former id may still be due. Input is
    // left to the sweep, as a session that does not hold its lifeline yet cannot be given any.
    let registered = sid.clone();
    let is_message_to_type = app
        .with_lock(move |locked| match locked.load(&registered) {
            Ok(board) => Ok(is_pause_message_to_type(
                locked,
                registered.as_str(),
                &board,
            )?),
            Err(LoadError::NoBoard { .. }) => Ok(false),
            Err(error) => Err(error.into()),
        })
        .await?;
    if is_message_to_type {
        typed_delivery::start(&app, &sid);
    }
    Ok(outcome.reply())
}

/// Where a report with a session key comes from.
#[derive(Debug, PartialEq, Eq)]
enum Origin {
    /// From under the session host that made the key.
    ItsTerminal,
    Elsewhere,
    /// The session host that may have made the key did not answer.
    Unknown,
}

impl Origin {
    /// Where the report comes from whose key resolved to `resolved` and whose process was found
    /// under `session_host`.
    fn of(resolved: io::Result<Resolution>, session_host: Option<&SessionInfo>) -> Self {
        let is_found = |name: &SessionName| {
            session_host.is_some_and(|session_host| session_host.name == name.as_str())
        };
        match resolved {
            Ok(Resolution::Host(name)) if is_found(&name) => Self::ItsTerminal,
            Ok(Resolution::Host(_) | Resolution::Dead) => Self::Elsewhere,
            // The one the process was found under has said that its key is another.
            Ok(Resolution::Unanswered(names))
                if session_host.is_some() && !names.iter().any(is_found) =>
            {
                Self::Elsewhere
            }
            Ok(Resolution::Unanswered(_)) | Err(_) => Self::Unknown,
        }
    }
}

/// Asks the session hosts whose the `shown` key is, if there is one. A failure to ask is logged.
async fn resolve(
    app: &AppState,
    shown: Option<&(SocketDirectory, SecretDigest)>,
) -> Option<io::Result<Resolution>> {
    let (directory, digest) = shown?;
    let resolved = app
        .session_keys
        .resolve_afresh(directory, *digest)
        .await
        .inspect_err(|error| {
            tracing::warn!(
                "cannot ask the session hosts in {}: {error}",
                directory.path().display()
            );
        });
    Some(resolved)
}

/// Links the session to `host` unless its board is linked to another session host that still runs.
/// Whether that one has ended is asked without the board lock, so the link is looked at again under
/// it, and the session host of a link that is new by then is asked in its turn.
async fn link_unless_held(
    app: &Arc<AppState>,
    directory: &SocketDirectory,
    sid: &Id,
    host: &Host,
    again: bool,
    reported: Vec<(&'static str, Value)>,
) -> Result<Outcome, Error> {
    let mut ended: Option<Link> = None;
    loop {
        let settled = {
            let (sid, host, reported) = (sid.clone(), host.clone(), reported.clone());
            let (starts, ended) = (Arc::clone(app), ended.clone());
            app.with_lock(
                move |locked| match link_to_another(locked, &sid, &host.link)? {
                    Some(held) if ended.as_ref() != Some(&held) => Ok(Err(held)),
                    _ => settle(&starts, locked, &sid, Some(&host), again, reported).map(Ok),
                },
            )
            .await?
        };
        let held = match settled {
            Ok(outcome) => return Ok(outcome),
            Err(held) => held,
        };
        if !session_hosts::has_ended(directory, &held.name, held.program_pid).await {
            return Err(refuse(app, reported, Refusal::LinkedElsewhere).await);
        }
        ended = Some(held);
    }
}

/// The link of the session's board, if it is to another session host than `link` is.
fn link_to_another(locked: &mut Locked<'_>, sid: &Id, link: &Link) -> Result<Option<Link>, Error> {
    match locked.load(sid) {
        Ok(board) => Ok(board.link().filter(|held| !is_same_program(held, link))),
        Err(LoadError::NoBoard { .. }) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Links the session as `to` says, or unlinks it without one, and enters the report in the event
/// log. A resumed start that has registered so is watched from here on, whatever becomes of the
/// request.
fn settle(
    app: &Arc<AppState>,
    locked: &mut Locked<'_>,
    sid: &Id,
    to: Option<&Host>,
    again: bool,
    reported: Vec<(&'static str, Value)>,
) -> Result<Outcome, Error> {
    let outcome = match to {
        Some(to) => match link(locked, sid, to, again)? {
            Linking::Superseded => Outcome::Superseded,
            Linking::Linked { released, start } => {
                if let Some(start) = start {
                    watch_registered(app, start, to.link.clone());
                }
                if let Some(told) = &to.told
                    && app.hub_start().registered(told, sid.as_str())
                {
                    hub_start::accept_started(app, locked, sid);
                }
                locked.activities().report_wishes().linked(sid.as_str());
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
        },
        None => Outcome::NoSessionHost {
            link_removed: unlink(locked, sid)?,
        },
    };
    locked.record(PendingEvents::from(registration_event(reported, &outcome)));
    Ok(outcome)
}

/// Enters the refused report in the event log and gives the answer to it.
async fn refuse(
    app: &Arc<AppState>,
    mut reported: Vec<(&'static str, Value)>,
    refusal: Refusal,
) -> Error {
    reported.push(("outcome", REFUSED.into()));
    reported.push(("reason", refusal.reason().into()));
    record_outside_lock(app, reported).await;
    Error::rejected(refusal.status(), refusal.message())
}

/// The fields of the entry that are known before the outcome is: who reported, whether that is a
/// repeated report and, when there is one, the session host it runs under.
fn reported_fields(
    sid: &Id,
    registration: &Registration,
    session_host: Option<&SessionInfo>,
) -> Vec<(&'static str, Value)> {
    let mut fields = vec![
        ("session", sid.as_str().into()),
        ("pid", registration.host_pid.into()),
    ];
    if registration.again {
        fields.push(("again", true.into()));
    }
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
        Outcome::Linked { .. } | Outcome::Superseded | Outcome::NestedRun => {}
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

/// What came of linking a session.
enum Linking {
    Linked {
        released: Vec<Released>,
        /// The resumed start that registered with it.
        start: Option<RegisteredStart>,
    },
    /// Another board holds the link, which a repeated report does not take.
    Superseded,
}

/// Links the session's board, created if there is none, and takes the link from every other
/// board, since a session host runs one session at a time. The boards that lose the link are
/// released, and returned in the order they were.
///
/// The session goes on under the new id, so it is given the initiative directory and the declared
/// views of the board that loses the link, each unless it has decided on that itself. Its pause,
/// its silence and its session tag move there, off the board that loses the link, each unless the
/// new one has its own. A deploy hub is one under the new id as well.
///
/// A session that registers through its resumed start goes on with the whole board it had, under
/// whichever id, and is told to carry on if it was paused. The start is returned.
///
/// A repeated report, which `again` tells, changes nothing if there is such another board.
fn link(locked: &mut Locked<'_>, sid: &Id, host: &Host, again: bool) -> Result<Linking, Error> {
    let link = &host.link;
    let GoingOn {
        mut board,
        started_as,
        given_up,
    } = going_on(locked, sid, host)?;
    let former = started_as.as_deref().filter(|&from| from != sid.as_str());
    let mut losing = Vec::new();
    let mut left_behind = Vec::new();
    for (other, listed) in locked.all_boards()? {
        let Ok(mut other_board) = listed else {
            continue;
        };
        let same_program = other_board
            .link()
            .is_some_and(|held| is_same_program(&held, link));
        if other != sid.as_str() && former != Some(other.as_str()) && same_program {
            if again {
                return Ok(Linking::Superseded);
            }
            // Off before the board is judged bare below, as either would keep it.
            let moved = Moved::off(&mut other_board);
            left_behind.push((other_board.seq(), Carried::of(&other_board), moved));
            other_board.remove_link();
            locked.store().touch(&mut other_board)?;
            losing.push((other, other_board));
        }
    }
    if let Some(from) = given_up {
        locked.app().resumed_starts().forget(&from);
    }
    // Of several boards that lose the link, the one written last is the session's latest.
    left_behind.sort_by_key(|(seq, ..)| Reverse(*seq));
    let mut given = false;
    for (place, (_, carried, moved)) in left_behind.into_iter().enumerate() {
        if place == 0 {
            given |= carried.give_to(&mut board);
        }
        // Any of them may hold these, and none keeps them.
        given |= moved.give_to(&mut board);
    }
    let resumed = started_as
        .is_some()
        .then(|| pause::resume_with_program(&mut board, sid.as_str(), locked.at()))
        .filter(|resumed| resumed.changed);
    if given || resumed.is_some() || former.is_some() || board.link().as_ref() != Some(link) {
        board.set_link(link);
        locked.store().touch(&mut board)?;
        locked.save(sid.as_str(), &board)?;
        if let Some(resumed) = resumed {
            locked.record(resumed.events);
        }
    }
    let earlier = losing.iter().map(|(session, _)| session.as_str());
    for from in former.into_iter().chain(earlier) {
        locked.update_deployments(|queue, lines, _| {
            // What the hub said of itself goes first: it is dropped for a session that is none.
            lines.move_session(from, sid.as_str());
            queue.move_hub(from, sid.as_str())
        });
    }
    let start = started_as
        .as_deref()
        .and_then(|from| locked.app().resumed_starts().registered(from, sid.as_str()));
    // Only now, so that a failure on the way leaves what moves on one board or on both.
    let mut released = Vec::new();
    if let Some(from) = former {
        locked.task_activities().hand_over(from, sid.as_str());
        locked.fail_unsent_messages(from);
        locked.app().messages.hand_over(from, sid.as_str());
        released.push(Released {
            session: from.to_owned(),
            board: release(locked, from, true),
        });
    }
    for (session, other_board) in losing {
        locked.save(&session, &other_board)?;
        let board = release(locked, &session, other_board.is_bare());
        released.push(Released { session, board });
    }
    Ok(Linking::Linked { released, start })
}

/// The board a session that registers goes on with.
struct GoingOn {
    board: Board,
    /// The session whose resumed start this is, whose board that is.
    started_as: Option<String>,
    /// The session whose resumed start this is, but whose board stays with its id: that start is
    /// to be forgotten.
    given_up: Option<String>,
}

/// The session's own board, made if there is none, or the one of the session whose resumed start
/// started `host`. Only a start the server made itself gives a session the board of another id.
/// Nothing is changed yet.
fn going_on(locked: &mut Locked<'_>, sid: &Id, host: &Host) -> Result<GoingOn, Error> {
    let own = match locked.load(sid) {
        Ok(board) => board,
        Err(LoadError::NoBoard { .. }) => new_board(),
        Err(error) => return Err(error.into()),
    };
    let starts = locked.app().resumed_starts();
    let Some(from) = starts.session_of(host.resumed_start.as_deref()) else {
        return Ok(GoingOn {
            board: own,
            started_as: None,
            given_up: None,
        });
    };
    if from == sid.as_str() {
        return Ok(GoingOn {
            board: own,
            started_as: Some(from),
            given_up: None,
        });
    }
    let earlier = if locked.store().is_live(&from)? {
        // It was started another time meanwhile, and that program has the board now.
        None
    } else if own.is_bare() {
        // One that cannot be read is logged as it is loaded.
        Id::parse(&from).and_then(|from| locked.load(&from).ok())
    } else {
        tracing::warn!(
            "session {from} was started again and registered as {sid}, which has a board already: \
             both boards are kept"
        );
        None
    };
    let Some(board) = earlier else {
        return Ok(GoingOn {
            board: own,
            started_as: None,
            given_up: Some(from),
        });
    };
    Ok(GoingOn {
        board,
        started_as: Some(from),
        given_up: None,
    })
}

/// Whether two links are to the same run of a session host.
pub(super) fn is_same_program(one: &Link, other: &Link) -> bool {
    one.name == other.name && one.program_pid == other.program_pid
}

/// Releases a session id the session no longer goes by: a board that is not needed any more, as it
/// is bare or went to the new id whole, is deleted with its lifeline, any other is kept and has its
/// lifeline ended. A failure is logged and does not stop the link from moving; a board that could
/// not be deleted is still there.
fn release(locked: &Locked<'_>, sid: &str, deleting: bool) -> BoardFate {
    // The dialogs and the message its events told of went with the session.
    locked.activities().forget(sid);
    locked.fail_unsent_messages(sid);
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
    use board_session_host::protocol::SessionKind;

    use super::*;

    fn session_host(location: SessionLocation, program_pid: u32) -> SessionInfo {
        SessionInfo {
            name: "api".to_owned(),
            kind: SessionKind::Claude,
            location,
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

    #[test]
    fn a_session_key_is_of_the_terminal_only_when_its_session_host_runs_the_process() {
        let api: SessionName = "api".parse().unwrap();
        let web: SessionName = "web".parse().unwrap();
        let found = session_host(SessionLocation::Host, 200);
        let host = |name: &SessionName| Ok(Resolution::Host(name.clone()));
        let unanswered = |name: &SessionName| Ok(Resolution::Unanswered(vec![name.clone()]));

        for (resolved, session_host, origin) in [
            (host(&api), Some(&found), Origin::ItsTerminal),
            (host(&web), Some(&found), Origin::Elsewhere),
            (host(&api), None, Origin::Elsewhere),
            (Ok(Resolution::Dead), Some(&found), Origin::Elsewhere),
            (Ok(Resolution::Dead), None, Origin::Elsewhere),
            (unanswered(&api), Some(&found), Origin::Unknown),
            (unanswered(&web), Some(&found), Origin::Elsewhere),
            (unanswered(&web), None, Origin::Unknown),
            (Err(io::Error::other("gone")), Some(&found), Origin::Unknown),
        ] {
            let case = format!("{resolved:?} {}", session_host.is_some());
            assert_eq!(Origin::of(resolved, session_host), origin, "{case}");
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
                again: false,
            })
        );
        assert!(parse(&json!({"hostPid": u32::MAX, "cwd": "/"})).is_ok());
    }

    #[test]
    fn a_report_is_a_repeated_one_only_when_it_says_so() {
        let parse_again = |again: Value| {
            parse(&json!({"hostPid": 48230, "cwd": "/work", "again": again}))
                .map(|report| report.again)
        };
        assert_eq!(parse_again(json!(true)), Ok(true));
        assert_eq!(parse_again(json!(false)), Ok(false));
        for again in [Value::Null, json!(1), json!("true"), json!([true])] {
            assert_eq!(
                parse_again(again.clone()),
                Err("again must be true or false".to_owned()),
                "{again}"
            );
        }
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
