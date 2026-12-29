//! Starting an ended session again from the page, with its conversation, and which sessions a page
//! may offer that for.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use board_core::board::{Board, Fields, Link};
use board_core::transcript;
use board_session_host::error_file;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Map, Value, json};

use crate::error::{Error, chain};
use crate::handlers::{pause, start};
use crate::resumed_starts::{
    Attempt, NotResumable, RegisteredStart, can_be_a_conversation, offered_locations,
};
use crate::routes::Id;
use crate::session_hosts;
use crate::start::command::{Given, StartLocation};
use crate::start::{ResumedStartRequest, StartFailure, StartRequest, Started};
use crate::starting::{self, Standing};
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Why a start failed whose session host left no report.
const ENDED_EARLY: &str = "it ended before it registered";
/// Why a start failed whose session host cannot be asked for.
const NOT_REGISTERED: &str = "it did not register";

/// Where a session ran, by the board's record of it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Record {
    location: SessionLocation,
    link: Link,
}

impl Record {
    /// `None` when the board has no link, or one of a location this server does not know.
    fn of(board: &Board) -> Option<Self> {
        let link = board.link()?;
        let location = link.location.parse().ok()?;
        Some(Self { location, link })
    }
}

/// Starts the session again where the board has it on record, and answers as a start does. The
/// session is under way until it has registered or its session host is gone, which is watched
/// after the answer.
pub(crate) async fn start(
    app: Arc<AppState>,
    sid: Id,
    body: Fields,
    remote: Option<IpAddr>,
) -> Result<Value, Error> {
    let request = ResumedStartRequest::from_request(body)?;
    // In a task of its own, as a client that leaves drops this future.
    let started = tokio::spawn(check_and_run(Arc::clone(&app), sid, request, remote)).await??;
    Ok(start::reply(&app, &started).await)
}

async fn check_and_run(
    app: Arc<AppState>,
    sid: Id,
    request: ResumedStartRequest,
    remote: Option<IpAddr>,
) -> Result<Started, Error> {
    let entered = enter(&app, &sid, &request).await?;
    let attempt = entered.attempt;
    let request = StartRequest {
        directory: entered.record.link.cwd.clone(),
        location: entered.location,
        given: Given::Conversation(sid.as_str().to_owned()),
    };
    match start::run_and_record(Arc::clone(&app), request, remote, attempt.naming()).await {
        Ok(started) => {
            if let Some(identity) = started.identity {
                attempt.identified(identity);
            }
            let watch = Watch {
                app,
                attempt,
                ran: entered.record.link,
                started: started.clone(),
            };
            tokio::spawn(watch.run());
            Ok(started)
        }
        Err(error) => {
            if let Error::Start(failure) = &error {
                if failure.may_come_up_late() {
                    attempt.give_up(failure.to_string());
                } else {
                    attempt.fail(failure.to_string());
                }
            }
            Err(error)
        }
    }
}

/// A resumed start that passed every check and is entered as under way.
struct Entered {
    attempt: Attempt,
    record: Record,
    location: StartLocation,
}

/// Checks that the session can be started again and enters the start as under way.
///
/// The files are looked at without the board-write lock, so what the board says is checked again
/// under it; a session that ran somewhere else in the meantime is looked at anew.
async fn enter(
    app: &Arc<AppState>,
    sid: &Id,
    request: &ResumedStartRequest,
) -> Result<Entered, Error> {
    loop {
        let checked = sid.clone();
        let record = app
            .with_lock(move |locked| record_of_ended(locked, &checked))
            .await?;
        let location = request.location(record.location)?;
        if !offered_locations(record.location).contains(&location.session_location()) {
            return Err(NotResumable::OtherLocation.into());
        }
        let (looking, checked, directory) =
            (Arc::clone(app), sid.clone(), record.link.cwd.clone());
        tokio::task::spawn_blocking(move || look_at_files(&looking, checked.as_str(), &directory))
            .await??;
        let (checked, expected) = (sid.clone(), record.clone());
        let attempt = app
            .with_lock(move |locked| {
                if record_of_ended(locked, &checked)? != expected {
                    return Ok(None);
                }
                locked
                    .app()
                    .resumed_starts()
                    .begin(checked.as_str())
                    .map(Some)
                    .ok_or_else(|| NotResumable::Resuming.into())
            })
            .await?;
        if let Some(attempt) = attempt {
            return Ok(Entered {
                attempt,
                record,
                location,
            });
        }
    }
}

