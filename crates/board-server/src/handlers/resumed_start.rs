//! Starting an ended session again from the page, with its conversation, and which sessions a page
//! may offer that for.

use std::collections::HashSet;
use std::net::IpAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use board_core::board::{Board, Fields, Link};
use board_core::config::StartSettings;
use board_core::transcript;
use board_session_host::error_file;
use board_session_host::protocol::SessionLocation;
use board_session_host::socket_dir::SocketDirectory;
use serde_json::{Map, Value, json};

use crate::error::{Error, chain};
use crate::handlers::{pause, start};
use crate::resumed_starts::{
    Attempt, NotResumable, RegisteredStart, ResumedStartId, can_be_a_conversation,
    offered_locations,
};
use crate::routes::Id;
use crate::session_hosts;
use crate::start::command::{Given, StartLocation};
use crate::start::{ResumedStartRequest, StartFailure, StartRequest, Started};
use crate::starting::HostIdentity;
use crate::state::{AppState, Locked};
use crate::typed_delivery;

/// Why a start failed whose session host left no report.
const ENDED_EARLY: &str = "it ended before it registered";
/// Why a start failed whose session host cannot be asked for.
const NOT_REGISTERED: &str = "it did not register";
/// How many characters of a program's line are quoted.
const QUOTED_LIMIT: usize = 200;

/// When a resumed start learned that it failed.
#[derive(Debug, Clone, Copy)]
enum Learned {
    WhileStarting,
    ByWatch,
}

/// Why a resumed start failed, as its session shows it. A program that ended is quoted with the
/// last line it printed, for the page alone: what a program printed goes into no log.
fn reason(failure: &StartFailure, learned: Learned) -> String {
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
    let resumed_start = ResumedStartId::random().map_err(Error::ResumedStartId)?;
    let entered = enter(&app, &sid, &request, &resumed_start).await?;
    let attempt = entered.attempt;
    let request = StartRequest {
        directory: entered.record.link.cwd,
        location: entered.location,
        given: Given::Conversation {
            sid: sid.as_str().to_owned(),
            resumed_start,
        },
    };
    match start::run_and_record(Arc::clone(&app), request, remote, attempt.naming()).await {
        Ok(started) => {
            let watch = Watch {
                app,
                attempt,
                started: started.clone(),
            };
            tokio::spawn(watch.run());
            Ok(started)
        }
        Err(error) => {
            if let Error::Start(failure) = &error {
                attempt.fail(reason(failure, Learned::WhileStarting));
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

/// Checks that the session can be started again and enters `resumed_start` as under way.
///
/// The files are looked at without the board-write lock, so what the board says is checked again
/// under it; a session that ran somewhere else in the meantime is looked at anew.
async fn enter(
    app: &Arc<AppState>,
    sid: &Id,
    request: &ResumedStartRequest,
    resumed_start: &ResumedStartId,
) -> Result<Entered, Error> {
    loop {
        let checked = sid.clone();
        let record = app
            .with_lock(move |locked| record_of_ended(locked, &checked))
            .await?;
        let location = request.location(record.location)?;
        let offered = offered_locations(
            record.location,
            Path::new(&record.link.cwd),
            &app.config.start,
        );
        if !offered.contains(&location.session_location()) {
            return Err(NotResumable::OtherLocation.into());
        }
        let (looking, checked, directory) = (Arc::clone(app), sid.clone(), record.link.cwd.clone());
        tokio::task::spawn_blocking(move || look_at_files(&looking, checked.as_str(), &directory))
            .await??;
        let (checked, expected, resumed_start) =
            (sid.clone(), record.clone(), resumed_start.clone());
        let attempt = app
            .with_lock(move |locked| {
                if record_of_ended(locked, &checked)? != expected {
                    return Ok(None);
                }
                locked
                    .app()
                    .resumed_starts()
                    .begin(checked.as_str(), resumed_start)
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

/// The watch over a start that worked, until its session has registered, which ends the attempt, or
/// is gone.
struct Watch {
    app: Arc<AppState>,
    attempt: Attempt,
    started: Started,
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
            match self.started.identity {
                Some(identity) if self.is_gone(identity).await => {
                    let reason = self.reported().await;
                    return self
                        .attempt
                        .fail(reason.unwrap_or_else(|| ENDED_EARLY.to_owned()));
                }
                None if tokio::time::Instant::now() >= gives_up_at => {
                    return self.attempt.fail(NOT_REGISTERED.to_owned());
                }
                _ => {}
            }
        }
    }

    /// Whether the session host has ended. One that does not answer in time has not.
    async fn is_gone(&self, identity: HostIdentity) -> bool {
        let (starting, name) = (&self.app.starting, &self.started.name);
        if let Some(path) = self.app.config.control_sockets.clone() {
            // Asking forgets the start of a session host that is gone.
            starting.ask_one(&SocketDirectory::new(path), name).await;
        }
        !starting.remembers(name, identity)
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
        Some(reason(&StartFailure::from(report), Learned::ByWatch))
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
                    controls.extend(ended.controls(&there, has_conversation, &app.config.start));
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
    fn controls(
        self,
        there: &HashSet<String>,
        has_conversation: bool,
        settings: &StartSettings,
    ) -> Fields {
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
            .flat_map(|record| {
                offered_locations(record.location, Path::new(&record.link.cwd), settings)
            })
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