/// The record of a session that is not live and is not being started again.
fn record_of_ended(locked: &mut Locked<'_>, sid: &Id) -> Result<Record, Error> {
    let board = locked.load(sid)?;
    if locked.store().is_live(sid.as_str())? {
        return Err(NotResumable::Running.into());
    }
    if locked.app().resumed_starts().is_under_way(sid.as_str()) {
        return Err(NotResumable::Resuming.into());
    }
    Record::of(&board).ok_or_else(|| NotResumable::NoRecord.into())
}

/// Looks on the disk for the directory and the conversation, as what the title reader holds stays
/// when a file goes away.
fn look_at_files(app: &AppState, sid: &str, directory: &str) -> Result<(), Error> {
    if !Path::new(directory).is_dir() {
        return Err(NotResumable::DirectoryGone.into());
    }
    if !can_be_a_conversation(sid) {
        return Err(NotResumable::NoConversation.into());
    }
    let projects = &app.config.projects_dir;
    let project_dirs = transcript::project_dirs(projects).map_err(|error| {
        tracing::warn!("cannot list {}: {error}", projects.display());
        NotResumable::NoConversation
    })?;
    transcript::find(&project_dirs, sid)
        .map(drop)
        .ok_or_else(|| NotResumable::NoConversation.into())
}

/// The watch over a start that worked, until its session has registered or is gone.
struct Watch {
    app: Arc<AppState>,
    attempt: Attempt,
    /// The link of the session when the start was entered.
    ran: Link,
    started: Started,
}

/// What a look at the start found.
enum Found {
    Waiting,
    Registered,
    Gone,
}

impl Watch {
    async fn run(self) {
        let waits = self.app.start_timings.registration;
        let gives_up_at = tokio::time::Instant::now() + waits.unwatched;
        loop {
            tokio::select! {
                () = self.app.shutdown.cancelled() => return,
                () = tokio::time::sleep(waits.ask_every) => {}
            }
            if !self.attempt.is_under_way() {
                return;
            }
            match self.look().await {
                Ok(Found::Registered) => return self.attempt.over(),
                Ok(Found::Gone) => {
                    let reason = self.reported().await;
                    return self
                        .attempt
                        .fail(reason.unwrap_or_else(|| ENDED_EARLY.to_owned()));
                }
                Ok(Found::Waiting) => {}
                Err(error) => tracing::warn!(
                    "cannot tell whether session {} has registered:\n{}",
                    self.attempt.sid(),
                    chain(&error)
                ),
            }
            if self.started.identity.is_none() && tokio::time::Instant::now() >= gives_up_at {
                return self.attempt.give_up(NOT_REGISTERED.to_owned());
            }
        }
    }

    /// Where the start stands. A session host without an identity is not asked, so its start is
    /// never found gone.
    async fn look(&self) -> Result<Found, Error> {
        let name = &self.started.name;
        let is_there = match self.started.identity {
            None => true,
            Some(identity) => match starting::resolve(&self.app, name).await? {
                Standing::Registered { .. } => return Ok(Found::Registered),
                Standing::Starting(session) => session.identity == identity,
                // Also a session host that did not answer in time, which stays remembered.
                Standing::Unknown => self.app.starting.remembers(name, identity),
            },
        };
        if self.has_registered().await? {
            return Ok(Found::Registered);
        }
        Ok(if is_there {
            Found::Waiting
        } else {
            Found::Gone
        })
    }

    /// Whether the session was linked to this start's session host since the start was entered,
    /// also when it has ended again.
    async fn has_registered(&self) -> Result<bool, Error> {
        let sid = self.attempt.sid().to_owned();
        let (ran, name) = (self.ran.clone(), self.started.name.clone());
        self.app
            .with_lock(move |locked| {
                let boards = locked.all_boards()?;
                Ok(boards.into_iter().any(|(listed, board)| {
                    listed == sid
                        && board.ok().and_then(|board| board.link()).is_some_and(|link| {
                            link != ran && link.name == name.as_str()
                        })
                }))
            })
            .await
    }

    /// What the session host left to say of its end. A later start under the same name has the
    /// report to itself.
    async fn reported(&self) -> Option<String> {
        let sockets = SocketDirectory::new(self.app.config.control_sockets.clone()?);
        let name = self.started.name.clone();
        let _start = self.app.starts.lock().await;
        if self.app.starting.is_remembered(&name) {
            return None;
        }
        let taken = tokio::task::spawn_blocking(move || {
            error_file::take(&sockets, &name)
                .inspect_err(|error| tracing::warn!("cannot read the report of {name}: {error}"))
        })
        .await;
        let report = taken.ok()?.ok()??;
        Some(StartFailure::from(report).to_string())
    }
}

/// Holds the start of a session that has registered until the session is live or its program has
/// ended, in the background. One that is neither for long is let go as well, so that its pause is
/// settled like that of any other session.
///
/// A session that is live is given its resume message: the event of its start may have come before
/// that, and no other may follow while the program waits for the user.
pub(super) fn watch_registered(app: &Arc<AppState>, start: RegisteredStart, link: Link) {
    let app = Arc::clone(app);
    tokio::spawn(async move {
        let waits = app.start_timings.registration;
        let gives_up_at = tokio::time::Instant::now() + waits.unwatched;
        let sockets = app.config.control_sockets.clone().map(SocketDirectory::new);
        while tokio::time::Instant::now() < gives_up_at {
            tokio::select! {
                () = app.shutdown.cancelled() => return,
                () = tokio::time::sleep(waits.ask_every) => {}
            }
            let sid = start.sid().to_owned();
            match app
                .with_lock(move |locked| Ok(locked.store().is_live(&sid)?))
                .await
            {
                Ok(true) => {
                    if let Some(sid) = Id::parse(start.sid()) {
                        typed_delivery::start(&app, sid);
                    }
                    return;
                }
                Ok(false) => {}
                Err(error) => tracing::warn!(
                    "cannot tell whether session {} is live:\n{}",
                    start.sid(),
                    chain(&error)
                ),
            }
            if let Some(sockets) = &sockets
                && session_hosts::has_ended(sockets, &link.name, link.program_pid).await
            {
                return;
            }
        }
    });
}

/// What a page may offer for one session, as far as its board tells.
struct Offer {
    sid: String,
    /// Why it cannot be paused.
    why: Option<&'static str>,
    /// How it can be started again; `None` for a live session.
    ended: Option<Ended>,
}

struct Ended {
    record: Option<Record>,
    is_resuming: bool,
}

/// Which sessions a page may offer to pause or to start again, and why it may not for the others.
///
/// The page asks for this often, so the conversations are those the title reader has found, and the
/// directories are looked at once in a while. Right after the server started the title reader has
/// read nothing, and every ended session is said to have no conversation until it has.
pub(crate) async fn session_controls(app: Arc<AppState>) -> Result<Value, Error> {
    let offers = app.with_lock(offers).await?;
    Ok(tokio::task::spawn_blocking(move || {
        let directories: HashSet<String> = offers
            .iter()
            .filter_map(|offer| offer.ended.as_ref()?.record.as_ref())
            .map(|record| record.link.cwd.clone())
            .collect();
        let there = app.directory_checks().there(directories, Instant::now());
        let sessions: Map<String, Value> = offers
            .into_iter()
            .map(|offer| {
                let mut controls = pause::controls(offer.why);
                if let Some(ended) = offer.ended {
                    let has_conversation = can_be_a_conversation(&offer.sid)
                        && app.titles.has_conversation(&offer.sid);
                    controls.extend(ended.controls(&there, has_conversation));
                }
                (offer.sid, controls.into())
            })
            .collect();
        json!({ "sessions": sessions })
    })
    .await?)
}

fn offers(locked: &mut Locked<'_>) -> Result<Vec<Offer>, Error> {
    let mut offers = Vec::new();
    for (sid, board) in locked.all_boards()? {
        let Ok(board) = board else { continue };
        let is_live = locked.store().is_live(&sid)?;
        offers.push(Offer {
            why: pause::why_not_pausable(&board, is_live),
            ended: (!is_live).then(|| Ended {
                record: Record::of(&board),
                is_resuming: locked.app().resumed_starts().is_under_way(&sid),
            }),
            sid,
        });
    }
    Ok(offers)
}

impl Ended {
    fn controls(self, there: &HashSet<String>, has_conversation: bool) -> Fields {
        let why = match &self.record {
            _ if self.is_resuming => Some(NotResumable::Resuming),
            None => Some(NotResumable::NoRecord),
            Some(record) if !there.contains(&record.link.cwd) => Some(NotResumable::DirectoryGone),
            Some(_) if !has_conversation => Some(NotResumable::NoConversation),
            Some(_) => None,
        };
        let mut controls = Fields::new();
        controls.insert("resumable".to_owned(), why.is_none().into());
        if let Some(why) = why {
            controls.insert("whyNotResumable".to_owned(), why.kind().into());
        }
        let locations: Vec<Value> = self
            .record
            .iter()
            .flat_map(|record| offered_locations(record.location))
            .map(|location| location.to_string().into())
            .collect();
        controls.insert("locations".to_owned(), locations.into());
        if let Some(record) = self.record {
            controls.insert("location".to_owned(), record.location.to_string().into());
            controls.insert("directory".to_owned(), record.link.cwd.into());
        }
        controls
    }
}
